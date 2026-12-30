//! A finer picture asked of the model (`ask`): until it is there the caller draws its usual one, then both, mixed by
//! `now`'s weight, which rises over `FADE`, or `FADE_KEPT` where it was made in an earlier game and only had to be read.
//!
//! What is asked for is looked up among the kept pictures on a thread of its own, and queued if it isn't there
//! (queue.rs). A caller that no longer wants it drops it: it is made and kept all the same, for the next time.

use super::{Kind, queue};
use super::tiles::Source;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_metal::*;
use std::ptr::NonNull;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, OnceLock, mpsc};
use std::time::{Duration, Instant};

pub type Texture = Retained<ProtocolObject<dyn MTLTexture>>;

const FADE: Duration = Duration::from_secs(2);
const FADE_KEPT: Duration = Duration::from_millis(300);

/// A finer picture asked for.
#[derive(Clone)]
pub struct Finer(Arc<Slot>);

#[derive(Default)]
pub struct Slot(OnceLock<Made>);

struct Made {
    texture: Texture,
    at: Instant,
    fade: Duration,
}
// SAFETY: Metal textures may be used from any thread (Apple's documentation); nothing writes this one any more.
unsafe impl Send for Made {}
unsafe impl Sync for Made {}

impl Finer {
    /// The picture, once it is there, and its weight against the usual one: 0 to 1.
    pub fn now(&self) -> Option<(&Texture, f32)> {
        self.0.0.get().map(|m| (&m.texture, ramp(m.at, m.fade)))
    }

    /// Whether it was only read.
    pub fn was_kept(&self) -> bool {
        self.0.0.get().is_some_and(|m| m.fade == FADE_KEPT)
    }
}

/// A fade's weight that began `at`: slow at both ends.
fn ramp(at: Instant, fade: Duration) -> f32 {
    let t = (at.elapsed().as_secs_f32() / fade.as_secs_f32()).min(1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The weight of several pictures that fade as one, since `at`: `kept` if all were only read.
pub fn weight(at: Instant, kept: bool) -> f32 {
    ramp(at, if kept { FADE_KEPT } else { FADE })
}

/// Asks for `source` larger; `name` names its file. `set`: 0, or the number of the pictures shown only together, which are
/// made one set after the other, after those of none (`next_set`). None where this kind isn't made finer.
pub fn ask(kind: Kind, name: String, source: Source, set: u32) -> Option<Finer> {
    if !super::on(kind) {
        return None;
    }
    let slot = Arc::new(Slot::default());
    send(queue::Asked::new(kind, name, source, queue::Wanted::Shown(Arc::downgrade(&slot)), set))?;
    Some(Finer(slot))
}

/// Asks for `source` only to have it made and kept, if it isn't yet; `left` goes once it is.
pub fn ask_to_keep(kind: Kind, name: String, source: Source, set: u32, left: super::ahead::Left) {
    if super::on(kind) {
        send(queue::Asked::new(kind, name, source, queue::Wanted::Kept(left), set));
    }
}

/// The same before anything needs it: it comes after all that is asked for otherwise.
pub fn ask_ahead(kind: Kind, name: String, source: Source, set: u32, left: super::ahead::Left) {
    if super::on(kind) {
        send(queue::Asked::new(kind, name, source, queue::Wanted::Kept(left), set).ahead());
    }
}

fn send(asked: queue::Asked) -> Option<()> {
    static LOOK_UP: OnceLock<mpsc::Sender<queue::Asked>> = OnceLock::new();
    let look_up = LOOK_UP.get_or_init(|| {
        let (send, asked) = mpsc::channel();
        queue::spawn("finer pictures", move || queue::look_up(asked));
        send
    });
    look_up.send(asked).ok()
}

/// A number for a set of pictures (`ask`).
pub fn next_set() -> u32 {
    static LAST: AtomicU32 = AtomicU32::new(0);
    LAST.fetch_add(1, Ordering::Relaxed) + 1
}

/// Puts finished pictures on the GPU, a strip at a time, so that the game's frames fit between.
pub struct Uploader {
    device: Retained<ProtocolObject<dyn MTLDevice>>,
    queue: Retained<ProtocolObject<dyn MTLCommandQueue>>,
}

/// One being put there.
pub struct Upload<'a> {
    uploader: &'a Uploader,
    texture: Texture,
}

impl Uploader {
    pub fn new() -> Option<Uploader> {
        let device = crate::platform::mac::display::metal().ok()?.device.clone();
        let queue = device.newCommandQueue()?;
        Some(Uploader { device, queue })
    }

    /// A texture for a picture of `w` × `h`, with smaller levels if it may be drawn much smaller.
    pub fn begin(&self, (w, h): (usize, usize), levels: bool) -> Option<Upload<'_>> {
        let texture = crate::render::renderer::private_texture(&self.device, w, h, MTLTextureUsage::ShaderRead, levels).ok()?;
        Some(Upload { uploader: self, texture })
    }
}

impl Upload<'_> {
    /// The rows from `y`, 0xAARRGGBB.
    pub fn rows(&self, y: usize, rows: &[u32]) -> Option<()> {
        let w = self.texture.width();
        let height = rows.len() / w;
        self.run(|blit| {
            // SAFETY: the buffer is a copy of `rows`; they lie within level 0, which is BGRA 8.
            unsafe {
                let buffer = self.uploader.device.newBufferWithBytes_length_options(NonNull::from(rows).cast(), size_of_val(rows), MTLResourceOptions::MTLResourceStorageModeShared)?;
                blit.copyFromBuffer_sourceOffset_sourceBytesPerRow_sourceBytesPerImage_sourceSize_toTexture_destinationSlice_destinationLevel_destinationOrigin(
                    &buffer, 0, w * 4, size_of_val(rows), MTLSize { width: w, height, depth: 1 }, &self.texture, 0, 0, MTLOrigin { x: 0, y, z: 0 },
                );
            }
            Some(())
        })
    }

    /// The texture, once all rows are there.
    pub fn texture(self) -> Texture {
        self.texture
    }

    /// All rows are there: the picture is handed to `slot`. `kept`: it was only read.
    pub fn finish(self, slots: &[Arc<Slot>], kept: bool) -> Option<()> {
        if self.texture.mipmapLevelCount() > 1 {
            self.run(|blit| {
                blit.generateMipmapsForTexture(&self.texture);
                Some(())
            })?;
        }
        for slot in slots {
            let _ = slot.0.set(Made { texture: self.texture.clone(), at: Instant::now(), fade: if kept { FADE_KEPT } else { FADE } });
        }
        Some(())
    }

    /// `work` done by the GPU, waited for.
    fn run(&self, work: impl FnOnce(&ProtocolObject<dyn MTLBlitCommandEncoder>) -> Option<()>) -> Option<()> {
        objc2::rc::autoreleasepool(|_| {
            let commands = self.uploader.queue.commandBuffer()?;
            let blit = commands.blitCommandEncoder()?;
            let worked = work(&blit);
            blit.endEncoding();
            commands.commit();
            // SAFETY: committed above.
            unsafe { commands.waitUntilCompleted() };
            worked
        })
    }
}

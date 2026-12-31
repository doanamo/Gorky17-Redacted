//! A finer picture asked of the model (`ask`): until it is there the caller draws its usual one, then both, mixed by
//! `now`'s weight, which rises over `FADE`, or `FADE_KEPT` where it was made in an earlier game and only had to be read.
//!
//! What is asked for is looked up among the kept pictures on a thread of its own, and queued if it isn't there
//! (queue.rs). A caller that no longer wants it drops it: it is made and kept all the same, for the next time.

use super::partly::Partly;
use super::queue::{self, Ahead, Asked, Need, Wanted};
use super::Kind;
use super::tiles::Source;
use crate::render::scenery_depths::GameDepths;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_metal::*;
use std::ptr::NonNull;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, OnceLock, mpsc};
use std::time::{Duration, Instant};

pub type Texture = Retained<ProtocolObject<dyn MTLTexture>>;

pub const FADE: Duration = Duration::from_secs(2);
pub const FADE_KEPT: Duration = Duration::from_millis(300);

/// A finer picture asked for.
#[derive(Clone)]
pub struct Finer(Arc<Slot>);

#[derive(Default)]
pub struct Slot {
    made: OnceLock<Made>,
    /// A map's while it grows, and whole.
    partly: OnceLock<Arc<Partly>>,
    /// The map's depths, to be cut along the picture.
    depths: Option<Arc<GameDepths>>,
    /// When it was drawn last without the model's picture: `now_ms`. Only for the history.
    drawn: AtomicU32,
}

/// Milliseconds since the first call.
fn now_ms() -> u32 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis() as u32
}

impl Slot {
    /// Whether it was drawn just now, without the model's picture.
    pub fn is_missed(&self) -> bool {
        const JUST_NOW: u32 = 300;
        let drawn = self.drawn.load(Ordering::Relaxed);
        drawn > 0 && now_ms().saturating_sub(drawn) < JUST_NOW
    }

    /// There is a part of it, or more.
    pub fn grows(&self, partly: &Arc<Partly>) {
        let _ = self.partly.set(partly.clone());
    }

    pub fn depths(&self) -> Option<Arc<GameDepths>> {
        self.depths.clone()
    }
}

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
        self.looked_at(self.0.made.get()).map(|m| (&m.texture, ramp(m.at, m.fade)))
    }

    /// `there`: what there is of it, as it is drawn.
    fn looked_at<T>(&self, there: Option<T>) -> Option<T> {
        if there.is_none() && super::history::on() {
            self.0.drawn.store(now_ms().max(1), Ordering::Relaxed);
        }
        there
    }

    /// Whether it was only read.
    pub fn was_kept(&self) -> bool {
        self.0.made.get().is_some_and(|m| m.fade == FADE_KEPT)
    }

    /// A map's parts, instead of `now`.
    pub fn partly(&self) -> Option<&Arc<Partly>> {
        self.looked_at(self.0.partly.get())
    }
}

/// A fade's weight that began `at`: slow at both ends.
pub fn ramp(at: Instant, fade: Duration) -> f32 {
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
    ask_for(kind, name, source, Slot::default(), set, None)
}

/// The same for the location's map `name`, whose `depths` are to be cut along it (`Finer::partly`).
pub fn ask_map(name: String, source: Source, depths: Option<Arc<GameDepths>>) -> Option<Finer> {
    ask_for(Kind::Backgrounds, name, source, Slot { depths, ..Slot::default() }, 0, None)
}

/// The same for what is shown before any location: it comes first.
pub fn ask_first(kind: Kind, name: String, source: Source) -> Option<Finer> {
    ask_for(kind, name, source, Slot::default(), 0, Some(Ahead { need: Need::Seen, order: 0, near: None }))
}

fn ask_for(kind: Kind, name: String, source: Source, slot: Slot, set: u32, ahead: Option<Ahead>) -> Option<Finer> {
    let slot = Arc::new(slot);
    send(Asked { kind, name, source, wanted: Wanted::Shown(Arc::downgrade(&slot)), set, ahead })?;
    Some(Finer(slot))
}

/// Asks for `source` only to have it made and kept, if it isn't yet; `left` goes once it is. `ahead`: before the location shown now
/// needs it.
pub fn ask_to_keep(kind: Kind, name: String, source: Source, set: u32, left: Option<super::ahead::Left>, ahead: Option<Ahead>) {
    send(Asked { kind, name, source, wanted: Wanted::Kept(left), set, ahead });
}

fn send(asked: Asked) -> Option<()> {
    if !super::on(asked.kind) {
        return None;
    }
    static LOOK_UP: OnceLock<mpsc::Sender<Asked>> = OnceLock::new();
    let look_up = LOOK_UP.get_or_init(|| {
        let (send, asked) = mpsc::channel();
        queue::spawn("finer pictures", move || queue::look_up(asked));
        send
    });
    queue::ASKED.fetch_add(1, Ordering::Relaxed);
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

    #[cfg(test)]
    pub fn queue(&self) -> &ProtocolObject<dyn MTLCommandQueue> {
        &self.queue
    }

    /// A texture for a picture of `w` × `h`, with smaller levels if it may be drawn much smaller.
    pub fn begin(&self, (w, h): (usize, usize), levels: bool) -> Option<Upload<'_>> {
        let texture = crate::render::renderer::private_texture(&self.device, w, h, MTLTextureUsage::ShaderRead, levels).ok()?;
        Some(Upload { uploader: self, texture })
    }

    /// Puts `colours` (0xAARRGGBB) into the rectangle (left, top, width, height) of `texture`'s level 0, which is BGRA 8 and private.
    pub fn put(&self, texture: &Texture, [x, y, w, height]: [usize; 4], colours: &[u32]) -> Option<()> {
        assert!(colours.len() == w * height && x + w <= texture.width() && y + height <= texture.height());
        self.blit(|blit| {
            // SAFETY: the buffer is a copy of `colours`, as many as the rectangle has, which lies within level 0.
            unsafe {
                let buffer = self.device.newBufferWithBytes_length_options(NonNull::from(colours).cast(), size_of_val(colours), MTLResourceOptions::MTLResourceStorageModeShared)?;
                blit.copyFromBuffer_sourceOffset_sourceBytesPerRow_sourceBytesPerImage_sourceSize_toTexture_destinationSlice_destinationLevel_destinationOrigin(
                    &buffer, 0, w * 4, size_of_val(colours), MTLSize { width: w, height, depth: 1 }, texture, 0, 0, MTLOrigin { x, y, z: 0 },
                );
            }
            Some(())
        })
    }

    fn blit(&self, work: impl FnOnce(&ProtocolObject<dyn MTLBlitCommandEncoder>) -> Option<()>) -> Option<()> {
        self.run(|_, commands| {
            let blit = commands.blitCommandEncoder()?;
            let worked = work(&blit);
            blit.endEncoding();
            worked
        })
        .map(|done| done.0)
    }

    /// `work` done by the GPU, waited for, and the milliseconds it took.
    pub fn run<T>(&self, work: impl FnOnce(&ProtocolObject<dyn MTLDevice>, &ProtocolObject<dyn MTLCommandBuffer>) -> Option<T>) -> Option<(T, f64)> {
        objc2::rc::autoreleasepool(|_| {
            let commands = self.queue.commandBuffer()?;
            let worked = work(&self.device, &commands);
            commands.commit();
            // SAFETY: committed above, then finished.
            let took = unsafe {
                commands.waitUntilCompleted();
                commands.GPUEndTime() - commands.GPUStartTime()
            };
            worked.map(|worked| (worked, took * 1e3))
        })
    }
}

impl Upload<'_> {
    /// The rows from `y`, 0xAARRGGBB.
    pub fn rows(&self, y: usize, rows: &[u32]) -> Option<()> {
        let w = self.texture.width();
        let height = rows.len() / w;
        self.uploader.put(&self.texture, [0, y, w, height], rows)
    }

    /// The texture, once all rows are there.
    pub fn texture(self) -> Texture {
        self.texture
    }

    /// All rows are there: the picture is handed to `slot`. `kept`: it was only read.
    pub fn finish(self, slots: &[Arc<Slot>], kept: bool) -> Option<()> {
        if self.texture.mipmapLevelCount() > 1 {
            self.uploader.blit(|blit| {
                blit.generateMipmapsForTexture(&self.texture);
                Some(())
            })?;
        }
        for slot in slots {
            let _ = slot.made.set(Made { texture: self.texture.clone(), at: Instant::now(), fade: if kept { FADE_KEPT } else { FADE } });
        }
        Some(())
    }
}

//! The squeeze and the fades drawn from the copied frame (render/screen_copies.rs, screen_copies.metal).

use super::*;
use crate::render::screen_copies::Squeeze;

/// A picture of the game's copy buffer.
#[derive(Clone)]
struct Copied {
    picture: Texture,
    /// Drawn in grey.
    grey: bool,
}

/// What the renderer keeps of the game's copies of the screen, until the game frees them.
#[derive(Default)]
pub(super) struct ScreenCopies {
    /// The copy buffer's four pictures (`fade_draw`), those known in full colour.
    pictures: [Option<Copied>; 4],
    /// The next Lock copies the screen into these (picture, in grey).
    copying: Vec<(usize, bool)>,
    /// The fade's frame being drawn: its first picture and that one's share (0-1).
    fade: Option<(usize, f32)>,
    /// None within once it failed.
    pipelines: Option<Option<[Sampled; 2]>>,
}

impl Renderer {
    /// Whether transitions are drawn from the renderer's own copies.
    fn full_colour_copies(&self) -> bool {
        crate::state().full_colour && !self.plain
    }

    /// The next `lock` reads the picture for the game's copy of the screen (`screen_copy` and
    /// the two for fades), into its `pictures` (which, and whether in grey): guest memory gets
    /// the frame as the window shows it (`interface_into_memory`).
    pub fn next_lock_is_copy(&mut self, pictures: &[(usize, bool)]) {
        self.copy_next = true;
        for &(i, _) in pictures {
            self.screen_copies.pictures[i] = None;
        }
        self.screen_copies.copying = if self.full_colour_copies() { pictures.to_vec() } else { Vec::new() };
    }

    /// The next `lock` is a fade's frame (the game's `fade_draw`): it writes the whole picture
    /// from copies made earlier, `share` of picture `first` and the rest of the next, so nothing
    /// the twin showed stays. Its letters and pictures go with it: those of an interface pass left
    /// unread are in no memory the fade could write over, and the two flipped twins keep different
    /// ones (a battle's summary on one), which showed at full brightness over every other frame of
    /// the fade.
    pub fn next_lock_is_fade(&mut self, first: usize, share: f32) {
        self.fade_next = true;
        let known = self.screen_copies.pictures.get(first..first + 2).is_some_and(|p| p.iter().all(Option::is_some));
        self.screen_copies.fade = (known && self.full_colour_copies() && self.screen_copy_pipelines().is_some()).then_some((first, share));
    }

    /// The game filled one of its copies with a colour (RGB 565).
    pub fn fill_screen_copy(&mut self, picture: usize, colour: u16) {
        let Some(p) = self.screen_copies.pictures.get_mut(picture) else { return };
        *p = shared_texture(&self.device, 1, 1, MTLTextureUsage::ShaderRead).ok().map(|t| {
            replace(&t, 1, 1, &[widen565(colour)]);
            Copied { picture: t, grey: false }
        });
    }

    /// The game freed its copies.
    pub fn forget_screen_copies(&mut self) {
        self.screen_copies.pictures = Default::default();
        self.screen_copies.copying.clear();
        self.screen_copies.fade = None;
    }

    /// Whether the Lock about to be made is a fade's frame `draw_fade` will draw whole.
    pub(super) fn fade_known(&self) -> bool {
        self.screen_copies.fade.is_some()
    }

    /// The game copies the screen from target `index`: its frame is kept as the window shows it.
    pub(super) fn keep_screen_copy(&mut self, index: usize) {
        let copying = std::mem::take(&mut self.screen_copies.copying);
        if copying.is_empty() {
            return;
        }
        let (surface, letters) = (self.targets[index].surface, self.targets[index].letters.clone());
        let width = (crate::game::widescreen::active() as usize).min(cols());
        let layer = crate::platform::mac::display::layer_copy();
        let Ok(Some(twin)) = self.twin_copy(surface) else { return };
        let (w, h) = ((twin.width() * width).div_ceil(cols()), twin.height());
        let columns = crate::platform::mac::display::Columns { width, of: cols() };
        let made = crate::platform::mac::display::render_shown_with(&twin, columns, None, Some(&letters), layer, 0.0, w, h).and_then(|bgra| {
            let texels: Vec<u32> = bgra.chunks_exact(4).map(|p| u32::from_le_bytes([p[0], p[1], p[2], 0xff])).collect();
            let picture = shared_texture(&self.device, w, h, MTLTextureUsage::ShaderRead)?;
            replace(&picture, w, h, &texels);
            Ok(picture)
        });
        match made {
            Ok(picture) => {
                for (i, grey) in copying {
                    self.screen_copies.pictures[i] = Some(Copied { picture: picture.clone(), grey });
                }
            }
            Err(e) => eprintln!("gorky17: warning: a transition in 16-bit colours: {e}"),
        }
    }

    fn screen_copy_pipelines(&mut self) -> Option<[Sampled; 2]> {
        if self.screen_copies.pipelines.is_none() {
            let make = |fragment: &str| Sampled::new(self.samples, |samples| {
                let d = MTLRenderPipelineDescriptor::new();
                d.setVertexFunction(Some(&*function(&self.library, "vertex_full")?));
                d.setFragmentFunction(Some(&*function(&self.library, fragment)?));
                // SAFETY: attachment 0 exists.
                unsafe { d.colorAttachments().objectAtIndexedSubscript(0) }.setPixelFormat(MTLPixelFormat::BGRA8Unorm);
                d.setRasterSampleCount(samples);
                d.setDepthAttachmentPixelFormat(MTLPixelFormat::Depth32Float);
                self.device.newRenderPipelineStateWithDescriptor_error(&d).map_err(|e| format!("no pipeline {fragment}: {e}"))
            });
            let made = make("fragment_fade").and_then(|fade| Ok([fade, make("fragment_squeeze")?]));
            self.screen_copies.pipelines = Some(made.map_err(|e| eprintln!("gorky17: warning: transitions in 16-bit colours: {e}")).ok());
        }
        self.screen_copies.pipelines.clone().flatten()
    }

    /// The fade's frame the game just wrote into `surface`, drawn over its whole twin instead of
    /// painting the game's pixels; false when its pictures aren't known in full colour.
    pub(super) fn draw_fade(&mut self, surface: Mem, depth: Option<Mem>) -> bool {
        let Some((first, share)) = self.screen_copies.fade.take() else { return false };
        let (Some(a), Some(b)) = (self.screen_copies.pictures[first].clone(), self.screen_copies.pictures[first + 1].clone()) else { return false };
        let Some([pipeline, _]) = self.screen_copy_pipelines() else { return false };
        let width = crate::game::widescreen::active() as f32;
        let values = [self.size.0 as f32 * width / cols() as f32, self.size.1 as f32, share, 0.0, a.grey as u32 as f32, b.grey as u32 as f32, 0.0, 0.0];
        self.draw_copied(surface, depth, &pipeline, [&a.picture, &b.picture], &values, None);
        true
    }

    /// Whether the squeeze's frame can be drawn (`draw_squeeze`): then what the game drew of its copy
    /// is made black in `pixels`, the frame it wrote, and only the spinner is painted.
    pub(super) fn squeeze_ready(&mut self, squeeze: &Squeeze, pixels: &mut [u16]) -> bool {
        if !self.full_colour_copies() || self.screen_copies.pictures[0].is_none() || squeeze.rows.len() != H || self.screen_copy_pipelines().is_none() {
            return false;
        }
        for (row, &[left, right]) in pixels.chunks_exact_mut(cols()).zip(&squeeze.rows) {
            row[..(left as usize).min(cols())].fill(0);
            row[(right as usize).min(cols())..].fill(0);
        }
        true
    }

    /// The copied frame drawn over the twin of `surface` where the game drew its copy.
    pub(super) fn draw_squeeze(&mut self, surface: Mem, depth: Option<Mem>, squeeze: &Squeeze) {
        let (Some(old), Some([_, pipeline])) = (self.screen_copies.pictures[0].clone(), self.screen_copy_pipelines()) else { return };
        let width = crate::game::widescreen::active() as f32;
        let values = [self.size.0 as f32 / cols() as f32, self.size.1 as f32 / H as f32, squeeze.start, squeeze.step, width, 0.0, 0.0, 0.0];
        self.draw_copied(surface, depth, &pipeline, [&old.picture, &old.picture], &values, Some(&squeeze.rows));
    }

    fn draw_copied(&mut self, surface: Mem, depth: Option<Mem>, pipeline: &Sampled, pictures: [&Texture; 2], values: &[f32; 8], rows: Option<&[[u32; 2]]>) {
        let encoder = self.encoder(surface, depth);
        encoder.setRenderPipelineState(pipeline.of(&self.pass));
        encoder.setDepthStencilState(Some(&self.depth_state(8, false)));
        encoder.setTriangleFillMode(MTLTriangleFillMode::Fill);
        // SAFETY: textures 0 and 1 and buffers 0 and 1 as the shaders declare them (480 rows).
        unsafe {
            encoder.setFragmentTexture_atIndex(Some(pictures[0]), 0);
            encoder.setFragmentTexture_atIndex(Some(pictures[1]), 1);
            encoder.setFragmentBytes_length_atIndex(NonNull::from(values).cast(), std::mem::size_of_val(values), 0);
            if let Some(rows) = rows {
                encoder.setFragmentBytes_length_atIndex(NonNull::from(&rows[0]).cast(), std::mem::size_of_val(rows), 1);
            }
            encoder.drawPrimitives_vertexStart_vertexCount(MTLPrimitiveType::Triangle, 0, 3);
        }
        // Guest memory holds the same picture, as the game wrote it, so the twin isn't read back: that
        // would wait for the GPU and take the spinner for an interface over it (`paint_filter`).
        if let Some(i) = self.target_index(surface.surface) {
            let t = &mut self.targets[i];
            (t.newer, t.lagging, t.unread) = (false, false, false);
            t.marked.fill(false);
        }
        self.drawn_over(surface.surface, [0.0, 0.0, cols() as f32, H as f32]);
    }
}

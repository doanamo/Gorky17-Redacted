//! The bloom's passes (render/bloom.rs, bloom.metal): the twin at the game's size, the mean around each
//! pixel, what shines out of it, that blurred three times as wide each, and those laid over the twin as the
//! last of its next pass's first draws.

use super::*;

/// How wide the mean is that a light has to outshine, and the three glows (game pixels), each with how
/// much smaller than the game's its picture is.
const AROUND: (f32, usize) = (20.0, 8);
const GLOWS: [(f32, usize); 3] = [(2.0, 1), (7.0, 4), (17.0, 8)];

pub(super) struct Bloom {
    /// `fragment_bloom_small`, `_blur`, `_lights` and `fragment_apply_bloom`; None once they failed.
    pipelines: Option<Option<[Pipeline; 4]>>,
    pictures: Option<Pictures>,
    /// The twin whose next pass is to have the glow laid over it first, and how strong it is.
    pub(super) pending: Option<(Mem, f32)>,
}

#[derive(Clone)]
struct Pictures {
    small: Texture,
    lights: Texture,
    around: Blurred,
    glows: [Blurred; 3],
}

/// A picture blurred across, then down, and how wide (game pixels).
#[derive(Clone)]
struct Blurred {
    across: Texture,
    both: Texture,
    spread: f32,
}

impl Bloom {
    pub(super) fn new() -> Bloom {
        Bloom { pipelines: None, pictures: None, pending: None }
    }

    /// The twins have another size.
    pub(super) fn resized(&mut self) {
        self.pictures = None;
        self.pending = None;
    }
}

impl Renderer {
    fn bloom_pipelines(&mut self) -> Option<[Pipeline; 4]> {
        if self.bloom.pipelines.is_none() {
            let make = |fragment: &str, format, over_twin: bool| -> Result<Pipeline, String> {
                let d = MTLRenderPipelineDescriptor::new();
                d.setVertexFunction(Some(&*function(&self.library, "vertex_full")?));
                d.setFragmentFunction(Some(&*function(&self.library, fragment)?));
                // SAFETY: attachment 0 exists.
                unsafe { d.colorAttachments().objectAtIndexedSubscript(0) }.setPixelFormat(format);
                if over_twin {
                    d.setDepthAttachmentPixelFormat(MTLPixelFormat::Depth32Float);
                }
                self.device.newRenderPipelineStateWithDescriptor_error(&d).map_err(|e| format!("no pipeline {fragment}: {e}"))
            };
            let made = (|| {
                Ok::<_, String>([
                    make("fragment_bloom_small", MTLPixelFormat::RGBA16Float, false)?,
                    make("fragment_bloom_blur", MTLPixelFormat::RGBA16Float, false)?,
                    make("fragment_bloom_lights", MTLPixelFormat::RGBA16Float, false)?,
                    make("fragment_apply_bloom", MTLPixelFormat::BGRA8Unorm, true)?,
                ])
            })();
            self.bloom.pipelines = Some(made.map_err(|e| eprintln!("gorky17: warning: the bloom: {e}")).ok());
        }
        self.bloom.pipelines.clone().flatten()
    }

    fn bloom_pictures(&mut self) -> Option<Pictures> {
        if self.bloom.pictures.is_none() {
            let (w, h) = (cols(), H);
            let made = |w: usize, h: usize| {
                texture(&self.device, MTLPixelFormat::RGBA16Float, w, h, MTLTextureUsage::RenderTarget | MTLTextureUsage::ShaderRead, MTLStorageMode::Private).ok()
            };
            let blurred = |(spread, less): (f32, usize)| Some(Blurred { across: made(w.div_ceil(less), h)?, both: made(w.div_ceil(less), h.div_ceil(less))?, spread });
            self.bloom.pictures = (|| Some(Pictures { small: made(w, h)?, lights: made(w, h)?, around: blurred(AROUND)?, glows: [blurred(GLOWS[0])?, blurred(GLOWS[1])?, blurred(GLOWS[2])?] }))();
        }
        self.bloom.pictures.clone()
    }

    /// The glow of `target`'s twin as it is now, in a command buffer of its own, laid over the twin when its
    /// next pass opens (`apply_bloom`).
    pub fn bloom_pass(&mut self, target: Mem, strength: f32) {
        let Some(index) = self.target_index(target.surface) else { return };
        if !self.depth_ready || self.plain {
            return;
        }
        let Some([small, blur, lights, _]) = self.bloom_pipelines() else { return };
        let Some(pictures) = self.bloom_pictures() else { return };
        // What still waits for the twin's next pass belongs to the picture that glows.
        self.settle_light();
        self.end_pass();
        let colour = self.targets[index].color.clone();
        let Some(commands) = command_buffer(&self.queue) else { return };
        let draw = |pipeline: &Pipeline, into: &Texture, from: &[&Texture], values: &[f32; 4]| {
            let pass = MTLRenderPassDescriptor::renderPassDescriptor();
            // SAFETY: attachment 0 exists; textures and the buffer as the shaders declare them (four floats each).
            unsafe {
                let c = pass.colorAttachments().objectAtIndexedSubscript(0);
                c.setTexture(Some(into));
                c.setLoadAction(MTLLoadAction::DontCare);
                c.setStoreAction(MTLStoreAction::Store);
                let Some(encoder) = commands.renderCommandEncoderWithDescriptor(&pass) else { return };
                encoder.setRenderPipelineState(pipeline);
                for (i, t) in from.iter().enumerate() {
                    encoder.setFragmentTexture_atIndex(Some(t), i);
                }
                encoder.setFragmentBytes_length_atIndex(NonNull::from(values).cast(), std::mem::size_of_val(values), 0);
                encoder.drawPrimitives_vertexStart_vertexCount(MTLPrimitiveType::Triangle, 0, 3);
                encoder.endEncoding();
            }
        };
        // A look-up at every second pixel of what is blurred, between two of them; at every one for a narrow blur.
        let spread_out = |from: &Texture, b: &Blurred| {
            let pace = if b.spread > 4.0 { 2.0 } else { 1.0 };
            let (w, h) = (cols() as f32, H as f32);
            draw(&blur, &b.across, &[from, &b.across], &[pace / w, 0.0, b.spread / pace, 0.0]);
            draw(&blur, &b.both, &[&b.across, &b.both], &[0.0, pace / h, b.spread / pace, 0.0]);
        };
        draw(&small, &pictures.small, &[&colour], &[colour.width() as f32 / cols() as f32, colour.height() as f32 / H as f32, strength, 0.0]);
        spread_out(&pictures.small, &pictures.around);
        draw(&lights, &pictures.lights, &[&pictures.small, &pictures.around.both], &[0.0; 4]);
        for glow in &pictures.glows {
            spread_out(&pictures.lights, glow);
        }
        commands.commit();
        self.committed("bloom", &commands);
        self.bloom.pending = Some((target, strength));
        self.mark_newer(target.surface);
        self.drawn_over(target.surface, [0.0, 0.0, cols() as f32, H as f32]);
    }

    /// The glow over the open pass's twin (its pass's first draw, `Bloom::pending`).
    pub(super) fn apply_bloom(&mut self, encoder: &Encoder, strength: f32) {
        let (Some([.., apply]), Some(pictures)) = (self.bloom_pipelines(), self.bloom.pictures.clone()) else { return };
        let values = [self.size.0 as f32 / cols() as f32, self.size.1 as f32 / H as f32, strength, 0.0];
        encoder.setRenderPipelineState(&apply);
        encoder.setDepthStencilState(Some(&self.depth_state(8, false)));
        // SAFETY: textures 0 to 2 and buffer 0 as the shader declares them.
        unsafe {
            for (i, glow) in pictures.glows.iter().enumerate() {
                encoder.setFragmentTexture_atIndex(Some(&glow.both), i);
            }
            encoder.setFragmentBytes_length_atIndex(NonNull::from(&values).cast(), std::mem::size_of_val(&values), 0);
            encoder.drawPrimitives_vertexStart_vertexCount(MTLPrimitiveType::Triangle, 0, 3);
        }
    }
}

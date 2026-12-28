//! The bloom's passes (render/bloom.rs, bloom.metal): the twin at the game's size, the mean around each
//! pixel, what shines out of it, that blurred three times as wide each, and those laid over the twin as the
//! last of its next pass's first draws.

use super::*;

/// How wide the mean is that a light has to outshine, and the three glows (game pixels), each with how
/// much smaller than the game's its picture is.
const AROUND: (f32, usize) = (20.0, 8);
/// How wide the place is whose brightness the eye is used to.
const PLACE: (f32, usize) = (60.0, 8);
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
    /// The twin at the game's size before its fires, with where its 3D bodies are in its alpha.
    before: Texture,
    /// The same with its fires.
    small: Texture,
    lights: Texture,
    around: Blurred,
    place: Blurred,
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

/// One full draw of `pipeline` into `into`.
fn draw(commands: &CommandBuffer, pipeline: &Pipeline, into: &Texture, from: &[&Texture], values: &[f32; 4]) {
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
}

/// The twin's `colour` at the game's size (`into`), and where its 3D bodies are, by their outlines
/// and the twin's depths.
fn shrink(commands: &CommandBuffer, small: &Pipeline, colour: &Texture, bodies: Option<(Texture, Texture)>, into: &Texture) {
    let scale = [colour.width() as f32 / cols() as f32, colour.height() as f32 / H as f32];
    match &bodies {
        Some((outlines, depth)) => draw(commands, small, into, &[colour, outlines, depth], &[scale[0], scale[1], 0.0, 1.0]),
        None => draw(commands, small, into, &[colour], &[scale[0], scale[1], 0.0, 0.0]),
    }
}

/// `from` blurred into `b`, with a look-up every `pace` game pixels.
fn spread_out(commands: &CommandBuffer, blur: &Pipeline, from: &Texture, b: &Blurred, pace: f32) {
    draw(commands, blur, &b.across, &[from, &b.across], &[pace / cols() as f32, 0.0, b.spread / pace, 0.0]);
    draw(commands, blur, &b.both, &[&b.across, &b.both], &[0.0, pace / H as f32, b.spread / pace, 0.0]);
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
            self.bloom.pictures = (|| Some(Pictures { before: made(w, h)?, small: made(w, h)?, lights: made(w, h)?, around: blurred(AROUND)?, place: blurred(PLACE)?, glows: [blurred(GLOWS[0])?, blurred(GLOWS[1])?, blurred(GLOWS[2])?] }))();
        }
        self.bloom.pictures.clone()
    }

    /// This frame's outlines of the 3D bodies, with the depths that tell which of them are seen.
    fn bodies_seen(&self) -> Option<(Texture, Texture)> {
        self.outlines.clone().filter(|_| !self.outline_objects.is_empty()).map(|o| (o, self.depth.clone()))
    }

    /// How bright `target`'s twin as it is now is around each place (`Pictures::around`, `place`).
    pub fn surroundings_pass(&mut self, target: Mem) {
        let Some(index) = self.target_index(target.surface) else { return };
        if !self.depth_ready || self.plain {
            return;
        }
        let Some([small, blur, ..]) = self.bloom_pipelines() else { return };
        let Some(pictures) = self.bloom_pictures() else { return };
        self.settle_light();
        self.end_pass();
        let colour = self.targets[index].color.clone();
        let Some(commands) = command_buffer(&self.queue) else { return };
        shrink(&commands, &small, &colour, self.bodies_seen(), &pictures.before);
        spread_out(&commands, &blur, &pictures.before, &pictures.around, 2.0);
        // From what is blurred already, a pixel of it a step.
        spread_out(&commands, &blur, &pictures.around.both, &pictures.place, PLACE.1 as f32);
        commands.commit();
        self.committed("surroundings", &commands);
    }

    /// How bright each place is, and where 3D bodies are (its alpha), for the colour grade; None before the first `surroundings_pass`.
    pub(super) fn place_brightness(&self) -> Option<[Texture; 2]> {
        self.bloom.pictures.as_ref().map(|p| [p.place.both.clone(), p.before.clone()])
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
        shrink(&commands, &small, &colour, self.bodies_seen(), &pictures.small);
        draw(&commands, &lights, &pictures.lights, &[&pictures.small, &pictures.around.both, &pictures.place.both, &pictures.before], &[0.0; 4]);
        for glow in &pictures.glows {
            // A look-up at every second pixel, between two of them; at every one for a narrow blur.
            spread_out(&commands, &blur, &pictures.lights, glow, if glow.spread > 4.0 { 2.0 } else { 1.0 });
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

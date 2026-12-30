//! The blood's passes (render/blood.rs, blood.metal): the film on the ground over the painted
//! scenery, and the blood in flight, its particles' thickness summed up in a picture of its own
//! first, then drawn over the twin as one surface.

use super::*;
use crate::render::blood::film::{ACROSS, DEEPEST, PATCH};
use crate::render::blood::{CORNERS, Drawn, SIDE, Sheet};

/// The sides of the picture the spray is summed up in are whole numbers of this.
const ROOM: usize = 128;
/// How far around a particle it is drawn, in its radii (blood.metal, `BLOOD_WIDE`).
const WIDE: f32 = 2.2;
/// No particle is drawn with a smaller radius, in twin pixels: thinner instead.
const LEAST: f32 = 0.75;
/// Blood in flight is drawn larger than life, as true to size it is lost in the picture: this many times its
/// radius, and from afar at least as large as this many of the game's pixels for a ball of 1 cm (smaller ones by the
/// root of their size, so that specks stay specks).
const LARGER: f32 = 1.3;
const FROM_AFAR: f32 = 0.62;

#[derive(Default)]
pub(super) struct Blood {
    /// `fragment_blood_film`, `fragment_blood_drop` and `fragment_blood_spray`; None within once they failed.
    pipelines: Option<Option<(Sampled, Pipeline, Sampled)>>,
    /// The film's cells and the ground's heights.
    film: Option<(Texture, Texture)>,
    /// The spray's thickness.
    spray: Option<Texture>,
}

impl Renderer {
    fn blood_pipelines(&mut self) -> Option<(Sampled, Pipeline, Sampled)> {
        if self.blood.pipelines.is_none() {
            let make = |vertex: &str, fragment: &str, format: MTLPixelFormat, blend: Option<MTLBlendFactor>, over_twin: Option<usize>| -> Result<Pipeline, String> {
                let d = MTLRenderPipelineDescriptor::new();
                d.setVertexFunction(Some(&*function(&self.library, vertex)?));
                d.setFragmentFunction(Some(&*function(&self.library, fragment)?));
                // SAFETY: index 0 exists.
                let a = unsafe { d.colorAttachments().objectAtIndexedSubscript(0) };
                a.setPixelFormat(format);
                if let Some(rest) = blend {
                    a.setBlendingEnabled(true);
                    a.setSourceRGBBlendFactor(MTLBlendFactor::One);
                    a.setSourceAlphaBlendFactor(MTLBlendFactor::One);
                    a.setDestinationRGBBlendFactor(rest);
                    a.setDestinationAlphaBlendFactor(rest);
                }
                if let Some(samples) = over_twin {
                    d.setRasterSampleCount(samples);
                    d.setDepthAttachmentPixelFormat(MTLPixelFormat::Depth32Float);
                }
                self.device.newRenderPipelineStateWithDescriptor_error(&d).map_err(|e| format!("no pipeline {fragment}: {e}"))
            };
            let made = (|| {
                Ok::<_, String>((
                    Sampled::new(self.samples, |n| make("vertex_full", "fragment_blood_film", MTLPixelFormat::BGRA8Unorm, None, Some(n)))?,
                    make("vertex_blood_drop", "fragment_blood_drop", MTLPixelFormat::RG16Float, Some(MTLBlendFactor::One), None)?,
                    Sampled::new(self.samples, |n| make("vertex_full", "fragment_blood_spray", MTLPixelFormat::BGRA8Unorm, Some(MTLBlendFactor::OneMinusSourceAlpha), Some(n)))?,
                ))
            })();
            self.blood.pipelines = Some(made.map_err(|e| eprintln!("gorky17: warning: the blood: {e}")).ok());
        }
        self.blood.pipelines.clone().flatten()
    }

    /// The film's texture (its cells' depth and time) and the heights', with what changed put in.
    fn blood_textures(&mut self, sheet: &Sheet) -> Option<(Texture, Texture)> {
        let made = self.blood.film.is_none();
        if made {
            let make = |format, side| texture(&self.device, format, side, side, MTLTextureUsage::ShaderRead | MTLTextureUsage::RenderTarget, MTLStorageMode::Private).ok();
            self.blood.film = make(MTLPixelFormat::RG16Unorm, ACROSS).zip(make(MTLPixelFormat::R32Float, CORNERS));
        }
        let (film, heights) = self.blood.film.clone()?;
        if !(made || sheet.new || !sheet.changed.is_empty() || sheet.heights.is_some()) {
            return Some((film, heights));
        }
        // In a command buffer of its own, before the open pass's: frames still being drawn keep what they have.
        let commands = command_buffer(&self.queue)?;
        if made || sheet.new {
            let pass = MTLRenderPassDescriptor::renderPassDescriptor();
            // SAFETY: attachment 0 exists.
            let c = unsafe { pass.colorAttachments().objectAtIndexedSubscript(0) };
            c.setTexture(Some(&film));
            c.setLoadAction(MTLLoadAction::Clear);
            c.setClearColor(MTLClearColor { red: 0.0, green: 0.0, blue: 0.0, alpha: 0.0 });
            c.setStoreAction(MTLStoreAction::Store);
            commands.renderCommandEncoderWithDescriptor(&pass)?.endEncoding();
        }
        let blit = commands.blitCommandEncoder()?;
        let put = |t: &Texture, from: &Buffer, offset: usize, texel: usize, [x, y]: [usize; 2], side: usize| {
            // SAFETY: `side` rows of `side` texels lie at `offset` in the buffer and inside the texture at x, y.
            unsafe {
                blit.copyFromBuffer_sourceOffset_sourceBytesPerRow_sourceBytesPerImage_sourceSize_toTexture_destinationSlice_destinationLevel_destinationOrigin(
                    from, offset, side * texel, side * side * texel, MTLSize { width: side, height: side, depth: 1 }, t, 0, 0, MTLOrigin { x, y, z: 0 });
            }
        };
        if !sheet.changed.is_empty() {
            let cells: Vec<[u16; 2]> = sheet.changed.iter().map(|c| c.1).collect::<Vec<_>>().concat();
            let from = buffer(&self.device, &cells);
            for (i, (place, _)) in sheet.changed.iter().enumerate() {
                put(&film, &from, i * PATCH * PATCH * 4, 4, place.map(|v| v * PATCH), PATCH);
            }
        }
        if let Some(h) = &sheet.heights {
            put(&heights, &buffer(&self.device, h), 0, 4, [0, 0], CORNERS);
        }
        blit.endEncoding();
        commands.commit();
        self.committed("blood", &commands);
        Some((film, heights))
    }

    /// The film of blood over the plane just drawn into `target` (`plane_colours`), in `view`,
    /// inside `clip` (inclusive), by the map's own depths.
    pub fn blood_film(&mut self, target: Mem, depth: Mem, sheet: &Sheet, view: View, clip: [i32; 4]) {
        let Some((pipeline, _, _)) = self.blood_pipelines() else { return };
        // (Always: what changed is told once.)
        let Some((film, heights)) = self.blood_textures(sheet) else { return };
        let Some((map, depths)) = self.background_map.as_ref().and_then(|m| Some((m.texture.clone(), m.fine_depths.clone().or_else(|| m.depths.as_ref().map(|d| d.0.clone()))?))) else { return };
        let Some(plane) = self.plane_params(view, clip) else { return };
        let [left, top, right, bottom] = sheet.bounds;
        let Some(scissor) = self.plane_scissor(&plane, view, [left, top], [right, bottom]) else { return };
        let depth_state = self.depth_state(8, false);
        // The shader's `BloodFilm`.
        let g = &sheet.ground;
        let with = |v: [f32; 3], w: f32| [v[0], v[1], v[2], w];
        let [from, across, up, ahead] = sheet.camera;
        let rest = [
            with(from, if sheet.flat { -sheet.metre } else { sheet.metre }),
            with(across, sheet.screen[0]),
            with(up, sheet.screen[1]),
            with(ahead, sheet.now),
            [if g.walk() { 2.0 } else { 1.0 }, g.z0, g.height, g.focal],
            [g.pitch.sin(), g.pitch.cos(), g.rise, SIDE],
            [sheet.lies[0], sheet.lies[1], DEEPEST, CORNERS as f32],
        ];
        let mut params = [0.0f32; 48];
        params[..18].copy_from_slice(&plane);
        params[20..].copy_from_slice(rest.as_flattened());
        let encoder = self.encoder(target, Some(depth));
        encoder.setRenderPipelineState(pipeline.of(&self.pass));
        encoder.setDepthStencilState(Some(&depth_state));
        encoder.setTriangleFillMode(MTLTriangleFillMode::Fill);
        encoder.setScissorRect(scissor);
        // SAFETY: textures and `BloodFilm` (48 floats) as the shader declares them.
        unsafe {
            for (i, t) in [&depths, &film, &heights, &map].into_iter().enumerate() {
                encoder.setFragmentTexture_atIndex(Some(t), i);
            }
            encoder.setFragmentBytes_length_atIndex(NonNull::from(&params).cast(), std::mem::size_of_val(&params), 1);
            encoder.drawPrimitives_vertexStart_vertexCount(MTLPrimitiveType::Triangle, 0, 3);
        }
        encoder.setScissorRect(MTLScissorRect { x: 0, y: 0, width: self.size.0 as usize, height: self.size.1 as usize });
    }

    /// The blood in flight over `target`'s twin as it is now, behind what is nearer; `light`: how
    /// bright the ground there is.
    pub fn blood_spray(&mut self, target: Mem, depth: Option<Mem>, drops: &[Drawn], light: f32) {
        if self.plain || !self.depth_ready {
            return;
        }
        let Some((_, sum, over)) = self.blood_pipelines() else { return };
        let fit = self.shifted_fit(self.world_shift.unwrap_or([0.0; 2]));
        let (sx, sy) = (fit[0] / cols() as f32, fit[1] / H as f32);
        // In twin pixels, none too small for them or for the eye.
        let drops: Vec<Drawn> = drops.iter().map(|d| {
            let radius = (d.radius * LARGER).hypot(FROM_AFAR * d.thick.sqrt()) * sy;
            let drawn = radius.max(LEAST);
            // (A vertex's pixel centre is half a pixel further, as Direct3D's.)
            Drawn { at: [(d.at[0] + 0.5 + fit[4]) * sx, (d.at[1] + 0.5 + fit[5]) * sy], radius: drawn, along: [d.along[0] * sx, d.along[1] * sy], thick: d.thick * (radius / drawn).powi(2), ..*d }
        }).collect();
        let reach = drops.iter().fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |r, d| {
            let room = WIDE * d.radius + 2.0 + d.along[0].abs().max(d.along[1].abs());
            [r[0].min(d.at[0] - room), r[1].min(d.at[1] - room), r[2].max(d.at[0] + room), r[3].max(d.at[1] + room)]
        });
        let within = |v: f32, most: u32| v.clamp(0.0, most as f32) as usize;
        let (x, y) = (within(reach[0], self.size.0), within(reach[1], self.size.1));
        let (w, h) = (within(reach[2].ceil(), self.size.0).saturating_sub(x), within(reach[3].ceil(), self.size.1).saturating_sub(y));
        if w == 0 || h == 0 {
            return;
        }
        let room = [w, h].map(|v| v.next_multiple_of(ROOM));
        if self.blood.spray.as_ref().is_none_or(|t| t.width() < w || t.height() < h) {
            let size: [usize; 2] = std::array::from_fn(|k| room[k].max(self.blood.spray.as_ref().map_or(0, |t| [t.width(), t.height()][k])));
            self.blood.spray = texture(&self.device, MTLPixelFormat::RG16Float, size[0], size[1], MTLTextureUsage::RenderTarget | MTLTextureUsage::ShaderRead, MTLStorageMode::Private).ok();
        }
        let Some(picture) = self.blood.spray.clone() else { return };
        // The shader reads the depth twin.
        self.end_pass_for_depths();
        let Some(commands) = command_buffer(&self.queue) else { return };
        let size = [picture.width() as f32, picture.height() as f32];
        // The shader's `BloodSpray`.
        let params = [x as f32, y as f32, size[0], size[1], light, 0.0, 0.0, 0.0];
        let pass = MTLRenderPassDescriptor::renderPassDescriptor();
        // SAFETY: attachment 0 exists; buffers and textures as the shaders declare them (`Drawn` is its `BloodDrop`).
        unsafe {
            let c = pass.colorAttachments().objectAtIndexedSubscript(0);
            c.setTexture(Some(&picture));
            c.setLoadAction(MTLLoadAction::Clear);
            c.setClearColor(MTLClearColor { red: 0.0, green: 0.0, blue: 0.0, alpha: 0.0 });
            c.setStoreAction(MTLStoreAction::Store);
            let Some(encoder) = commands.renderCommandEncoderWithDescriptor(&pass) else { return };
            encoder.setRenderPipelineState(&sum);
            encoder.setVertexBuffer_offset_atIndex(Some(&buffer(&self.device, &drops)), 0, 0);
            encoder.setVertexBytes_length_atIndex(NonNull::from(&params).cast(), std::mem::size_of_val(&params), 1);
            encoder.setFragmentBytes_length_atIndex(NonNull::from(&params).cast(), std::mem::size_of_val(&params), 1);
            encoder.setFragmentTexture_atIndex(Some(&self.depth), 0);
            encoder.drawPrimitives_vertexStart_vertexCount_instanceCount(MTLPrimitiveType::Triangle, 0, 6, drops.len());
            encoder.endEncoding();
        }
        commands.commit();
        self.committed("blood", &commands);
        let encoder = self.encoder(target, depth);
        encoder.setRenderPipelineState(over.of(&self.pass));
        encoder.setDepthStencilState(Some(&self.depth_state(8, false)));
        encoder.setTriangleFillMode(MTLTriangleFillMode::Fill);
        encoder.setScissorRect(MTLScissorRect { x, y, width: w, height: h });
        // SAFETY: as above.
        unsafe {
            encoder.setFragmentTexture_atIndex(Some(&picture), 0);
            encoder.setFragmentBytes_length_atIndex(NonNull::from(&params).cast(), std::mem::size_of_val(&params), 1);
            encoder.drawPrimitives_vertexStart_vertexCount(MTLPrimitiveType::Triangle, 0, 3);
        }
        encoder.setScissorRect(MTLScissorRect { x: 0, y: 0, width: self.size.0 as usize, height: self.size.1 as usize });
        self.mark_newer(target.surface);
        let game = |v: usize, s: f32| v as f32 / s;
        self.drawn_over(target.surface, [game(x, sx) - 1.0, game(y, sy) - 1.0, game(x + w, sx) + 1.0, game(y + h, sy) + 1.0]);
    }
}

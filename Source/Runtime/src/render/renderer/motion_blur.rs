//! The motion blur's passes (render/motion_blur.rs, motion_blur.metal): what moves drawn once more
//! with its motions instead of its colours, the twin blurred along them into a picture of its own,
//! and that laid over the twin as the first draw of its next pass, after the shadow pass's light
//! and the mist. Those two are not in the twin yet when it is blurred: the shader adds them to what
//! it reads, which spares the twin a pass.

use super::*;
use crate::render::motion_blur::{Frame, TILE};

pub(super) struct MotionBlur {
    /// `fragment_motion`, `fragment_motion_blur`, `fragment_apply_motion_blur` and the first for the smooth
    /// models (`vertex_motion_smooth`); None once they failed.
    pipelines: Option<Option<[Pipeline; 4]>>,
    /// The motions, their depth buffer and the blurred picture, at the twin's size.
    pictures: Option<(Texture, Texture, Texture)>,
    /// The longest motions by tile, each rewritten once the GPU is done with it.
    tiles: Reuse<Texture>,
    /// The vertices and indices of what moves, likewise.
    meshes: Reuse<(Buffer, Buffer)>,
    /// The lists of the smooth models that move (`Lists`), likewise.
    lists: Reuse<Buffer>,
    /// The twin whose next pass is to have the blurred picture laid over it first
    /// (`apply_motion_blur`), and where.
    pub(super) pending: Option<(Mem, MTLScissorRect)>,
}

/// The shader's `MotionBlur`: the twin's size, a tile's and a game pixel's in its pixels, whether
/// the light and the mist are still to be added, and `--object-motion-blur-debug`.
#[repr(C)]
struct Params([f32; 2], [f32; 2], [f32; 2], u32, u32, u32, u32);

impl MotionBlur {
    pub(super) fn new() -> MotionBlur {
        MotionBlur { pipelines: None, pictures: None, tiles: Reuse::new(), meshes: Reuse::new(), lists: Reuse::new(), pending: None }
    }

    /// The blurred picture while it waits to be laid over the twin of `surface`.
    pub(super) fn waiting(&self, surface: u32) -> Option<Texture> {
        self.pending.filter(|p| p.0.surface == surface).and(self.pictures.as_ref()).map(|p| p.2.clone())
    }

    /// The twins have another size.
    pub(super) fn resized(&mut self) {
        self.pictures = None;
        self.pending = None;
    }
}

impl Renderer {
    fn motion_blur_pipelines(&mut self) -> Option<[Pipeline; 4]> {
        if self.motion_blur.pipelines.is_none() {
            let make = |vertex: &str, fragment: &str, format: MTLPixelFormat, depth: bool| -> Result<Pipeline, String> {
                let d = MTLRenderPipelineDescriptor::new();
                d.setVertexFunction(Some(&*function(&self.library, vertex)?));
                d.setFragmentFunction(Some(&*function(&self.library, fragment)?));
                // SAFETY: attachment 0 exists.
                unsafe { d.colorAttachments().objectAtIndexedSubscript(0) }.setPixelFormat(format);
                if depth {
                    d.setDepthAttachmentPixelFormat(MTLPixelFormat::Depth32Float);
                }
                self.device.newRenderPipelineStateWithDescriptor_error(&d).map_err(|e| format!("no pipeline {fragment}: {e}"))
            };
            let made = (|| {
                Ok::<_, String>([
                    make("vertex_motion", "fragment_motion", MTLPixelFormat::RG16Float, true)?,
                    make("vertex_full", "fragment_motion_blur", MTLPixelFormat::BGRA8Unorm, false)?,
                    make("vertex_full", "fragment_apply_motion_blur", MTLPixelFormat::BGRA8Unorm, true)?,
                    make("vertex_motion_smooth", "fragment_motion", MTLPixelFormat::RG16Float, true)?,
                ])
            })();
            self.motion_blur.pipelines = Some(made.map_err(|e| eprintln!("gorky17: warning: the motion blur: {e}")).ok());
        }
        self.motion_blur.pipelines.clone().flatten()
    }

    /// `target`'s twin as it is now blurred along `frame`'s motions, in a command buffer of its own,
    /// and laid over the twin when its next pass opens (`apply_motion_blur`).
    pub fn motion_blur_pass(&mut self, target: Mem, frame: &Frame) {
        let Some(index) = self.target_index(target.surface) else { return };
        if !self.depth_ready || self.plain || frame.indices.is_empty() && frame.models.is_empty() {
            return;
        }
        let Some([motion_pipeline, blur_pipeline, _, model_pipeline]) = self.motion_blur_pipelines() else { return };
        // The pass ends: the shaders read the twins. What waits for the twin's next pass goes on waiting.
        self.end_pass();
        let light = self.pending_light.filter(|m| m.surface == target.surface).and(self.light.clone());
        let mist = self.mist.pending.filter(|m| m.surface == target.surface).and(self.mist.full.clone());
        let colour = self.targets[index].color.clone();
        let (w, h) = (colour.width(), colour.height());
        let device = self.device.clone();
        if self.motion_blur.pictures.is_none() {
            let made = |format, usage, storage| texture(&device, format, w, h, usage, storage).ok();
            let read = MTLTextureUsage::RenderTarget | MTLTextureUsage::ShaderRead;
            self.motion_blur.pictures = (|| {
                Some((
                    made(MTLPixelFormat::RG16Float, read, MTLStorageMode::Private)?,
                    made(MTLPixelFormat::Depth32Float, MTLTextureUsage::RenderTarget, MTLStorageMode::Memoryless)?,
                    made(MTLPixelFormat::BGRA8Unorm, read, MTLStorageMode::Private)?,
                ))
            })();
        }
        let Some((motions, motions_depth, blurred)) = self.motion_blur.pictures.clone() else { return };
        let (cols, rows) = (frame.tiles.cols, frame.tiles.rows);
        let bytes: Vec<u8> = frame.tiles.motions.iter().flatten().flat_map(|v| v.to_ne_bytes()).collect();
        let tiles = match self.motion_blur.tiles.take_fitting(|t| (t.width(), t.height()) == (cols, rows)) {
            Some(t) => {
                mist::fill(&t, cols, rows, &bytes);
                t
            }
            None => match mist::filled(&device, MTLPixelFormat::RG32Float, cols, rows, &bytes) {
                Some(t) => t,
                None => return,
            },
        };
        let per_game = [w as f32 / self::cols() as f32, h as f32 / H as f32];
        // The part of the twin the blur can reach, in its pixels.
        let [x0, y0, x1, y1] = frame.bounds;
        let (left, top) = ((x0 * per_game[0]) as usize, (y0 * per_game[1]) as usize);
        let (right, bottom) = (((x1 * per_game[0]).ceil() as usize).min(w), ((y1 * per_game[1]).ceil() as usize).min(h));
        if left >= right || top >= bottom {
            return;
        }
        let scissor = MTLScissorRect { x: left, y: top, width: right - left, height: bottom - top };
        let params = Params([w as f32, h as f32], per_game.map(|v| v * TILE), per_game, light.is_some() as u32, mist.is_some() as u32, crate::state().object_motion_blur_debug & 1, 0);
        let (vertex_bytes, index_bytes) = (std::mem::size_of_val(&frame.vertices[..]), std::mem::size_of_val(&frame.indices[..]));
        let mesh = self.motion_blur.meshes.take_fitting(|(v, i)| v.length() >= vertex_bytes && i.length() >= index_bytes);
        // Made with room to spare: the next frames move about as much.
        let mesh = mesh.unwrap_or_else(|| (new_buffer(&device, vertex_bytes.next_power_of_two()), new_buffer(&device, index_bytes.next_power_of_two())));
        // SAFETY: buffers no command buffer uses (new, or given back by `Reuse`), each sliced once.
        unsafe {
            contents_mut(&mesh.0, frame.vertices.len()).copy_from_slice(&frame.vertices);
            contents_mut(&mesh.1, frame.indices.len()).copy_from_slice(&frame.indices);
        }
        let mut lists = models::Lists::new();
        let places: Vec<[usize; 3]> = frame.models.iter().map(|m| [lists.add(&m.model.control), lists.add(&m.model.faces), lists.add(&m.motions)]).collect();
        let bytes = lists.bytes();
        let lists = self.motion_blur.lists.take_fitting(|b| b.length() >= bytes.len()).unwrap_or_else(|| new_buffer(&device, bytes.len().next_power_of_two()));
        // SAFETY: as above.
        unsafe { contents_mut(&lists, bytes.len()) }.copy_from_slice(bytes);
        let nearest = self.cached_depth_state(D3DCMP_LESSEQUAL, true);
        let Some(commands) = command_buffer(&self.queue) else { return };
        let pass = MTLRenderPassDescriptor::renderPassDescriptor();
        // SAFETY: attachment 0 exists; textures and buffers as the shaders declare them, the indices
        // below the vertex count (`note_draw`), and the scissor lies within the targets.
        unsafe {
            let c = pass.colorAttachments().objectAtIndexedSubscript(0);
            c.setTexture(Some(&motions));
            c.setLoadAction(MTLLoadAction::Clear);
            c.setClearColor(MTLClearColor { red: 0.0, green: 0.0, blue: 0.0, alpha: 0.0 });
            c.setStoreAction(MTLStoreAction::Store);
            let d = pass.depthAttachment();
            d.setTexture(Some(&motions_depth));
            d.setLoadAction(MTLLoadAction::Clear);
            d.setClearDepth(1.0);
            d.setStoreAction(MTLStoreAction::DontCare);
            let Some(encoder) = commands.renderCommandEncoderWithDescriptor(&pass) else { return };
            encoder.setRenderPipelineState(&motion_pipeline);
            encoder.setDepthStencilState(Some(&nearest));
            encoder.setDepthClipMode(MTLDepthClipMode::Clamp);
            encoder.setVertexBuffer_offset_atIndex(Some(&mesh.0), 0, 0);
            encoder.setFragmentTexture_atIndex(Some(&self.depth), 0);
            encoder.setFragmentBytes_length_atIndex(NonNull::from(&params).cast(), std::mem::size_of::<Params>(), 0);
            if !frame.indices.is_empty() {
                encoder.drawIndexedPrimitives_indexCount_indexType_indexBuffer_indexBufferOffset(MTLPrimitiveType::Triangle, frame.indices.len(), MTLIndexType::UInt32, &mesh.1, 0);
            }
            if !frame.models.is_empty() {
                encoder.setRenderPipelineState(&model_pipeline);
            }
            for (m, at) in frame.models.iter().zip(&places) {
                self.draw_model_motion(&encoder, &m.model, m.shift, &lists, *at);
            }
            encoder.endEncoding();
            let pass = MTLRenderPassDescriptor::renderPassDescriptor();
            let c = pass.colorAttachments().objectAtIndexedSubscript(0);
            c.setTexture(Some(&blurred));
            // Not blurred outside the scissor, whose edge `apply_motion_blur` reads past.
            c.setLoadAction(MTLLoadAction::Clear);
            c.setClearColor(MTLClearColor { red: 0.0, green: 0.0, blue: 0.0, alpha: 0.0 });
            c.setStoreAction(MTLStoreAction::Store);
            let Some(encoder) = commands.renderCommandEncoderWithDescriptor(&pass) else { return };
            encoder.setRenderPipelineState(&blur_pipeline);
            encoder.setScissorRect(scissor);
            for (i, t) in [&colour, light.as_ref().unwrap_or(&self.white), mist.as_ref().unwrap_or(&self.white), &motions, &tiles, &self.depth].into_iter().enumerate() {
                encoder.setFragmentTexture_atIndex(Some(t), i);
            }
            encoder.setFragmentBytes_length_atIndex(NonNull::from(&params).cast(), std::mem::size_of::<Params>(), 0);
            encoder.drawPrimitives_vertexStart_vertexCount(MTLPrimitiveType::Triangle, 0, 3);
            encoder.endEncoding();
        }
        commands.commit();
        self.motion_blur.tiles.keep(tiles, commands.clone());
        self.motion_blur.meshes.keep(mesh, commands.clone());
        self.motion_blur.lists.keep(lists, commands.clone());
        self.committed("motion blur", &commands);
        self.motion_blur.pending = Some((target, scissor));
        self.mark_newer(target.surface);
        self.drawn_over(target.surface, [x0 - 1.0, y0 - 1.0, x1 + 1.0, y1 + 1.0]);
    }

    /// The blurred picture over the open pass's twin where something moves (its pass's first draw
    /// after the light and the mist, `MotionBlur::pending`).
    pub(super) fn apply_motion_blur(&mut self, encoder: &Encoder, scissor: MTLScissorRect) {
        let (Some([_, _, apply, _]), Some((_, _, blurred))) = (self.motion_blur_pipelines(), self.motion_blur.pictures.clone()) else { return };
        encoder.setRenderPipelineState(&apply);
        encoder.setDepthStencilState(Some(&self.depth_state(8, false)));
        encoder.setScissorRect(scissor);
        // SAFETY: texture 0 as the shader declares it, the twin's size.
        unsafe {
            encoder.setFragmentTexture_atIndex(Some(&blurred), 0);
            encoder.drawPrimitives_vertexStart_vertexCount(MTLPrimitiveType::Triangle, 0, 3);
        }
        encoder.setScissorRect(MTLScissorRect { x: 0, y: 0, width: blurred.width(), height: blurred.height() });
    }
}

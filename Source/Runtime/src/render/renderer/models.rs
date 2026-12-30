//! The smooth models on the GPU (render/models/loop_subdivision/gpu.rs, models.metal): their buffers, and the
//! draw the scene, the outlines and the motion blur share.

use super::*;
use crate::render::models::{Fixed, SmoothModel};
use std::rc::Rc;

/// Frames after which a part not drawn any more gives its buffer back.
const UNUSED: u32 = 600;

/// The shader's `SmoothPlace`.
#[repr(C)]
#[derive(Clone, Copy)]
struct Place([f32; 8], [f32; 4], [f32; 2], u32, u32);

/// A part's `Fixed` in one buffer: where each of its lists begins.
struct Kept {
    buffer: Buffer,
    triangles: usize,
    start: usize,
    terms: usize,
    points: usize,
    groups: usize,
    positions: usize,
    uv: usize,
    shares: usize,
    /// The frame it was last drawn in.
    used: u32,
}

#[derive(Default)]
pub(super) struct Models {
    kept: HashMap<u64, Kept>,
}

/// A smooth model's draw with its values in the GPU's buffers.
pub(super) struct ModelDraw {
    pub(super) model: Rc<SmoothModel>,
    control: (Buffer, usize),
    faces: (Buffer, usize),
    colours: (Buffer, usize),
    normals: Option<(Buffer, usize)>,
    uv: Option<(Buffer, usize)>,
    /// The world's shift on the screen (`Renderer::world`).
    pub(super) shift: [f32; 2],
}

/// Lists written one after the other into one buffer, each where the GPU may be told to start.
pub(super) struct Lists {
    bytes: Vec<u8>,
}

impl Lists {
    pub(super) fn new() -> Lists {
        Lists { bytes: Vec::new() }
    }

    /// Adds `values`; where they begin.
    pub(super) fn add<T: Copy>(&mut self, values: &[T]) -> usize {
        self.bytes.resize(self.bytes.len().next_multiple_of(256), 0);
        let at = self.bytes.len();
        // SAFETY: plain numbers without gaps (`Fixed`, `SmoothModel`), read as bytes.
        self.bytes.extend_from_slice(unsafe { std::slice::from_raw_parts(values.as_ptr().cast::<u8>(), std::mem::size_of_val(values)) });
        at
    }

    pub(super) fn bytes(&self) -> &[u8] {
        &self.bytes
    }
}

impl Models {
    /// Makes sure `fixed` is on the GPU.
    fn keep(&mut self, device: &ProtocolObject<dyn MTLDevice>, fixed: &Fixed, frame: u32) {
        if let Some(k) = self.kept.get_mut(&fixed.id) {
            k.used = frame;
            return;
        }
        // (Metal holds a buffer until the command buffers that read it are done.)
        self.kept.retain(|_, k| frame.wrapping_sub(k.used) < UNUSED);
        let mut l = Lists::new();
        let (triangles, start, terms) = (l.add(&fixed.triangles), l.add(&fixed.start), l.add(&fixed.terms));
        let (points, groups, positions) = (l.add(&fixed.points), l.add(&fixed.groups), l.add(&fixed.positions));
        let (uv, shares) = (l.add(&fixed.uv), l.add(&fixed.shares));
        self.kept.insert(fixed.id, Kept { buffer: buffer(device, l.bytes()), triangles, start, terms, points, groups, positions, uv, shares, used: frame });
    }

    /// Draws `model` with the pipeline set: the faces the game drew whole, then of those beside them the
    /// triangles turned the same way. `on_screen`: added to its places (game pixels).
    fn draw(&self, encoder: &Encoder, model: &SmoothModel, control: (&Buffer, usize), faces: (&Buffer, usize), on_screen: [f32; 2]) {
        let Some(k) = self.kept.get(&model.fixed.id) else { return };
        let (projection, perspective) = model.projection.numbers();
        let [x, y, z] = model.shift;
        let place = Place(projection, [x, y, z, perspective as u32 as f32], on_screen, model.fixed.per_face as u32, !model.normals.is_empty() as u32);
        let (count, beside) = (3 * model.fixed.triangles.len(), model.faces.len() - model.visible);
        // SAFETY: buffers as models.metal declares them; the faces, points and control points the
        // lists name are the part's own (`Fixed::new`, `smooth_model`).
        unsafe {
            encoder.setVertexBytes_length_atIndex(NonNull::from(&place).cast(), std::mem::size_of::<Place>(), 0);
            for (i, (b, at)) in [(2, control), (3, (&k.buffer, k.start)), (4, (&k.buffer, k.terms)), (5, (&k.buffer, k.points)), (6, faces), (8, (&k.buffer, k.shares))] {
                encoder.setVertexBuffer_offset_atIndex(Some(b), at, i);
            }
            let faces = |cull: MTLCullMode, first: usize, n: usize| {
                if n > 0 {
                    encoder.setCullMode(cull);
                    encoder.drawIndexedPrimitives_indexCount_indexType_indexBuffer_indexBufferOffset_instanceCount_baseVertex_baseInstance(MTLPrimitiveType::Triangle, count, MTLIndexType::UInt16, &k.buffer, k.triangles, n, 0, first);
                }
            };
            faces(MTLCullMode::None, 0, model.visible);
            // Metal's front runs clockwise on the screen.
            faces(if model.clockwise { MTLCullMode::Back } else { MTLCullMode::Front }, model.visible, beside);
        }
        encoder.setCullMode(MTLCullMode::None);
    }
}

impl Renderer {
    /// Whether the GPU works the smooth models out; not for the studies that look at each vertex.
    pub fn smooths_models(&self) -> bool {
        let s = crate::state();
        !s.smooth_on_cpu && !s.log_slivers && self.exact_depth.is_none() && self.texture_dump.is_none()
    }

    /// The model's values in the open pass's buffers.
    pub(super) fn model_draw(&mut self, model: &Rc<SmoothModel>) -> ModelDraw {
        self.models.keep(&self.device, &model.fixed, crate::state().ddraw.frames);
        ModelDraw {
            control: self.arena_slice(&model.control),
            faces: self.arena_slice(&model.faces),
            colours: self.arena_slice(&model.colours),
            normals: (!model.normals.is_empty()).then(|| self.arena_slice(&model.normals)),
            uv: model.uv.as_ref().map(|uv| self.arena_slice(uv)),
            shift: self.world().unwrap_or_default(),
            model: model.clone(),
        }
    }

    /// Draws it with the pipeline set, one of `vertex_3d_smooth`'s.
    pub(super) fn draw_model(&self, encoder: &Encoder, draw: &ModelDraw) {
        let Some(k) = self.models.kept.get(&draw.model.fixed.id) else { return };
        let (uv, uv_at) = draw.uv.as_ref().map_or((&k.buffer, k.uv), |(b, at)| (b, *at));
        // SAFETY: as `Models::draw`.
        unsafe {
            encoder.setVertexBuffer_offset_atIndex(Some(&k.buffer), k.groups, 7);
            encoder.setVertexBuffer_offset_atIndex(Some(&draw.colours.0), draw.colours.1, 9);
            encoder.setVertexBuffer_offset_atIndex(Some(uv), uv_at, 10);
            // (Without normals never read.)
            let (normals, at) = draw.normals.as_ref().unwrap_or(&draw.colours);
            encoder.setVertexBuffer_offset_atIndex(Some(normals), *at, 13);
        }
        self.models.draw(encoder, &draw.model, (&draw.control.0, draw.control.1), (&draw.faces.0, draw.faces.1), draw.shift);
    }

    /// Draws a model's motions (`vertex_motion_smooth`), its lists at these places in `lists`: control
    /// points, faces, motions.
    pub(super) fn draw_model_motion(&self, encoder: &Encoder, model: &SmoothModel, shift: [f32; 2], lists: &Buffer, [control, faces, motions]: [usize; 3]) {
        let Some(k) = self.models.kept.get(&model.fixed.id) else { return };
        // SAFETY: as `Models::draw`; a motion for each position (`note_draw`).
        unsafe {
            encoder.setVertexBuffer_offset_atIndex(Some(&k.buffer), k.positions, 11);
            encoder.setVertexBuffer_offset_atIndex(Some(lists), motions, 12);
        }
        self.models.draw(encoder, model, (lists, control), (lists, faces), shift);
    }
}

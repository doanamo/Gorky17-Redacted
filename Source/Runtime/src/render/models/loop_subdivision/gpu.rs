//! loop_subdivision/gpu.rs: the smoothing done by the GPU (models.metal, renderer/models.rs; the way
//! before, `smooth`, with `--smooth-on-cpu`; `Runtime/Models.md`, "Smoothed on the GPU").
//!
//! Each final point is a fixed weighted sum of the part's control points (`control_points`: the
//! original ones, moved out by the size kept). Those sums, and all else of a part that no pose
//! changes, go to the GPU once (`Fixed`). A draw sends only the control points turned to the camera,
//! the colours of the smooth groups and which faces to draw (`SmoothModel`), and the vertex function
//! works out what `smooth` did: the same sums, colours and texture, the triangles face for face. The
//! faces the game culled beside those it drew go in a draw of their own, whose triangles turned away
//! the GPU culls.
//!
//! **What still comes from the mesh the game draws:** which faces are visible and the light on their
//! corners (`drawn`, `vertices`). A mesh of our own on the game's skeleton (`models/skin.rs`) needs its
//! own answer to both; the rest takes any.

use super::*;
use crate::render::model_light::View;
use crate::render::models::normals::normals;
use std::sync::atomic::{AtomicU64, Ordering};

/// What a final point takes from a control point, as models.metal reads it.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Term {
    weight: f32,
    from: u32,
}

/// One of a face's points: where in the face its texture comes from, and which final point it is.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct FacePoint {
    texture: [f32; 3],
    point: u32,
}

/// All of a part that no pose changes.
pub struct Fixed {
    /// Its own number: what the renderer knows its copy by.
    pub id: u64,
    /// Points a face, and the triangles every face is cut into, by those points.
    pub per_face: usize,
    pub triangles: Vec<[u16; 3]>,
    /// Final point i's terms are `terms[start[i]..start[i + 1]]`.
    pub start: Vec<u32>,
    pub terms: Vec<Term>,
    /// Per face its points.
    pub points: Vec<FacePoint>,
    /// Per face its corners' smooth groups, and its corners' position indices.
    pub groups: Vec<[u16; 4]>,
    pub positions: Vec<[u16; 4]>,
    /// Per face its corners' texture coordinates.
    pub uv: Vec<[[f32; 2]; 3]>,
    /// Per point of a face its corners' shares (`Blend::shares`), and what they add up to.
    pub shares: Vec<[u32; 4]>,
    /// Per face its corners' control points.
    corners: Vec<[u16; 3]>,
}

impl Fixed {
    /// None for a part with more faces or positions than 16 bits count.
    pub fn new(layout: &LoopLayout) -> Option<Fixed> {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let n = layout.weights.len();
        let small = |v: u32| u16::try_from(v).ok();
        let four = |[a, b, c]: [u32; 3]| Some([small(a)?, small(b)?, small(c)?, 0]);
        let rows = |sums: &Sums, i: usize| -> Stencil { (sums.start[i] as usize..sums.start[i + 1] as usize).map(|t| (sums.from[t] as u32, sums.weight[t])).collect() };
        let coarse: Vec<Stencil> = (0..layout.coarse.len()).map(|i| rows(&layout.coarse, i)).collect();
        let moved = (0..layout.moved.len()).map(|i| combine(&rows(&layout.moved, i), &coarse));
        let edges = layout.edges.iter().map(|&[a, b, c, d]| combine(&[(a as u32, 0.375), (b as u32, 0.375), (c as u32, 0.125), (d as u32, 0.125)], &coarse));
        let (mut start, mut terms) = (vec![0], Vec::new());
        for sum in moved.chain(edges) {
            terms.extend(sum.iter().filter(|t| t.1 != 0.0).map(|&(from, weight)| Term { weight, from }));
            start.push(terms.len() as u32);
        }
        let corner: [usize; 3] = std::array::from_fn(|k| layout.weights.iter().position(|w| w[k] == 1.0).unwrap_or(0));
        small(layout.ids.len() as u32)?;
        Some(Fixed {
            id: NEXT.fetch_add(1, Ordering::Relaxed),
            per_face: n,
            triangles: layout.corners.clone(),
            start,
            terms,
            points: layout.points.iter().enumerate().map(|(i, &p)| FacePoint { texture: layout.texture.get(i).copied().unwrap_or(layout.weights[i % n]), point: p as u32 }).collect(),
            groups: layout.shade.group.iter().map(|&g| four(g)).collect::<Option<_>>()?,
            positions: layout.ids.iter().map(|&p| four(p)).collect::<Option<_>>()?,
            uv: layout.uv.clone(),
            shares: layout.weights.iter().map(|w| [0, 1, 2, 3].map(|k| (w.get(k).copied().unwrap_or(1.0) * shares(layout.steps)) as u32)).collect(),
            // The original points keep their numbers, those of the control points.
            corners: layout.points.chunks_exact(n).map(|p| corner.map(|k| p[k])).collect(),
        })
    }
}

/// A smoothed part's draw, for the GPU to work out.
pub struct SmoothModel {
    pub fixed: Rc<Fixed>,
    /// The control points turned to the camera, before its `shift`.
    /// Its last number is the normal there (`normals::packed`), 0 without.
    pub control: Vec<[f32; 4]>,
    /// Per smooth group its normal (`Normals::groups`); empty without.
    pub normals: Vec<[f32; 4]>,
    pub shift: [f32; 3],
    pub projection: Projection,
    /// Per smooth group its two colours (`wide`).
    pub colours: Vec<[u32; 4]>,
    /// The faces drawn: first those the game drew, `visible` of them, then those beside them.
    pub faces: Vec<u16>,
    pub visible: usize,
    /// Texture coordinates per face, where they are not the model's (an effect pass, a turned label).
    pub uv: Option<Vec<[[f32; 2]; 3]>>,
    /// The drawn triangles run clockwise on the screen.
    pub clockwise: bool,
    /// Per control point its place on the screen: the surface lies within them.
    pub screen: Vec<[f32; 2]>,
}

impl SmoothModel {
    /// The rectangle its surface lies in (game pixels): left, top, right, bottom.
    pub fn bounds(&self) -> [f32; 4] {
        self.screen.iter().fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |r, p| [r[0].min(p[0]), r[1].min(p[1]), r[2].max(p[0]), r[3].max(p[1])])
    }

    /// Per face drawn its corners' control points on the screen, and their position indices.
    pub fn triangles(&self) -> impl Iterator<Item = [([f32; 2], u16); 3]> + '_ {
        self.faces.iter().map(|&f| {
            let (corners, positions) = (self.fixed.corners[f as usize], self.fixed.positions[f as usize]);
            std::array::from_fn(|k| (self.screen[corners[k] as usize], positions[k]))
        })
    }
}

/// `smooth`'s draw for the GPU. `posed`: the part's points in the pose of the moment, by position index.
#[allow(clippy::too_many_arguments)]
pub fn smooth_model(faces: &[Face], drawn: &[[u16; 3]], vertices: &[Vertex], transform: &Transform, perspective: bool, layout: &LoopLayout, fixed: &Rc<Fixed>, posed: &[[f32; 3]], keep: f32) -> Option<SmoothModel> {
    SCRATCH.with_borrow_mut(|s| {
        s.visible.clear();
        s.visible.extend((0..faces.len()).filter(|&i| faces[i].visible));
        if s.visible.len() != drawn.len() {
            return None;
        }
        let projection = fit_draw(faces, &s.visible, drawn, vertices, transform, perspective)?;
        let at = |f: u32, k: u8| posed.get(faces[f as usize].position[k as usize] as usize).copied();
        // Every position the faces name is one of the part's points.
        layout.slots.iter().all(|&(f, k)| at(f, k).is_some()).then_some(())?;
        control_points(layout, |f, k| at(f, k).unwrap_or_default(), keep, &mut s.place, &mut s.original, &mut s.short);
        let shift = turn_to_camera(&mut s.place, transform);
        let normals = View::now().filter(|_| crate::render::model_light::on()).and_then(|view| normals(faces, &layout.shade, &layout.slots, posed, transform, &view));
        s.screen.clear();
        s.screen.extend_from_slice(&s.place);
        projection.points(&mut s.screen, shift)?;
        faces_beside(faces, &s.visible, layout, &mut s.near_drawn, &mut s.beside);
        let as_layout = same_texture(drawn, &s.visible, vertices, layout);
        let shade = Shade::new(&layout.shade, drawn, &s.visible, vertices);
        let scale = 256.0 / shares(layout.steps);
        Some(SmoothModel {
            fixed: fixed.clone(),
            control: match &normals {
                Some(n) => s.place.iter().zip(&n.points).map(|(&[x, y, z, _], &n)| [x, y, z, n]).collect(),
                None => s.place.clone(),
            },
            normals: normals.map_or_else(Vec::new, |n| n.groups),
            shift,
            projection,
            colours: shade.group.iter().map(|&c| wide(c, scale)).collect(),
            faces: s.visible.iter().chain(&s.beside).map(|&f| f as u16).collect(),
            visible: s.visible.len(),
            uv: (!as_layout).then(|| drawn_texture(faces, drawn, &s.visible, vertices)),
            clockwise: drawn_side(drawn, vertices) > 0.0,
            screen: s.screen.iter().map(|&[x, y, ..]| [x, y]).collect(),
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The sums the GPU gets give the points `smooth_with` works out from the step before.
    #[test]
    fn the_sums_give_the_same_points() {
        let at = [[0.0, 0.0, 0.0], [4.0, 0.0, 1.0], [0.0, 5.0, 2.0], [1.0, 1.0, 6.0]];
        let uv = [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]];
        let faces = [[0, 2, 1], [0, 1, 3], [1, 2, 3], [2, 0, 3]].map(|p: [u32; 3]| Face { position: p, vertex: p, at: p.map(|i| at[i as usize]), visible: true, uv });
        let mut layout = build(&faces, -2.0, None, None, None, &[], 2);
        follow_texture(&mut layout, &faces, 3.0);
        let fixed = Fixed::new(&layout).expect("a small part");
        let (mut place, mut original, mut short, mut coarse, mut last) = (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
        control_points(&layout, corner_of(&faces), 3.0, &mut place, &mut original, &mut short);
        layout.coarse.all(&place, &mut coarse);
        layout.moved.all(&coarse, &mut last);
        edge_points(&coarse, &layout.edges, &mut last);
        assert_eq!(fixed.start.len(), last.len() + 1);
        for (p, &[start, end]) in last.iter().zip(fixed.start.array_windows()) {
            for c in 0..3 {
                let sum: f32 = fixed.terms[start as usize..end as usize].iter().map(|t| t.weight * place[t.from as usize][c]).sum();
                assert!((sum - p[c]).abs() < 1e-5, "{sum} for {}", p[c]);
            }
        }
        assert_eq!((fixed.points.len(), fixed.shares[0][3]), (4 * fixed.per_face, 4));
    }
}

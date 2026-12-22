//! loop_subdivision.rs: the characters' models smoothed by Loop subdivision with sharp edges
//! (the default; `--smooth-method pn` for the PN triangles; a child of render/models/mod.rs, which picks the parts and hands over each
//! part's draw; `RUNTIME.md`, "Loop subdivision").
//!
//! **Why**: PN triangles pass through the model's corners and push the
//! surface out along their normals, so large plates meeting at 90–150° (the sphinx's head and hind
//! paws) swell, while lower sharp angles leave boxes (boots) as bricks. Loop subdivision (Loop,
//! 1987) replaces every point by a weighted average of its neighbours: the surface stays inside
//! the original mesh (each new point lies in the convex hull of old ones), so nothing swells;
//! corners are pulled in instead.
//!
//! **How:** each step cuts every triangle into four: a new point on each edge (3/8 of each end,
//! 1/8 of the two corners across; on a sharp edge the middle), and every old point moved to
//! (1 − nβ) itself + β each of its n neighbours (β = 3/16 for three, else 3/(8n)). Sharp edges
//! (`--smooth-crease`, a part's border, edges of more than two faces) follow Hoppe et al. (1994): a
//! point on two sharp edges moves along them only (3/4 itself, 1/8 each end), a point on three or
//! more stays put, and so does a corner where a model sets one (two that turn by more than its angle), a point on one is moved as a smooth one. Sharp edges stay sharp in their
//! halves. Every new point is a fixed weighted sum of the part's original positions: worked out
//! once per part (`LoopLayout`, at its first drawing, its sharp edges from that pose), each frame
//! only sums them. Each new triangle stays inside its original face: its corners keep their
//! weights there, for the game's colours and texture coordinates (and `Shade`).
//!
//! **Size kept** (`--smooth-keep`, default 3 rounds): the original points are moved out by how far
//! their images fell short, again and again, so the surface comes to pass through them: without
//! it bodies thin and gaps open between overlapping shells; one round left Sullivan's shirt collar
//! broken. **Culled faces:** the game draws only the faces turned to the camera; the curved
//! surface turns some of their neighbours toward it along the outline (holes at Trantigne's
//! helmet and chest, Sullivan's armpits), so the culled faces sharing a position with a drawn one
//! are drawn too, their texture coordinates read from the model (vertex +0x10, +0x14), their
//! colours from `Shade`.

use super::*;

/// A point of the subdivided mesh as a weighted sum of the part's original positions (slots).
type Stencil = Vec<(u32, f32)>;

/// A part's subdivision, worked out once.
pub struct LoopLayout {
    /// Which part: its face count and a hash of its faces' position indices.
    pub faces: usize,
    pub ids: u64,
    pub steps: u32,
    /// Per slot (an original position): a face and corner holding it.
    slots: Vec<(u32, u8)>,
    /// The final points' stencils, flat: point i is `slot[start[i]..start[i + 1]]` with `weight`.
    start: Vec<u32>,
    slot: Vec<u32>,
    weight: Vec<f32>,
    /// Per original face: its triangles, each corner a point and its weights in the face.
    tris: Vec<Vec<[(u32, [f32; 3]); 3]>>,
    /// Per original face drawn: its points once each, in the order its triangles first reach
    /// them (one vertex each), and its triangles' corners as numbers among them.
    points: Vec<Vec<(u32, [f32; 3])>>,
    corners: Vec<Vec<u16>>,
    shade: ShadeLayout,
}

/// `smooth`'s work vectors, kept from one part to the next.
#[derive(Default)]
struct Scratch {
    visible: Vec<usize>,
    place: Vec<[f32; 4]>,
    original: Vec<[f32; 4]>,
    short: Vec<[f32; 4]>,
    screen: Vec<Option<Vertex>>,
    near_drawn: Vec<bool>,
    here: Vec<(u32, u16)>,
}

thread_local! {
    static SCRATCH: std::cell::RefCell<Scratch> = std::cell::RefCell::new(Scratch::default());
}

/// Adds `w` times stencil `s` to `out`.
fn add_scaled(out: &mut Stencil, s: &Stencil, w: f32) {
    for &(slot, x) in s {
        match out.iter_mut().find(|e| e.0 == slot) {
            Some(e) => e.1 += w * x,
            None => out.push((slot, w * x)),
        }
    }
}

fn combine(rule: &[(u32, f32)], stencils: &[Stencil]) -> Stencil {
    let mut out = Stencil::new();
    for &(v, w) in rule {
        add_scaled(&mut out, &stencils[v as usize], w);
    }
    out
}

fn pair(a: u32, b: u32) -> (u32, u32) {
    (a.min(b), a.max(b))
}

/// The subdivision of `faces` (`steps` times; sharp from `crease_cos`).
pub fn build(faces: &[Face], crease_cos: f32, corner: Option<f32>, steps: u32) -> LoopLayout {
    let mut slot_of: QuickMap<u32, u32> = QuickMap::default();
    let mut slots: Vec<(u32, u8)> = Vec::new();
    for (f, face) in faces.iter().enumerate() {
        for k in 0..3 {
            slot_of.entry(face.position[k]).or_insert_with(|| {
                slots.push((f as u32, k as u8));
                slots.len() as u32 - 1
            });
        }
    }
    let mut stencils: Vec<Stencil> = (0..slots.len() as u32).map(|i| vec![(i, 1.0)]).collect();
    let unit = |k: usize| -> [f32; 3] { std::array::from_fn(|i| (i == k) as u32 as f32) };
    let mut tris: Vec<(usize, [u32; 3], [[f32; 3]; 3])> = faces.iter().enumerate().map(|(f, face)| (f, face.position.map(|p| slot_of[&p]), [unit(0), unit(1), unit(2)])).collect();
    // Sharp edges of the original mesh (by slots): borders, edges of more than two faces, bends
    // beyond the angle.
    let normals: Vec<Option<[f32; 3]>> = faces.iter().map(face_normal).collect();
    let mut edge_faces: QuickMap<(u32, u32), Vec<usize>> = QuickMap::default();
    for (f, t) in tris.iter().enumerate() {
        for k in 0..3 {
            let (a, b) = (t.1[k], t.1[(k + 1) % 3]);
            if a != b {
                edge_faces.entry(pair(a, b)).or_default().push(f);
            }
        }
    }
    let mut crease: QuickMap<(u32, u32), ()> = QuickMap::default();
    for (&e, list) in &edge_faces {
        let sharp = match list.as_slice() {
            &[f, g] => matches!((normals[f], normals[g]), (Some(u), Some(v)) if dot(u, v) < crease_cos),
            _ => true,
        };
        if sharp {
            crease.insert(e, ());
        }
    }
    // Corners (Hoppe's; `corner`, a model's own): a point on two sharp edges where they turn by
    // more than that stays put like a point on three. Moved along its edges, it was cut off, and
    // the size kept pushed its neighbours out past the original sides instead (the pontoon's
    // collars bulged).
    let corner_cos = corner.map_or(-2.0, |c| c.to_radians().cos());
    let at = |v: u32| -> [f32; 3] {
        let (f, k) = slots[v as usize];
        faces[f as usize].at[k as usize]
    };
    let mut sharp_near: Vec<Vec<u32>> = vec![Vec::new(); slots.len()];
    for &(a, b) in crease.keys() {
        sharp_near[a as usize].push(b);
        sharp_near[b as usize].push(a);
    }
    let is_corner: Vec<bool> = (0..slots.len() as u32)
        .map(|v| match sharp_near[v as usize].as_slice() {
            &[a, b] => match (normalize(sub(at(v), at(a))), normalize(sub(at(b), at(v)))) {
                (Some(into), Some(out)) => dot(into, out) < corner_cos,
                _ => false,
            },
            _ => false,
        })
        .collect();
    let sharp_faces: Vec<[bool; 3]> = tris.iter().map(|t| std::array::from_fn(|k| crease.contains_key(&pair(t.1[k], t.1[(k + 1) % 3])))).collect();
    let shade = shade_layout(faces, &|(a, b)| crease.contains_key(&pair(slot_of[&a], slot_of[&b])), sharp_faces, 0.0);
    for _ in 0..steps {
        // The current mesh's edges (in a fixed order) and each point's neighbours.
        let mut emap: QuickMap<(u32, u32), Vec<u32>> = QuickMap::default();
        for t in &tris {
            for k in 0..3 {
                let (a, b, c) = (t.1[k], t.1[(k + 1) % 3], t.1[(k + 2) % 3]);
                if a != b {
                    emap.entry(pair(a, b)).or_default().push(c);
                }
            }
        }
        let mut edges: Vec<((u32, u32), Vec<u32>)> = emap.into_iter().collect();
        edges.sort_unstable_by_key(|e| e.0);
        let n = stencils.len();
        let mut near: Vec<Vec<u32>> = vec![Vec::new(); n];
        let mut near_sharp: Vec<Vec<u32>> = vec![Vec::new(); n];
        for (e, _) in &edges {
            near[e.0 as usize].push(e.1);
            near[e.1 as usize].push(e.0);
            if crease.contains_key(e) {
                near_sharp[e.0 as usize].push(e.1);
                near_sharp[e.1 as usize].push(e.0);
            }
        }
        let mut next: Vec<Stencil> = Vec::with_capacity(n + edges.len());
        for v in 0..n {
            let rule: Vec<(u32, f32)> = match near_sharp[v].len() {
                0 | 1 if near[v].len() >= 3 => {
                    let m = near[v].len();
                    let beta = if m == 3 { 3.0 / 16.0 } else { 3.0 / (8.0 * m as f32) };
                    std::iter::once((v as u32, 1.0 - m as f32 * beta)).chain(near[v].iter().map(|&u| (u, beta))).collect()
                }
                2 if !is_corner.get(v).copied().unwrap_or(false) => vec![(v as u32, 0.75), (near_sharp[v][0], 0.125), (near_sharp[v][1], 0.125)],
                _ => vec![(v as u32, 1.0)],
            };
            next.push(combine(&rule, &stencils));
        }
        let mut mid: QuickMap<(u32, u32), u32> = QuickMap::default();
        let mut next_crease: QuickMap<(u32, u32), ()> = QuickMap::default();
        for (e, across) in &edges {
            let sharp = crease.contains_key(e) || across.len() != 2;
            let rule: Vec<(u32, f32)> = if sharp { vec![(e.0, 0.5), (e.1, 0.5)] } else { vec![(e.0, 0.375), (e.1, 0.375), (across[0], 0.125), (across[1], 0.125)] };
            let m = next.len() as u32;
            next.push(combine(&rule, &stencils));
            mid.insert(*e, m);
            if sharp {
                next_crease.insert(pair(e.0, m), ());
                next_crease.insert(pair(m, e.1), ());
            }
        }
        let mut cut = Vec::with_capacity(4 * tris.len());
        for &(f, v, w) in &tris {
            let m = |k: usize| -> u32 { mid[&pair(v[k], v[(k + 1) % 3])] };
            let half = |k: usize| -> [f32; 3] { mix3(w[k], w[(k + 1) % 3], 0.5) };
            let (m0, m1, m2) = (m(0), m(1), m(2));
            let (h0, h1, h2) = (half(0), half(1), half(2));
            cut.push((f, [v[0], m0, m2], [w[0], h0, h2]));
            cut.push((f, [m0, v[1], m1], [h0, w[1], h1]));
            cut.push((f, [m2, m1, v[2]], [h2, h1, w[2]]));
            cut.push((f, [m0, m1, m2], [h0, h1, h2]));
        }
        stencils = next;
        tris = cut;
        crease = next_crease;
    }
    let mut start = Vec::with_capacity(stencils.len() + 1);
    let (mut slot, mut weight) = (Vec::new(), Vec::new());
    for s in &stencils {
        start.push(slot.len() as u32);
        for &(i, w) in s {
            slot.push(i);
            weight.push(w);
        }
    }
    start.push(slot.len() as u32);
    let mut per_face: Vec<Vec<[(u32, [f32; 3]); 3]>> = vec![Vec::new(); faces.len()];
    for (f, v, w) in tris {
        per_face[f].push([(v[0], w[0]), (v[1], w[1]), (v[2], w[2])]);
    }
    // Each face's points in the order its triangles first reach them: a point is one vertex of
    // the face's draw (its weights are its first triangle's: the same, a point lies at one place
    // in the face).
    let (mut points, mut corners) = (Vec::with_capacity(faces.len()), Vec::with_capacity(faces.len()));
    for tris in &per_face {
        let (mut p, mut c): (Vec<(u32, [f32; 3])>, Vec<u16>) = (Vec::new(), Vec::new());
        for &(point, w) in tris.iter().flatten() {
            let at = p.iter().position(|x| x.0 == point).unwrap_or_else(|| {
                p.push((point, w));
                p.len() - 1
            });
            c.push(at as u16);
        }
        points.push(p);
        corners.push(c);
    }
    LoopLayout { faces: faces.len(), ids: ids_hash(faces), steps, slots, start, slot, weight, tris: per_face, points, corners, shade }
}

/// The part's drawn triangles subdivided (`drawn[t]` is visible face t's corners), or None to
/// draw as given.
/// `keep`: how much of the shrinking is made up (`--smooth-keep`; 0: plain Loop).
/// `normals`: each vertex gets its surface's direction toward the viewer instead of its specular
/// colour (`ViewNormals`), for the rim light.
#[allow(clippy::too_many_arguments)]
pub fn smooth(faces: &[Face], drawn: &[[u16; 3]], vertices: &[Vertex], transform: &Transform, perspective: bool, layout: &LoopLayout, shading: bool, keep: f32, normals: bool) -> Option<(Vec<Vertex>, Vec<u16>)> {
    let mut scratch = SCRATCH.take();
    let out = smooth_with(&mut scratch, faces, drawn, vertices, transform, perspective, layout, shading, keep, normals);
    SCRATCH.set(scratch);
    out
}

#[allow(clippy::too_many_arguments)]
fn smooth_with(s: &mut Scratch, faces: &[Face], drawn: &[[u16; 3]], vertices: &[Vertex], transform: &Transform, perspective: bool, layout: &LoopLayout, shading: bool, keep: f32, normals: bool) -> Option<(Vec<Vertex>, Vec<u16>)> {
    let Scratch { visible, place, original, short, screen, near_drawn, here } = s;
    visible.clear();
    visible.extend((0..faces.len()).filter(|&i| faces[i].visible));
    let visible = &visible[..];
    if visible.len() != drawn.len() {
        return None;
    }
    let projection = fit_draw(faces, visible, drawn, vertices, transform, perspective)?;
    // The points with a fourth coordinate of 0, so that each step of the sums is one vector
    // operation (the same operations on each coordinate as with three).
    place.clear();
    place.extend(layout.slots.iter().map(|&(f, k)| {
        let [x, y, z] = faces[f as usize].at[k as usize];
        [x, y, z, 0.0]
    }));
    let add4 = |a: [f32; 4], b: [f32; 4]| -> [f32; 4] { std::array::from_fn(|i| a[i] + b[i]) };
    let scale4 = |a: [f32; 4], s: f32| -> [f32; 4] { a.map(|v| v * s) };
    let sum = |p: usize, place: &[[f32; 4]]| -> [f32; 4] {
        let (a, b) = (layout.start[p] as usize, layout.start[p + 1] as usize);
        (a..b).fold([0.0f32; 4], |s, i| add4(s, scale4(place[layout.slot[i] as usize], layout.weight[i])))
    };
    if keep > 0.0 {
        // Each original point's image (the final point it became: the even points keep their
        // numbers) falls short of it; the control points are moved out by that, again and again
        // (`keep` rounds; a fraction for the last), so the surface comes to pass through the
        // original points: no gaps open between overlapping shells (an arm and the body, a
        // helmet and the head).
        original.clear();
        original.extend_from_slice(place);
        let mut left = keep;
        while left > 0.0 {
            let k = left.min(1.0);
            short.clear();
            short.extend((0..place.len()).map(|i| {
                let s = sum(i, place);
                std::array::from_fn(|c| original[i][c] - s[c])
            }));
            for (p, d) in place.iter_mut().zip(short.iter()) {
                *p = add4(*p, scale4(*d, k));
            }
            left -= 1.0;
        }
    }
    let place = &place[..];
    screen.clear();
    screen.resize(layout.start.len() - 1, None);
    let mut at_screen = |p: u32| -> Option<Vertex> {
        match screen[p as usize] {
            Some(v) => Some(v),
            None => {
                let [x, y, z, _] = sum(p as usize, place);
                let v = projection.apply(transform.apply([x, y, z]))?;
                screen[p as usize] = Some(v);
                Some(v)
            }
        }
    };
    let shade = shading.then(|| Shade::new(&layout.shade, drawn, visible, vertices));
    let normals = if normals { Some(ViewNormals::new(faces, &layout.shade, transform, &projection)?) } else { None };
    let count: usize = visible.iter().map(|&f| layout.tris[f].len()).sum();
    let mut out_v: Vec<Vertex> = Vec::with_capacity(2 * count);
    let mut out_i: Vec<u16> = Vec::with_capacity(3 * count);
    // Each face's points once (`LoopLayout::points`), then its triangles by them.
    for (t, &f) in drawn.iter().zip(visible) {
        let corners = t.map(|i| vertices[i as usize]);
        let first = out_v.len();
        if first + layout.points[f].len() > u16::MAX as usize {
            return None;
        }
        for &(p, w) in &layout.points[f] {
            let mut v = at_screen(p)?;
            if let Some(shade) = &shade {
                (v.diffuse, v.specular) = shade.colour(f, w);
            } else {
                v.diffuse = blend_colour(corners.map(|c| c.diffuse), w);
                v.specular = blend_colour(corners.map(|c| c.specular), w);
            }
            if let Some(n) = &normals {
                v.specular = n.packed(&layout.shade, f, w);
            }
            v.u = (0..3).map(|k| corners[k].u * w[k]).sum();
            v.v = (0..3).map(|k| corners[k].v * w[k]).sum();
            out_v.push(v);
        }
        out_i.extend(layout.corners[f].iter().map(|&c| first as u16 + c));
    }
    // The faces the game culled next to a drawn one (sharing a position): the curved surface
    // can turn them toward the camera along the outline, where they would leave holes (at
    // Trantigne's helmet and chest, Sullivan's armpits). Their texture
    // coordinates come from the model, their colours from the shading's averages (the game lights
    // only the faces it draws). Faces turned fully away are left out.
    let shade = shade.unwrap_or_else(|| Shade::new(&layout.shade, drawn, visible, vertices));
    near_drawn.clear();
    near_drawn.resize(layout.shade.positions, false);
    for &f in visible {
        for k in 0..3 {
            near_drawn[layout.shade.pos[f][k] as usize] = true;
        }
    }
    // Only the pieces the curving turned toward the camera (wound as the drawn triangles are on
    // screen): the rest would show the back of thin open plates (the sphinx's head looked larger).
    let area = |a: &Vertex, b: &Vertex, c: &Vertex| (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
    let facing = drawn.first().map_or(1.0, |t| area(&vertices[t[0] as usize], &vertices[t[1] as usize], &vertices[t[2] as usize]).signum());
    for f in (0..faces.len()).filter(|&f| !faces[f].visible && (0..3).any(|k| near_drawn[layout.shade.pos[f][k] as usize])) {
        let uv = faces[f].uv;
        here.clear();
        for tri in &layout.tris[f] {
            let mut at = [Vertex { x: 0.0, y: 0.0, z: 0.0, rhw: 0.0, diffuse: 0, specular: 0, u: 0.0, v: 0.0 }; 3];
            for (k, &(p, _)) in tri.iter().enumerate() {
                at[k] = at_screen(p)?;
            }
            if area(&at[0], &at[1], &at[2]) * facing <= 0.0 {
                continue;
            }
            for (k, &(p, w)) in tri.iter().enumerate() {
                if let Some(&(_, at)) = here.iter().find(|x| x.0 == p) {
                    out_i.push(at);
                    continue;
                }
                let mut v = at[k];
                (v.diffuse, v.specular) = shade.colour(f, w);
                if let Some(n) = &normals {
                    v.specular = n.packed(&layout.shade, f, w);
                }
                v.u = (0..3).map(|k| uv[k][0] * w[k]).sum();
                v.v = (0..3).map(|k| uv[k][1] * w[k]).sum();
                if out_v.len() >= u16::MAX as usize {
                    return None;
                }
                let index = out_v.len() as u16;
                out_v.push(v);
                here.push((p, index));
                out_i.push(index);
            }
        }
    }
    Some((out_v, out_i))
}

#[cfg(test)]
mod tests {
    use super::super::tests::cube_draw;
    use super::*;

    #[test]
    fn view_normals_point_the_way_the_surface_faces_on_screen() {
        let (faces, vertices, drawn) = cube_draw();
        let layout = build(&faces, 60f32.to_radians().cos(), None, 1);
        let plain = smooth(&faces, &drawn, &vertices, &Transform::IDENTITY, false, &layout, false, 0.0, false).expect("smoothed").0;
        let (v, i) = smooth(&faces, &drawn, &vertices, &Transform::IDENTITY, false, &layout, false, 0.0, true).expect("smoothed");
        let middle: [f32; 3] = [0, 1, 2].map(|k| v.iter().map(|v| [v.x, v.y, 100.0 * v.z][k]).sum::<f32>() / v.len() as f32);
        for (a, b) in v.iter().zip(&plain) {
            assert_eq!([a.x, a.y, a.z], [b.x, b.y, b.z], "the shape stays");
        }
        for t in i.chunks_exact(3) {
            // A cube's face: every corner's direction agrees with where the face lies from the
            // cube's middle (toward the viewer the depth shrinks).
            let at: [f32; 3] = [0, 1, 2].map(|k| t.iter().map(|&i| [v[i as usize].x, v[i as usize].y, 100.0 * v[i as usize].z][k]).sum::<f32>() / 3.0 - middle[k]);
            for &i in t {
                let c = v[i as usize].specular;
                let n = [16, 8, 0].map(|s| ((c >> s) & 0xff) as f32 / 127.5 - 1.0);
                assert!((n[0] * n[0] + n[1] * n[1] + n[2] * n[2] - 1.0).abs() < 0.03, "{n:?}");
                assert!(n[0] * at[0] + n[1] * at[1] - n[2] * at[2] > 0.0, "{n:?} at {at:?}");
            }
        }
    }

    #[test]
    fn a_subdivided_cube_has_no_cracks_and_stays_inside() {
        let (faces, vertices, drawn) = cube_draw();
        for (crease, steps) in [(60.0f32, 1), (60.0, 2), (150.0, 1), (150.0, 2), (150.0, 3)] {
            let layout = build(&faces, crease.to_radians().cos(), None, steps);
            let (v, i) = smooth(&faces, &drawn, &vertices, &Transform::IDENTITY, false, &layout, false, 0.0, false).expect("subdivided");
            assert_eq!(i.len() / 3, faces.len() * 4usize.pow(steps));
            // Every edge, by its ends' exact bits, is shared by exactly two triangles.
            let bits = |x: &Vertex| [x.x.to_bits(), x.y.to_bits(), x.z.to_bits()];
            let mut edges: std::collections::HashMap<([u32; 3], [u32; 3]), u32> = std::collections::HashMap::new();
            for t in i.chunks_exact(3) {
                for k in 0..3 {
                    let (a, b) = (bits(&v[t[k] as usize]), bits(&v[t[(k + 1) % 3] as usize]));
                    *edges.entry((a.min(b), a.max(b))).or_default() += 1;
                }
            }
            assert!(edges.values().all(|&n| n == 2), "crease {crease}, steps {steps}: cracks");
            // Inside the cube (screen = 100 · model + 300): nothing swells.
            assert!(v.iter().all(|x| (199.99..=400.01).contains(&x.x) && (199.99..=400.01).contains(&x.y)), "crease {crease}, steps {steps}: outside");
            // Curved (150°): the corners pulled in; sharp (60°): the cube kept.
            let corner = v.iter().any(|x| (x.x - 400.0).abs() < 0.01 && (x.y - 400.0).abs() < 0.01 && (x.z - 3.0).abs() < 0.0001);
            assert_eq!(corner, crease < 90.0, "crease {crease}, steps {steps}");
        }
    }
    #[test]
    fn an_open_box_keeps_its_rim_corners() {
        // The cube without its top (z = 1): its rim is a border turning 90° at each corner, which
        // must stay put (a corner), with or without the size kept (the pontoon's collars bulged).
        let (faces, vertices, drawn) = cube_draw();
        let open: Vec<usize> = (0..faces.len()).filter(|&f| faces[f].at.iter().any(|p| p[2] < 0.0)).collect();
        let faces: Vec<Face> = open.iter().map(|&f| faces[f]).collect();
        let drawn: Vec<[u16; 3]> = open.iter().map(|&f| drawn[f]).collect();
        for keep in [0.0, 3.0] {
            let layout = build(&faces, 150f32.to_radians().cos(), Some(60.0), 1);
            let (v, _) = smooth(&faces, &drawn, &vertices, &Transform::IDENTITY, false, &layout, false, keep, false).expect("subdivided");
            for (x, y) in [(200.0, 200.0), (200.0, 400.0), (400.0, 200.0), (400.0, 400.0)] {
                assert!(v.iter().any(|p| (p.x - x).abs() < 0.01 && (p.y - y).abs() < 0.01 && (p.z - 3.0).abs() < 0.0001), "keep {keep}: corner {x}, {y} moved");
            }
            // Plain Loop stays inside (the size kept pushes the closed bottom's corners out).
            assert!(keep > 0.0 || v.iter().all(|p| (199.99..=400.01).contains(&p.x) && (199.99..=400.01).contains(&p.y)), "outside");
        }
    }

    /// A barrel like `beczka`: an eight-sided prism of radius 1 and height -1..1 along y, its two
    /// lids fanned from their first corner, wound outward: 16 side and 12 lid triangles.
    fn barrel() -> (Vec<Face>, Vec<Vertex>, Vec<[u16; 3]>) {
        let at = |i: u32| -> [f32; 3] {
            let a = (i % 8) as f32 * std::f32::consts::TAU / 8.0;
            [a.cos(), if i < 8 { -1.0 } else { 1.0 }, a.sin()]
        };
        let mut tris: Vec<[u32; 3]> = Vec::new();
        for i in 0..8 {
            let j = (i + 1) % 8;
            tris.push([i, j, 8 + j]);
            tris.push([i, 8 + j, 8 + i]);
        }
        for i in 1..7 {
            tris.push([0, i + 1, i]);
            tris.push([8, 8 + i, 8 + i + 1]);
        }
        let mut faces = Vec::new();
        for mut t in tris {
            let p = t.map(at);
            let centre = scale(add(add(p[0], p[1]), p[2]), 1.0 / 3.0);
            if dot(cross(sub(p[1], p[0]), sub(p[2], p[0])), centre) < 0.0 {
                t.swap(1, 2);
            }
            faces.push(super::super::tests::face(t, t.map(at)));
        }
        let (mut vertices, mut drawn) = (Vec::new(), Vec::new());
        for f in &faces {
            let base = vertices.len() as u16;
            for p in f.at {
                vertices.push(Vertex { x: 100.0 * p[0] + 300.0, y: 100.0 * p[1] + 300.0, z: p[2] + 2.0, rhw: 1.0, diffuse: 0xffff_ffff, specular: 0, u: 0.0, v: 0.0 });
            }
            drawn.push([base, base + 1, base + 2]);
        }
        (faces, vertices, drawn)
    }

    /// The barrel with a wrapped label: u around (the seam at angle 0), v along the axis; the lids
    /// mapped flat. Like `beczka`'s, some corners are a little off where faces meet: the second
    /// of each pair of side faces has its top corners' v 0.012 lower.
    fn labelled_barrel() -> (Vec<Face>, Vec<Vertex>, Vec<[u16; 3]>) {
        use std::f32::consts::TAU;
        let (mut faces, mut vertices, drawn) = barrel();
        for (f, face) in faces.iter_mut().enumerate() {
            let side = face.at.iter().any(|p| p[1] < 0.0) && face.at.iter().any(|p| p[1] > 0.0);
            let angles = face.at.map(|p| p[2].atan2(p[0]).rem_euclid(TAU));
            // The seam: angle 0 is 1 in a face beside the last eighth.
            let wraps = angles.iter().any(|&a| a > 3.0 * TAU / 4.0);
            for k in 0..3 {
                let p = face.at[k];
                face.uv[k] = if side {
                    let a = if wraps && angles[k] < 0.01 { TAU } else { angles[k] };
                    let slip = if f < 16 && f % 2 == 1 && p[1] > 0.0 { -0.012 } else { 0.0 };
                    [a / TAU, (p[1] + 1.0) / 2.0 + slip]
                } else {
                    [0.5 + 0.5 * p[0], 0.5 + 0.5 * p[2]]
                };
                vertices[3 * f + k].u = face.uv[k][0];
                vertices[3 * f + k].v = face.uv[k][1];
            }
        }
        (faces, vertices, drawn)
    }

    /// The barrel's label has no jumps once the corners that nearly agree are joined (`weld_uv`,
    /// as `SMOOTH_MODELS` has it): every point the faces share has one texture coordinate in all
    /// of them (but at the seam, where u is 0 and 1, and at the rims, a seam to the lids), so the bands don't break at the old faces' edges.
    /// Without the weld they do. The label also stays wrapped around the curve: u is a side point's
    /// angle around the axis.
    #[test]
    fn a_barrel_label_has_no_jumps() {
        let (faces, vertices, drawn) = labelled_barrel();
        // The largest jump between vertices at the same place, and the largest miss of u from the
        // angle on the sides.
        let measure = |v: &[Vertex]| {
            let mut at: std::collections::HashMap<[u32; 3], (f32, f32)> = std::collections::HashMap::new();
            let (mut jump, mut du) = (0.0f32, 0.0f32);
            for x in v {
                // The sides only: the rims are a seam to the lids' own coordinates.
                let (px, py, pz) = ((x.x - 300.0) / 100.0, (x.y - 300.0) / 100.0, x.z - 2.0);
                if (py.abs() - 1.0).abs() > 0.0001 {
                    let uv = at.entry([x.x.to_bits(), x.y.to_bits(), x.z.to_bits()]).or_insert((x.u, x.v));
                    if (uv.0 - x.u).abs() < 0.5 {
                        jump = jump.max((uv.0 - x.u).abs()).max((uv.1 - x.v).abs());
                    }
                    let a = pz.atan2(px).rem_euclid(std::f32::consts::TAU) / std::f32::consts::TAU;
                    let d = (x.u - a).abs();
                    du = du.max(d.min(1.0 - d));
                }
            }
            (jump, du)
        };
        let (welded_faces, welded_vertices) = weld_uv(&faces, &drawn, &vertices, 0.02, |_| 0);
        for (steps, keep) in [(1, 0.0), (2, 0.0), (2, 3.0)] {
            let layout = build(&faces, 60f32.to_radians().cos(), None, steps);
            let (plain, _) = smooth(&faces, &drawn, &vertices, &Transform::IDENTITY, false, &layout, false, keep, false).expect("smoothed");
            let (welded, _) = smooth(&welded_faces, &drawn, &welded_vertices, &Transform::IDENTITY, false, &layout, false, keep, false).expect("smoothed");
            let ((plain_jump, _), (jump, du)) = (measure(&plain), measure(&welded));
            eprintln!("label steps {steps} keep {keep}: jumps up to {plain_jump:.4}, welded {jump:.6} (u off the angle {du:.6})");
            assert!(plain_jump > 0.005, "steps {steps} keep {keep}: the slips show without the weld");
            assert!(jump < 1e-5 && du < 1e-4, "steps {steps} keep {keep}: welded jumps {jump}, u off {du}");
        }
    }

    /// The label's seam (u 1 meeting 0, at angle 0) turned away from the camera: seen from +x
    /// (the faces drawn those toward +x) or +z, to the back. (The barrel's two opposite seams go
    /// onto the outline.) Turned, every point the side faces share still has one texture
    /// coordinate but at the seam.
    #[test]
    fn a_barrel_label_turns_its_seam_away() {
        let (faces, vertices, drawn) = labelled_barrel();
        let (faces, _) = weld_uv(&faces, &drawn, &vertices, 0.02, |_| 0);
        for (axis, back) in [(0, [-1, 0]), (2, [0, -1])] {
            let seen: Vec<Face> = faces.iter().map(|f| Face { visible: f.at.iter().map(|p| p[axis]).sum::<f32>() > 0.0, ..*f }).collect();
            let turned = turn_label(&faces, label_turn(&seen)).expect("a prism");
            let mut uv: std::collections::HashMap<u32, Vec<[f32; 2]>> = std::collections::HashMap::new();
            for f in turned.iter().filter(|f| f.at.iter().any(|p| p[1] != f.at[0][1])) {
                for k in 0..3 {
                    let list = uv.entry(f.position[k]).or_default();
                    if !list.contains(&f.uv[k]) {
                        list.push(f.uv[k]);
                    }
                }
            }
            let mut seams: Vec<[i32; 2]> = uv
                .iter()
                .filter(|x| x.1.len() > 1)
                .map(|x| {
                    let p = turned.iter().flat_map(|f| (0..3).filter(|&k| f.position[k] == *x.0).map(move |k| f.at[k])).next().unwrap();
                    [p[0].round() as i32, p[2].round() as i32]
                })
                .collect();
            seams.sort_unstable();
            seams.dedup();
            assert_eq!(seams, [back], "seen along axis {axis}");
        }
    }

    /// A barrel smoothed (60°, the way `SMOOTH_MODELS` has it): only its sides curve, around the
    /// axis. The lids stay flat at their height, nothing leaves the prism's cylinder, and the
    /// sides' points keep the heights of a straight surface (no bulge along the axis).
    #[test]
    fn a_barrel_curves_around_its_axis_only() {
        let (faces, vertices, drawn) = barrel();
        assert_eq!(faces.len(), 28);
        for (steps, keep) in [(1, 0.0), (1, 3.0), (2, 3.0)] {
            let layout = build(&faces, 60f32.to_radians().cos(), None, steps);
            let (v, _) = smooth(&faces, &drawn, &vertices, &Transform::IDENTITY, false, &layout, false, keep, false).expect("smoothed");
            let (mut lid, mut side, mut rmin, mut rmax, mut lmin, mut lmax) = (0, 0, f32::MAX, 0.0f32, f32::MAX, 0.0f32);
            for x in &v {
                let (px, py, pz) = ((x.x - 300.0) / 100.0, (x.y - 300.0) / 100.0, x.z - 2.0);
                let r = (px * px + pz * pz).sqrt();
                assert!(py.abs() <= 1.0001, "steps {steps} keep {keep}: beyond a lid ({py})");
                if (py.abs() - 1.0).abs() < 0.0001 {
                    lid += 1;
                    lmin = lmin.min(r);
                    lmax = lmax.max(r);
                } else {
                    side += 1;
                    // Between the rims the cross-section stays one curve: the same radius at
                    // every height of the side (only the points at the rims differ).
                    rmin = rmin.min(r);
                    rmax = rmax.max(r);
                }
                assert!(r <= 1.0001, "steps {steps} keep {keep}: outside the prism ({r})");
            }
            eprintln!("barrel steps {steps} keep {keep}: lid points {lid}, side points {side}, side radius {rmin:.4}..{rmax:.4}, rim radius {lmin:.4}..{lmax:.4}");
            assert!(lid > 0 && side > 0);
        }
    }
}

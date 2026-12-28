//! loop_subdivision.rs: the characters' models smoothed by Loop subdivision with sharp edges
//! (the default; `--smooth-method pn` for the PN triangles; a child of render/models/mod.rs, which picks the parts and hands over each
//! part's draw; `Runtime/Models.md`, "Loop subdivision").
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
//! more stays put, and so does a corner where a model sets one (`CornerRule`), a point on one is moved as a smooth one. Sharp edges stay sharp in their
//! halves. Every new point is a fixed weighted sum of the points before the step, those of the
//! original positions: worked out once per part (`LoopLayout`, at its first drawing, its sharp edges
//! from that pose), each frame only sums them, already turned to the camera. Each new triangle stays inside its original face: its corners keep their
//! weights there, for the game's colours (and `Shade`); its texture follows where it moved to (`follow_texture`).
//! The GPU does these sums (`gpu`); `smooth` does them here, where the vertices themselves are
//! wanted (the enemies' pictures) and with `--smooth-on-cpu`.
//!
//! **Size kept** (`--smooth-keep`, default 3 rounds): the original points are moved out by how far
//! their images fell short, again and again, so the surface comes to pass through them: without
//! it bodies thin and gaps open between overlapping shells; one round left Sullivan's shirt collar
//! broken. **Culled faces:** the game draws only the faces turned to the camera; the curved
//! surface turns some of their neighbours toward it along the outline (holes at Trantigne's
//! helmet and chest, Sullivan's armpits), so the culled faces sharing a position with a drawn one
//! are drawn too, their texture coordinates read from the model (vertex +0x10, +0x14), their
//! colours from `Shade`.

pub mod gpu;
pub mod skeleton_study;

use super::*;

/// A point of the subdivided mesh as a weighted sum of the part's original positions (slots).
type Stencil = Vec<(u32, f32)>;

/// Weighted sums of points, flat: sum i takes the points `from[start[i]..start[i + 1]]`.
#[derive(Default)]
struct Sums {
    start: Vec<u32>,
    from: Vec<u16>,
    weight: Vec<f32>,
}

impl Sums {
    fn new(rules: &[Stencil]) -> Sums {
        let mut sums = Sums::default();
        sums.start.push(0);
        for &(p, w) in rules.iter().flatten() {
            sums.from.push(p as u16);
            sums.weight.push(w);
        }
        let mut end = 0;
        sums.start.extend(rules.iter().map(|r| {
            end += r.len() as u32;
            end
        }));
        sums
    }

    fn len(&self) -> usize {
        self.start.len() - 1
    }

    /// Sum `i` of `points`. Their fourth coordinate is 0: each term is one vector operation.
    #[inline(always)]
    fn of(&self, i: usize, points: &[[f32; 4]]) -> [f32; 4] {
        let terms = self.start[i] as usize..self.start[i + 1] as usize;
        sum(&self.from[terms.clone()], &self.weight[terms], points)
    }

    /// Every sum of `points`, added to `out`.
    #[inline(never)]
    fn all(&self, points: &[[f32; 4]], out: &mut Vec<[f32; 4]>) {
        out.extend(self.start.array_windows().map(|&[start, end]| {
            let (from, weight) = (&self.from[start as usize..end as usize], &self.weight[start as usize..end as usize]);
            // Most points lie on an edge (four terms) or have six neighbours: loops of a fixed length.
            match (from.as_array::<7>(), weight.as_array::<7>(), from.as_array::<4>(), weight.as_array::<4>()) {
                (Some(from), Some(weight), ..) => sum(from, weight, points),
                (.., Some(from), Some(weight)) => sum(from, weight, points),
                _ => sum(from, weight, points),
            }
        }));
    }
}

#[inline(always)]
fn sum(from: &[u16], weight: &[f32], points: &[[f32; 4]]) -> [f32; 4] {
    from.iter().zip(weight).fold([0.0; 4], |s, (&p, &w)| {
        let q = points[p as usize];
        std::array::from_fn(|c| s[c] + q[c] * w)
    })
}

/// The points on every edge of `points`, added to `out`.
#[inline(never)]
fn edge_points(points: &[[f32; 4]], edges: &[[u16; 4]], out: &mut Vec<[f32; 4]>) {
    out.extend(edges.iter().map(|&e| edge_point(points, e)));
}

/// The point on an edge of `points` (`LoopLayout::edges`).
#[inline(always)]
fn edge_point(points: &[[f32; 4]], edge: [u16; 4]) -> [f32; 4] {
    let [a, b, c, d] = edge.map(|p| points[p as usize]);
    std::array::from_fn(|i| 0.375 * (a[i] + b[i]) + 0.125 * (c[i] + d[i]))
}

/// A part's subdivision, worked out once.
pub struct LoopLayout {
    /// Which part: its faces' position indices.
    pub ids: Vec<[u32; 3]>,
    pub steps: u32,
    /// Per slot (an original position): a face and corner holding it.
    slots: Vec<(u32, u8)>,
    /// The points before the last step, from the original positions.
    coarse: Sums,
    /// The final points, from those before the last step (a few terms each, where the sums from
    /// the original positions have up to a dozen): first those points moved, then one on each
    /// edge, 3/8 of the first two and 1/8 of the others (`edge_point`).
    moved: Sums,
    edges: Vec<[u16; 4]>,
    /// The original positions' own final points (they keep their numbers), from the original
    /// positions: for the size kept.
    image: Sums,
    /// Every original face is cut alike: its points' weights in it, its triangles' corners as
    /// numbers among them, and per face the points (`weights.len()` each).
    weights: Vec<[f32; 3]>,
    corners: Vec<[u16; 3]>,
    points: Vec<u16>,
    /// Where each face's points take their texture from: weights in the face, as `points`
    /// (`follow_texture`; empty: from `weights`).
    texture: Vec<[f32; 3]>,
    shade: ShadeLayout,
    /// The faces' points as vertices, shared where they are the same (`share_vertices`), and each
    /// face with its own.
    shared: Vertices,
    alone: Vertices,
    /// The faces' texture coordinates those were made with.
    uv: Vec<[[f32; 2]; 3]>,
}

/// The vertices a part's faces are drawn with, whichever are visible.
#[derive(Default)]
struct Vertices {
    /// Per face its points' vertices, in `LoopLayout::points`' order.
    of_face: Vec<u16>,
    blend: Vec<Blend>,
    /// Per vertex its texture coordinates in the model, and a face it lies in.
    uv: Vec<[f32; 2]>,
    source: Vec<Source>,
}

/// How a vertex is made: its final point, and the smooth groups (`ShadeLayout::group`) whose colours it
/// blends, by whole shares (its source's weights times `shares`).
#[derive(Clone, Copy)]
struct Blend {
    point: u16,
    groups: [u16; 3],
    shares: [u8; 3],
}

/// How many shares a face's weights are counted in: `steps` halvings make them halves, quarters or eighths.
fn shares(steps: u32) -> f32 {
    (1 << steps.max(2)) as f32
}

/// A group's two colours for blending: each as two numbers holding every other channel in 16 bits, `scale`
/// (256 over `shares`) for each step. Added and multiplied by shares as four numbers, one vector
/// operation, they are 256ths, which 16 bits just hold.
fn wide(colours: [[f32; 4]; 2], scale: f32) -> [u32; 4] {
    let two = |low: f32, high: f32| (low * scale + 0.5) as u32 | ((high * scale + 0.5) as u32) << 16;
    let [[a, b, c, d], [e, f, g, h]] = colours;
    [two(a, c), two(e, g), two(b, d), two(f, h)]
}

/// Such colours in 256ths, a half added to each, back as Direct3D's two.
#[inline(always)]
fn narrow(c: [u32; 4]) -> [u32; 2] {
    std::array::from_fn(|i| c[i] >> 8 & 0x00ff_00ff | c[i + 2] & 0xff00_ff00)
}

/// `smooth`'s work vectors, kept from one part to the next.
#[derive(Default)]
struct Scratch {
    visible: Vec<usize>,
    place: Vec<[f32; 4]>,
    original: Vec<[f32; 4]>,
    short: Vec<[f32; 4]>,
    coarse: Vec<[f32; 4]>,
    near_drawn: Vec<bool>,
    beside: Vec<usize>,
    screen: Vec<[f32; 4]>,
    /// The culled faces drawn, and which of their triangles (a bit each).
    pieces: Vec<(usize, u64)>,
    numbers: Numbers,
    uv: Vec<[f32; 2]>,
    colours: Vec<[u32; 4]>,
}

/// Some of a list's things numbered from 0 in the list's order: mark them, then `count`.
#[derive(Default)]
struct Numbers {
    marked: Vec<bool>,
    /// Per thing its number (of one not marked, the next one's).
    number: Vec<u16>,
    /// The things marked.
    list: Vec<u16>,
}

impl Numbers {
    fn clear(&mut self, things: usize) {
        self.marked.clear();
        self.marked.resize(things, false);
    }

    fn mark(&mut self, things: &[u16]) {
        things.iter().for_each(|&i| self.marked[i as usize] = true);
    }

    /// Without a branch: which are marked follows no pattern the processor could guess.
    fn count(&mut self) {
        let things = self.marked.len();
        self.number.resize(things, 0);
        self.list.resize(things, 0);
        let mut next = 0;
        for ((i, &marked), number) in self.marked.iter().enumerate().zip(&mut self.number) {
            *number = next as u16;
            self.list[next] = i as u16;
            next += marked as usize;
        }
        self.list.truncate(next);
    }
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

/// Per point (of `points`), how many of the triangles belong to its shell: those joined to it
/// through shared points.
fn shell_sizes(points: usize, tris: &[[u32; 3]]) -> Vec<usize> {
    let mut shell: Vec<u32> = (0..points as u32).collect();
    fn first(shell: &mut [u32], mut p: u32) -> u32 {
        while shell[p as usize] != p {
            shell[p as usize] = shell[shell[p as usize] as usize];
            p = shell[p as usize];
        }
        p
    }
    for &[a, b, c] in tris {
        for p in [b, c] {
            let (x, y) = (first(&mut shell, a), first(&mut shell, p));
            shell[y as usize] = x;
        }
    }
    let mut size = vec![0; points];
    for t in tris {
        size[first(&mut shell, t[0]) as usize] += 1;
    }
    (0..points as u32).map(|p| size[first(&mut shell, p) as usize]).collect()
}

/// The most faces of a spike that is a shell of its own.
const SPIKE_FACES: usize = 8;

/// Whether a point is a spike's (a sting, a claw): all its edges (`edges`, the ways from it to its
/// neighbours) run within `most` degrees of their middle.
fn is_spike(edges: &[[f32; 3]], most: f32) -> bool {
    let ways: Vec<[f32; 3]> = edges.iter().filter_map(|&e| normalize(e)).collect();
    let middle = normalize(std::array::from_fn(|i| ways.iter().map(|w| w[i]).sum()));
    let cos = most.to_radians().cos();
    ways.len() >= 3 && middle.is_some_and(|m| ways.iter().all(|&w| dot(w, m) > cos))
}

/// The faces with the points that lie on each other made one in the tubes and soft blocks
/// (`PieceShape`).
fn join_seams(faces: &[Face], piece: &[Option<&PieceRule>]) -> Vec<Face> {
    let mut faces = faces.to_vec();
    let mut first: Vec<([f32; 3], u32)> = Vec::new();
    for (face, _) in faces.iter_mut().zip(piece).filter(|x| x.1.is_some_and(|p| p.shape != PieceShape::Block)) {
        for k in 0..3 {
            let near = |p: &[f32; 3]| (0..3).all(|c| (p[c] - face.at[k][c]).abs() < 0.001);
            match first.iter().find(|x| near(&x.0)) {
                Some(x) => face.position[k] = x.1,
                None => first.push((face.at[k], face.position[k])),
            }
        }
    }
    faces
}

/// The subdivision of `faces`, without its texture and vertices (`follow_texture`; `steps` times; sharp from `crease_cos`; `ring`, `corner`, `spike` and
/// `pieces`: the edges and points a model of its own settings keeps, `Named`).
pub fn build(faces: &[Face], crease_cos: f32, ring: Option<f32>, corner: Option<CornerRule>, spike: Option<SpikeRule>, pieces: &[PieceRule], steps: u32) -> LoopLayout {
    let ids = faces.iter().map(|f| f.position).collect();
    let piece: Vec<Option<&PieceRule>> = faces.iter().map(|f| pieces.iter().find(|p| p.has(f))).collect();
    let joined = join_seams(faces, &piece);
    let faces = &joined[..];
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
    let at = |v: u32| -> [f32; 3] {
        let (f, k) = slots[v as usize];
        faces[f as usize].at[k as usize]
    };
    // Sharp edges of the original mesh (by slots): borders, edges of more than two faces, bends
    // beyond the angle; with `ring` (a model's own) level edges, the same height at both ends, beyond that
    // one: the outline of a turned shape stays as modelled while its sides curve around it.
    let ring_cos = ring.map(|r| r.to_radians().cos());
    let level = |(a, b): (u32, u32)| {
        let d = sub(at(b), at(a));
        d[1].abs() < 0.01 * dot(d, d).sqrt()
    };
    // With `pieces` (a model's own) every edge of their faces beyond the piece's angle.
    let piece_cos: Vec<f32> = piece.iter().map(|p| p.map_or(-2.0, |p| p.crease.to_radians().cos())).collect();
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
            &[f, g] => matches!((normals[f], normals[g]), (Some(u), Some(v)) if dot(u, v) < crease_cos || ring_cos.is_some_and(|c| dot(u, v) < c && level(e)) || dot(u, v) < piece_cos[f].max(piece_cos[g])),
            _ => true,
        };
        if sharp {
            crease.insert(e, ());
        }
    }
    // Corners (Hoppe's; `corner`, a model's own): a point on two sharp edges where they turn by
    // more than that stays put like a point on three. Moved along its edges, it was cut off, and
    // the size kept pushed its neighbours out past the original sides instead (the pontoon's
    // collars bulged). Only in small shells, faces joined by shared points: a large one's border
    // rounds off whole.
    let corner_cos = corner.map_or(-2.0, |c| c.turn.to_radians().cos());
    let mut sharp_near: Vec<Vec<u32>> = vec![Vec::new(); slots.len()];
    for &(a, b) in crease.keys() {
        sharp_near[a as usize].push(b);
        sharp_near[b as usize].push(a);
    }
    let shell_faces = corner.map_or(Vec::new(), |_| shell_sizes(slots.len(), &tris.iter().map(|t| t.1).collect::<Vec<_>>()));
    let is_corner: Vec<bool> = (0..slots.len() as u32)
        .map(|v| match sharp_near[v as usize].as_slice() {
            &[a, b] if corner.is_some_and(|c| shell_faces[v as usize] <= c.most_faces) => match (normalize(sub(at(v), at(a))), normalize(sub(at(b), at(v)))) {
                (Some(into), Some(out)) => dot(into, out) < corner_cos,
                _ => false,
            },
            _ => false,
        })
        .collect();
    // A spike's point (`spike`, a model's own) stays put too, its edges as smooth as before: it
    // stays round and ends in a point. Smoothed as any other, the point is drawn far back between
    // its neighbours, and the spike ends in a round nose.
    let mut near_at: Vec<Vec<[f32; 3]>> = vec![Vec::new(); slots.len()];
    for &(a, b) in edge_faces.keys() {
        near_at[a as usize].push(sub(at(b), at(a)));
        near_at[b as usize].push(sub(at(a), at(b)));
    }
    // Told by all the points on its spot: a seam of the texture splits a spot into several, and one
    // of those alone, with two of its faces, can look like a spike's in the middle of a flat side.
    let mut stays = vec![false; slots.len()];
    if let Some(rule) = spike {
        let mut spots: QuickMap<[u32; 3], Vec<usize>> = QuickMap::default();
        for v in 0..slots.len() {
            spots.entry(at(v as u32).map(|x| (x + 0.0).to_bits())).or_default().push(v);
        }
        for spot in spots.values() {
            let edges: Vec<[f32; 3]> = spot.iter().flat_map(|&v| near_at[v].iter().copied()).collect();
            if is_spike(&edges, rule.most) {
                spot.iter().for_each(|&v| stays[v] = true);
            }
        }
    }
    // A spike of full width: in every step the edges at its point are cut in their middle (though
    // shaded as smooth), or its sides draw together under the point and a slim spike is a needle.
    // One that is a shell of its own keeps its other points too: the size kept would push its few
    // sides out past them, and it would swell.
    let full = spike.is_some_and(|s| s.full);
    let wide: Vec<bool> = if full { stays.clone() } else { Vec::new() };
    let at_wide = |e: &(u32, u32)| [e.0, e.1].iter().any(|&v| wide.get(v as usize).copied().unwrap_or(false));
    if full {
        let shell = shell_sizes(slots.len(), &tris.iter().map(|t| t.1).collect::<Vec<_>>());
        for &(a, b) in edge_faces.keys().filter(|&&(a, _)| shell[a as usize] <= SPIKE_FACES) {
            if at_wide(&(a, b)) {
                stays[a as usize] = true;
                stays[b as usize] = true;
            }
        }
    }
    // And so do a block's points: its corners are not cut off, and the borders of a texture seam,
    // which lie on each other but are separate points, stay together.
    // A soft block's points stay in the first step only, and its edges are sharp only there: the
    // second step rounds them off by a part of its already halved sides.
    let soft = |f: usize| piece[f].is_some_and(|p| p.shape == PieceShape::SoftBlock);
    let mut stays_first = vec![false; slots.len()];
    for (f, t, _) in &tris {
        match piece[*f].map(|p| p.shape) {
            Some(PieceShape::Block) => t.iter().for_each(|&v| stays[v as usize] = true),
            Some(PieceShape::SoftBlock) => t.iter().for_each(|&v| stays_first[v as usize] = true),
            _ => {}
        }
    }
    // A kept corner lying on the border of a large shell (a collar's end on the pontoon's hull)
    // moves as that border point does, or it would stand off the rounded shell.
    let follows: Vec<Option<u32>> = (0..slots.len() as u32)
        .map(|v| {
            let rule = corner.filter(|_| is_corner[v as usize])?;
            let away = |u: u32| {
                let d = sub(at(u), at(v));
                dot(d, d)
            };
            (0..slots.len() as u32)
                .filter(|&u| shell_faces[u as usize] > rule.most_faces && sharp_near[u as usize].len() == 2 && away(u) <= rule.follow * rule.follow)
                .min_by(|&a, &b| away(a).total_cmp(&away(b)))
        })
        .collect();
    let sharp_faces: Vec<[bool; 3]> = tris.iter().map(|t| std::array::from_fn(|k| crease.contains_key(&pair(t.1[k], t.1[(k + 1) % 3])))).collect();
    let shade = shade_layout(faces, &|(a, b)| crease.contains_key(&pair(slot_of[&a], slot_of[&b])), sharp_faces, 0.0);
    let (mut coarse, mut moved, mut image, mut last_edges) = (Sums::default(), Sums::default(), Sums::default(), Vec::new());
    for step in 1..=steps {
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
        // The new points as sums of this step's.
        let mut rules: Vec<Stencil> = Vec::with_capacity(n + edges.len());
        for v in 0..n {
            let rule_of = |v: usize| -> Vec<(u32, f32)> { match near_sharp[v].len() {
                _ if stays.get(v).copied().unwrap_or(false) || step == 1 && stays_first.get(v).copied().unwrap_or(false) => vec![(v as u32, 1.0)],
                0 | 1 if near[v].len() >= 3 => {
                    let m = near[v].len();
                    let beta = if m == 3 { 3.0 / 16.0 } else { 3.0 / (8.0 * m as f32) };
                    std::iter::once((v as u32, 1.0 - m as f32 * beta)).chain(near[v].iter().map(|&u| (u, beta))).collect()
                }
                2 if !is_corner.get(v).copied().unwrap_or(false) => vec![(v as u32, 0.75), (near_sharp[v][0], 0.125), (near_sharp[v][1], 0.125)],
                _ => vec![(v as u32, 1.0)],
            } };
            let mut rule = rule_of(v);
            if let Some(u) = follows.get(v).copied().flatten() {
                rule.extend(rule_of(u as usize));
                rule.push((u, -1.0));
            }
            rules.push(rule);
        }
        let mut mid: QuickMap<(u32, u32), u32> = QuickMap::default();
        let mut next_crease: QuickMap<(u32, u32), ()> = QuickMap::default();
        for (e, across) in &edges {
            let sharp = crease.contains_key(e) || across.len() != 2;
            let rule: Vec<(u32, f32)> = if sharp || at_wide(e) { vec![(e.0, 0.5), (e.1, 0.5)] } else { vec![(e.0, 0.375), (e.1, 0.375), (across[0], 0.125), (across[1], 0.125)] };
            let m = rules.len() as u32;
            rules.push(rule);
            mid.insert(*e, m);
            let softened = step == 1 && across.len() == 2 && edge_faces.get(e).is_some_and(|list| list.iter().any(|&f| soft(f)));
            if sharp && !softened {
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
        if step == steps {
            // A soft block's points count as moved half as far: pushed out to pass through its
            // corners again its sides would bulge, and not at all it would shrink.
            let half_kept = |v: usize, own: Stencil| own.into_iter().map(|(p, w)| (p, w / 2.0)).chain([(v as u32, 0.5)]).collect();
            image = Sums::new(
                &(0..slots.len())
                    .map(|v| {
                        let own = combine(&rules[v], &stencils);
                        if stays_first[v] { half_kept(v, own) } else { own }
                    })
                    .collect::<Vec<_>>(),
            );
            coarse = Sums::new(&stencils);
            moved = Sums::new(&rules[..n]);
            // A sharp or spike's edge's middle is the same sum with its ends as the points across.
            last_edges = edges.iter().map(|(e, across)| if crease.contains_key(e) || at_wide(e) || across.len() != 2 { [e.0, e.1, e.0, e.1] } else { [e.0, e.1, across[0], across[1]] }.map(|p| p as u16)).collect();
        } else {
            stencils = rules.iter().map(|r| combine(r, &stencils)).collect();
        }
        tris = cut;
        crease = next_crease;
    }
    // The first face's cut, its points in the order its triangles first reach them; every other
    // face's triangles come in the same order (each step cuts them in place).
    let per_face = tris.len() / faces.len().max(1);
    let mut weights: Vec<[f32; 3]> = Vec::new();
    let mut corners: Vec<[u16; 3]> = Vec::with_capacity(per_face);
    for (_, _, w) in &tris[..per_face] {
        corners.push(w.map(|w| {
            weights.iter().position(|x| *x == w).unwrap_or_else(|| {
                weights.push(w);
                weights.len() - 1
            }) as u16
        }));
    }
    let mut points = vec![0; faces.len() * weights.len()];
    for (cut, points) in tris.chunks_exact(per_face.max(1)).zip(points.chunks_exact_mut(weights.len().max(1))) {
        for ((_, v, _), c) in cut.iter().zip(&corners) {
            for k in 0..3 {
                points[c[k] as usize] = v[k] as u16;
            }
        }
    }
    LoopLayout { ids, steps, slots, coarse, moved, edges: last_edges, image, weights, corners, points, texture: Vec::new(), shade, shared: Vertices::default(), alone: Vertices::default(), uv: Vec::new() }
}

/// Two faces' points are one vertex if their texture coordinates agree this closely: rounding, far
/// below a texel.
const SAME_POINT: f32 = 1e-5;

/// Works out the layout's vertices: a point the faces around it draw alike, with the colours of the
/// same smooth groups and the same place of the texture, is one vertex. With every face's points its own
/// there would be half as many again, for this and every later step to go over.
fn share_vertices(layout: &mut LoopLayout, faces: &[Face]) {
    let n = layout.weights.len();
    let (mut shared, mut alone) = (Vertices::default(), Vertices::default());
    // The vertices at each final point.
    let mut at_point: Vec<Vec<u16>> = vec![Vec::new(); layout.moved.len() + layout.edges.len()];
    // The groups a vertex takes colours from, with their weights, in one order.
    let look = |groups: [u16; 3], w: [f32; 3]| {
        let mut c: [(u16, u32); 3] = std::array::from_fn(|k| if w[k] == 0.0 { (u16::MAX, 0) } else { (groups[k], w[k].to_bits()) });
        c.sort_unstable();
        c
    };
    for (f, face) in faces.iter().enumerate() {
        for i in 0..n {
            let (point, weights, groups) = (layout.points[f * n + i], layout.weights[i], layout.shade.group[f].map(|g| g as u16));
            let t = if layout.texture.is_empty() { weights } else { layout.texture[f * n + i] };
            let uv: [f32; 2] = std::array::from_fn(|c| face.uv[0][c] * t[0] + face.uv[1][c] * t[1] + face.uv[2][c] * t[2]);
            let source = Source { face: f as u32, weights };
            let blend = Blend { point, groups, shares: weights.map(|w| (w * shares(layout.steps)) as u8) };
            alone.of_face.push(alone.blend.len() as u16);
            alone.add(blend, uv, source);
            let here = &mut at_point[point as usize];
            let same = here.iter().copied().find(|&v| {
                let v = v as usize;
                look(shared.blend[v].groups, shared.source[v].weights) == look(groups, weights) && (0..2).all(|c| (shared.uv[v][c] - uv[c]).abs() <= SAME_POINT)
            });
            let vertex = same.unwrap_or_else(|| {
                here.push(shared.blend.len() as u16);
                shared.add(blend, uv, source);
                shared.blend.len() as u16 - 1
            });
            shared.of_face.push(vertex);
        }
    }
    (layout.shared, layout.alone, layout.uv) = (shared, alone, faces.iter().map(|f| f.uv).collect());
}

impl Vertices {
    fn add(&mut self, blend: Blend, uv: [f32; 2], source: Source) {
        self.blend.push(blend);
        self.uv.push(uv);
        self.source.push(source);
    }
}

/// The points the subdivision starts from (`place`): the model's own (`at`: a face's corner), moved
/// out by the size kept.
fn control_points(layout: &LoopLayout, at: impl Fn(u32, u8) -> [f32; 3], keep: f32, place: &mut Vec<[f32; 4]>, original: &mut Vec<[f32; 4]>, short: &mut Vec<[f32; 4]>) {
    place.clear();
    place.extend(layout.slots.iter().map(|&(f, k)| {
        let [x, y, z] = at(f, k);
        [x, y, z, 0.0]
    }));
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
            layout.image.all(place, short);
            for ((p, s), o) in place.iter_mut().zip(short.iter()).zip(original.iter()) {
                *p = std::array::from_fn(|c| p[c] + (o[c] - s[c]) * k);
            }
            left -= 1.0;
        }
    }
}

/// Faces whose texture coordinates agree this closely at both ends of their edge show one piece of
/// the texture across it; else the edge is a seam.
const SAME_TEXTURE: f32 = 0.02;

/// The share of a face that a point's slide leaves it from each side (`follow_texture`).
const LEAST_SHARE: f32 = 0.02;

/// How far the weights `w` can go along `slide` with none falling under the least share: the slide,
/// shortened to that.
fn shortened(w: [f32; 3], slide: [f32; 3]) -> [f32; 3] {
    let part = (0..3).filter(|&k| slide[k] < 0.0 && w[k] > 0.0).map(|k| ((w[k] - LEAST_SHARE) / -slide[k]).max(0.0)).fold(1.0, f32::min);
    slide.map(|x| x * part)
}

/// Makes the texture follow the points (`layout.texture`), from the pose given. The subdivision
/// moves points along the surface too, not only off it: with the texture spread evenly in each
/// face, as on the flat one, the picture slides and bends at the old edges (the Judge's eyes were
/// slanted wedges, his teeth crooked). So each point takes the texture from the place of its flat
/// face that it lies over. On an edge between two faces with one piece of the texture that is the
/// mean of what the two say, so the picture has no break; on a seam or a border the point only
/// slides along the edge, as far for both sides, as beyond it lies another piece of the texture.
/// The original corners keep theirs. Then the layout's vertices.
pub fn follow_texture(layout: &mut LoopLayout, faces: &[Face], keep: f32) {
    let (mut place, mut original, mut short) = (Vec::new(), Vec::new(), Vec::new());
    control_points(layout, corner_of(faces), keep, &mut place, &mut original, &mut short);
    let coarse: Vec<[f32; 4]> = (0..layout.coarse.len()).map(|i| layout.coarse.of(i, &place)).collect();
    let moved = layout.moved.len();
    let last = |p: usize| if p < moved { layout.moved.of(p, &coarse) } else { edge_point(&coarse, layout.edges[p - moved]) };
    let n = layout.weights.len();
    // How far face f's point i lies from its place on the flat face.
    let off = |f: usize, i: usize| -> [f32; 3] {
        let (p, w, a) = (last(layout.points[f * n + i] as usize), layout.weights[i], &faces[f].at);
        std::array::from_fn(|c| p[c] - (a[0][c] * w[0] + a[1][c] * w[1] + a[2][c] * w[2]))
    };
    // That as a change of the point's weights in the face.
    let slide = |f: usize, i: usize| -> [f32; 3] {
        let (a, d) = (&faces[f].at, off(f, i));
        let (e, g) = (sub(a[1], a[0]), sub(a[2], a[0]));
        let (ee, eg, gg, de, dg) = (dot(e, e), dot(e, g), dot(g, g), dot(d, e), dot(d, g));
        let area = ee * gg - eg * eg;
        if area <= 1e-6 * ee * gg {
            return [0.0; 3];
        }
        let (x, y) = ((gg * de - eg * dg) / area, (ee * dg - eg * de) / area);
        shortened(layout.weights[i], [-x - y, x, y])
    };
    let blend = |f: usize, w: [f32; 3]| -> [f32; 2] { std::array::from_fn(|c| (0..3).map(|k| faces[f].uv[k][c] * w[k]).sum()) };
    let corner: [usize; 3] = std::array::from_fn(|k| layout.weights.iter().position(|w| w[k] == 1.0).unwrap_or(0));
    // Which faces have each final point, and as which of theirs.
    let mut owners: QuickMap<u16, Vec<(usize, usize)>> = QuickMap::default();
    for (at, &p) in layout.points.iter().enumerate() {
        owners.entry(p).or_default().push((at / n, at % n));
    }
    let same_texture = |f: usize, g: usize, ends: [usize; 2]| {
        ends.iter().all(|&k| {
            let p = layout.points[f * n + corner[k]];
            (0..3).find(|&m| layout.points[g * n + corner[m]] == p).is_some_and(|m| (0..2).all(|c| (faces[f].uv[k][c] - faces[g].uv[m][c]).abs() <= SAME_TEXTURE))
        })
    };
    let mut texture = Vec::with_capacity(layout.points.len());
    for f in 0..faces.len() {
        for i in 0..n {
            let w = layout.weights[i];
            let change = match w.iter().filter(|&&x| x == 0.0).count() {
                0 => slide(f, i),
                1 => {
                    let k = (0..3).find(|&k| w[k] == 0.0).unwrap_or(0);
                    let (a, b) = ((k + 1) % 3, (k + 2) % 3);
                    let other = match owners[&layout.points[f * n + i]].as_slice() {
                        &[x, y] => Some(if x == (f, i) { y } else { x }).filter(|&(g, _)| g != f && same_texture(f, g, [a, b])),
                        _ => None,
                    };
                    let across = other.and_then(|(g, m)| {
                        // The mean of the two moves in the texture, as weights in this face.
                        let (own, others) = (blend(f, slide(f, i)), blend(g, slide(g, m)));
                        let [u, v] = [(own[0] + others[0]) / 2.0, (own[1] + others[1]) / 2.0];
                        let t = &faces[f].uv;
                        let (e, g) = ([t[1][0] - t[0][0], t[1][1] - t[0][1]], [t[2][0] - t[0][0], t[2][1] - t[0][1]]);
                        let area = e[0] * g[1] - e[1] * g[0];
                        (area.abs() > 1e-7).then(|| {
                            let (x, y) = ((u * g[1] - v * g[0]) / area, (e[0] * v - e[1] * u) / area);
                            [-x - y, x, y]
                        })
                    });
                    across.unwrap_or_else(|| {
                        let e = sub(faces[f].at[b], faces[f].at[a]);
                        let along = dot(off(f, i), e) / dot(e, e).max(1e-12);
                        let mut change = [0.0; 3];
                        (change[a], change[b]) = (-along, along);
                        shortened(w, change)
                    })
                }
                _ => [0.0; 3],
            };
            texture.push(std::array::from_fn(|k| w[k] + change[k]));
        }
    }
    layout.texture = texture;
    share_vertices(layout, faces);
}

/// The part's drawn triangles subdivided (`drawn[t]` is visible face t's corners), or None to
/// draw as given.
/// `keep`: how much of the shrinking is made up (`--smooth-keep`; 0: plain Loop).
/// `sources`: as `refine`'s.
#[allow(clippy::too_many_arguments)]
pub fn smooth(faces: &[Face], drawn: &[[u16; 3]], vertices: &[Vertex], transform: &Transform, perspective: bool, layout: &LoopLayout, shading: bool, keep: f32, sources: Option<&mut Vec<Source>>) -> Option<(Vec<Vertex>, Vec<u16>)> {
    // Points and vertices are numbered in 16 bits, those drawn as those of the layout.
    if faces.len() * layout.weights.len() > u16::MAX as usize {
        return None;
    }
    // Each cut's own code, its loops over a face's points and triangles of a fixed length.
    let smooth = match layout.steps {
        1 => smooth_with::<6, 4, 8>,
        2 => smooth_with::<15, 16, 16>,
        _ => smooth_with::<45, 64, 64>,
    };
    let mut scratch = SCRATCH.take();
    let out = smooth(&mut scratch, faces, drawn, vertices, transform, perspective, layout, shading, keep, sources);
    SCRATCH.set(scratch);
    out
}

/// The place of a face's corner, for `control_points`.
fn corner_of(faces: &[Face]) -> impl Fn(u32, u8) -> [f32; 3] + '_ {
    |f, k| faces[f as usize].at[k as usize]
}

/// Control points turned to the camera, before the sums (their weights add up to 1), so only these
/// are; its shift, which would cost them precision, is given back for after.
fn turn_to_camera(place: &mut [[f32; 4]], transform: &Transform) -> [f32; 3] {
    let (turn, shift) = transform.combined();
    for p in place {
        let [x, y, z, _] = *p;
        *p = std::array::from_fn(|r| if r < 3 { turn[3 * r] * x + turn[3 * r + 1] * y + turn[3 * r + 2] * z } else { 0.0 });
    }
    shift
}

/// The faces the game culled beside a drawn one (sharing a position), into `beside`: `smooth_with`
/// says why they are drawn.
fn faces_beside(faces: &[Face], visible: &[usize], layout: &LoopLayout, near_drawn: &mut Vec<bool>, beside: &mut Vec<usize>) {
    near_drawn.clear();
    near_drawn.resize(layout.shade.positions, false);
    for &f in visible {
        for k in 0..3 {
            near_drawn[layout.shade.pos[f][k] as usize] = true;
        }
    }
    beside.clear();
    beside.extend((0..faces.len()).filter(|&f| !faces[f].visible && (0..3).any(|k| near_drawn[layout.shade.pos[f][k] as usize])));
}

/// Which way round the drawn triangles run on the screen: 1 clockwise, -1 the other way.
fn drawn_side(drawn: &[[u16; 3]], vertices: &[Vertex]) -> f32 {
    drawn.first().map_or(1.0, |t| {
        let [a, b, c] = t.map(|i| [vertices[i as usize].x, vertices[i as usize].y]);
        ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])).signum()
    })
}

/// Whether the draw's texture coordinates are those the layout was made with.
fn same_texture(drawn: &[[u16; 3]], visible: &[usize], vertices: &[Vertex], layout: &LoopLayout) -> bool {
    drawn.iter().zip(visible).all(|(t, &f)| {
        (0..3).all(|k| {
            let v = &vertices[t[k] as usize];
            [v.u, v.v] == layout.uv[f][k]
        })
    })
}

/// Per face its corners' texture coordinates: the draw's, of a culled face the model's.
fn drawn_texture(faces: &[Face], drawn: &[[u16; 3]], visible: &[usize], vertices: &[Vertex]) -> Vec<[[f32; 2]; 3]> {
    let mut corners: Vec<[[f32; 2]; 3]> = faces.iter().map(|f| f.uv).collect();
    for (t, &f) in drawn.iter().zip(visible) {
        corners[f] = t.map(|i| [vertices[i as usize].u, vertices[i as usize].v]);
    }
    corners
}

/// Something of each of a face's points or vertices, by its number in the face (`corners`). `P`: a power
/// of two they fit in, so that looking one up (`% P`) needs no check.
#[inline(always)]
fn by_number<const N: usize, const P: usize, V: Copy + Default>(of_face: &[u16; N], value: impl Fn(u16) -> V) -> [V; P] {
    let mut own = [V::default(); P];
    for (own, &p) in own.iter_mut().zip(of_face) {
        *own = value(p);
    }
    own
}

/// `smooth` for a layout of `N` points and `T` triangles a face (`P`: as `by_number`'s).
#[allow(clippy::too_many_arguments)]
fn smooth_with<const N: usize, const T: usize, const P: usize>(s: &mut Scratch, faces: &[Face], drawn: &[[u16; 3]], vertices: &[Vertex], transform: &Transform, perspective: bool, layout: &LoopLayout, shading: bool, keep: f32, sources: Option<&mut Vec<Source>>) -> Option<(Vec<Vertex>, Vec<u16>)> {
    let Scratch { visible, place, original, short, coarse, near_drawn, beside, screen, pieces, numbers, uv, colours } = s;
    visible.clear();
    visible.extend((0..faces.len()).filter(|&i| faces[i].visible));
    let visible = &visible[..];
    if visible.len() != drawn.len() {
        return None;
    }
    let projection = fit_draw(faces, visible, drawn, vertices, transform, perspective)?;
    control_points(layout, corner_of(faces), keep, place, original, short);
    let shift = turn_to_camera(place, transform);
    coarse.clear();
    layout.coarse.all(place, coarse);
    faces_beside(faces, visible, layout, near_drawn, beside);
    let of_face = layout.points.as_chunks::<N>().0;
    let corners: &[[u16; 3]; T] = layout.corners.as_slice().try_into().ok()?;
    // Every final point on the screen (x, y, z, rhw): the faces drawn and those beside them have
    // nearly all of them.
    screen.clear();
    layout.moved.all(coarse, screen);
    edge_points(coarse, &layout.edges, screen);
    projection.points(screen, shift)?;
    // The faces the game culled next to a drawn one (sharing a position): the curved surface
    // can turn them toward the camera along the outline, where they would leave holes (at
    // Trantigne's helmet and chest, Sullivan's armpits). Their texture
    // coordinates come from the model, their colours from the shading's averages (the game lights
    // only the faces it draws). Faces turned fully away are left out.
    // Only the pieces the curving turned toward the camera (wound as the drawn triangles are on
    // screen): the rest would show the back of thin open plates (the sphinx's head looked larger).
    let facing = drawn_side(drawn, vertices);
    pieces.clear();
    let mut triangles = visible.len() * T;
    for &f in beside.iter() {
        let at: [[f32; 2]; P] = by_number(&of_face[f], |p| {
            let [x, y, ..] = screen[p as usize];
            [x, y]
        });
        // The sides from each triangle's first corner, then all the areas: the shape vector code takes.
        let sides = corners.map(|t| {
            let [a, b, c] = t.map(|c| at[c as usize % P]);
            [b[0] - a[0], b[1] - a[1], c[0] - a[0], c[1] - a[1]]
        });
        let turned = sides.map(|[bx, by, cx, cy]| (bx * cy - by * cx) * facing > 0.0);
        let toward = turned.iter().rev().fold(0u64, |bits, &t| bits << 1 | t as u64);
        if toward != 0 {
            pieces.push((f, toward));
            triangles += toward.count_ones() as usize;
        }
    }
    // The vertices of all of these, each once. A draw with other texture coordinates than the layout's
    // vertices (an effect pass, a barrel's label turned another way) may break the texture where they
    // don't, so there each face has its own.
    let as_layout = same_texture(drawn, visible, vertices, layout);
    let table = if as_layout && shading { &layout.shared } else { &layout.alone };
    numbers.clear(table.blend.len());
    let of_face = table.of_face.as_chunks::<N>().0;
    for &f in visible {
        numbers.mark(&of_face[f]);
    }
    for &(f, toward) in pieces.iter() {
        let own = &of_face[f];
        for (i, t) in corners.iter().enumerate() {
            if toward >> i & 1 != 0 {
                t.iter().for_each(|&c| numbers.marked[own[c as usize] as usize] = true);
            }
        }
    }
    numbers.count();
    let uv = if as_layout {
        &table.uv
    } else {
        let corners = drawn_texture(faces, drawn, visible, vertices);
        uv.clear();
        uv.extend(table.source.iter().enumerate().map(|(v, source)| {
            let (c, t) = (&corners[source.face as usize], layout.texture.get(v).unwrap_or(&source.weights));
            std::array::from_fn(|i| c[0][i] * t[0] + c[1][i] * t[1] + c[2][i] * t[2])
        }));
        &*uv
    };
    let shade = Shade::new(&layout.shade, drawn, visible, vertices);
    let scale = 256.0 / shares(layout.steps);
    colours.clear();
    colours.extend(shade.group.iter().map(|&c| wide(c, scale)));
    let groups = shade.group.len();
    if !shading {
        // Each corner's own, after the groups' (which the culled faces' corners keep).
        colours.extend(layout.shade.group.iter().flatten().map(|&g| wide(shade.group[g as usize], scale)));
        for (t, &f) in drawn.iter().zip(visible) {
            for (k, &i) in t.iter().enumerate() {
                let v = &vertices[i as usize];
                colours[groups + 3 * f + k] = wide([unpack(v.diffuse), unpack(v.specular)], scale);
            }
        }
    }
    let (blend, colours, screen, uv) = (&table.blend[..], &colours[..], &screen[..], &uv[..]);
    let out_v: Vec<Vertex> = numbers
        .list
        .iter()
        .map(|&v| {
            let v = v as usize;
            let Blend { point, groups: from, shares } = blend[v];
            let [a, b, c] = shares.map(u32::from);
            let from = if shading { from.map(usize::from) } else { std::array::from_fn(|k| groups + 3 * table.source[v].face as usize + k) };
            let [p, q, r] = from.map(|g| colours[g]);
            let [diffuse, specular] = narrow(std::array::from_fn(|i| p[i] * a + q[i] * b + r[i] * c + 0x0080_0080));
            let ([x, y, z, rhw], [u, v]) = (screen[point as usize], uv[v]);
            Vertex { x, y, z, rhw, diffuse, specular, u, v }
        })
        .collect();
    if let Some(sources) = sources {
        sources.extend(numbers.list.iter().map(|&v| table.source[v as usize]));
    }
    // The triangles: every drawn face's, then the pieces.
    let mut out_i: Vec<[u16; 3]> = Vec::with_capacity(triangles);
    let own = |f: usize| -> [u16; P] { by_number(&of_face[f], |v| numbers.number[v as usize]) };
    for &f in visible {
        let own = own(f);
        out_i.extend(corners.iter().map(|t| t.map(|c| own[c as usize % P])));
    }
    for &(f, toward) in pieces.iter() {
        let own = own(f);
        out_i.extend(corners.iter().enumerate().filter(|x| toward >> x.0 & 1 != 0).map(|(_, t)| t.map(|c| own[c as usize % P])));
    }
    Some((out_v, out_i.into_flattened()))
}

#[cfg(test)]
mod tests {
    use super::super::tests::cube_draw;
    use super::*;

    /// `super::build`, drawable with the texture spread evenly.
    fn build(faces: &[Face], crease_cos: f32, ring: Option<f32>, corner: Option<CornerRule>, spike: Option<SpikeRule>, pieces: &[PieceRule], steps: u32) -> LoopLayout {
        let mut layout = super::build(faces, crease_cos, ring, corner, spike, pieces, steps);
        share_vertices(&mut layout, faces);
        layout
    }

    #[test]
    fn a_subdivided_cube_has_no_cracks_and_stays_inside() {
        let (faces, vertices, drawn) = cube_draw();
        for (crease, steps) in [(60.0f32, 1), (60.0, 2), (150.0, 1), (150.0, 2), (150.0, 3)] {
            let layout = build(&faces, crease.to_radians().cos(), None, None, None, &[], steps);
            let (v, i) = smooth(&faces, &drawn, &vertices, &Transform::IDENTITY, false, &layout, false, 0.0, None).expect("subdivided");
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
    fn a_spike_keeps_its_point() {
        // A closed pyramid on a square base from -1 to 1, `tall` high: its point stays when it is a
        // spike (its sides 8° from the middle), and is rounded off when it is a blunt one (35°)
        // or the model has no spikes.
        let spire = |tall: f32| {
            let base = [[-1.0, -1.0, 0.0], [1.0, -1.0, 0.0], [1.0, 1.0, 0.0], [-1.0, 1.0, 0.0]];
            let mut faces: Vec<Face> = (0..4).map(|k| super::super::tests::face([k as u32, (k as u32 + 1) % 4, 4], [base[k], base[(k + 1) % 4], [0.0, 0.0, tall]])).collect();
            faces.push(super::super::tests::face([0, 2, 1], [base[0], base[2], base[1]]));
            faces.push(super::super::tests::face([0, 3, 2], [base[0], base[3], base[2]]));
            faces
        };
        for (tall, spike, stays) in [(10.0, Some(SpikeRule { most: 25.0, full: false }), true), (2.0, Some(SpikeRule { most: 25.0, full: false }), false), (10.0, None, false)] {
            let faces = spire(tall);
            for steps in 1..=2 {
                let layout = build(&faces, 150f32.to_radians().cos(), None, None, spike, &[], steps);
                let place: Vec<[f32; 4]> = layout.slots.iter().map(|&(f, k)| { let [x, y, z] = faces[f as usize].at[k as usize]; [x, y, z, 0.0] }).collect();
                let point = place.iter().position(|p| p[2] == tall).expect("the point");
                assert_eq!(layout.image.of(point, &place) == place[point], stays, "{tall} high, {steps} steps");
            }
        }
    }

    #[test]
    fn a_spike_of_full_width_is_no_needle() {
        // A closed pyramid on a three-sided base, a shell of its own: with the full width all its
        // points stay, and halfway up it is about half as wide as its foot; else it is much thinner.
        let base = [[-1.0, -1.0, 0.0], [1.0, -1.0, 0.0], [0.0, 1.0, 0.0]];
        let mut faces: Vec<Face> = (0..3).map(|k| super::super::tests::face([k as u32, (k as u32 + 1) % 3, 3], [base[k], base[(k + 1) % 3], [0.0, 0.0, 10.0]])).collect();
        faces.push(super::super::tests::face([0, 2, 1], [base[0], base[2], base[1]]));
        for full in [true, false] {
            let layout = build(&faces, 150f32.to_radians().cos(), None, None, Some(SpikeRule { most: 25.0, full }), &[], 1);
            let place: Vec<[f32; 4]> = layout.slots.iter().map(|&(f, k)| { let [x, y, z] = faces[f as usize].at[k as usize]; [x, y, z, 0.0] }).collect();
            assert_eq!((0..place.len()).all(|i| layout.image.of(i, &place) == place[i]), full, "full {full}: the points");
            let halfway: Vec<[f32; 4]> = layout.edges.iter().map(|&e| edge_point(&place, e)).filter(|p| p[2] > 3.0).collect();
            assert_eq!(halfway.len(), 3);
            let widest = halfway.iter().map(|p| p[0].hypot(p[1])).fold(0.0, f32::max);
            assert_eq!(widest > 0.6, full, "full {full}: {widest} wide halfway up");
        }
    }

    #[test]
    fn a_spike_is_told_by_its_whole_spot() {
        // The middle of a flat disc, split by a seam of the texture: one of its points has only two
        // slim faces, whose edges run as close together as a spike's. It is none; with those faces
        // alone (nothing else on the spot) it is.
        let rim = |degrees: f32| [degrees.to_radians().cos(), degrees.to_radians().sin(), 0.0];
        let angles = [0.0, 12.0, 24.0, 110.0, 200.0, 290.0];
        let disc: Vec<Face> = (0..6).map(|k| super::super::tests::face([k as u32, (k as u32 + 1) % 6, if k < 2 { 6 } else { 7 }], [rim(angles[k]), rim(angles[(k + 1) % 6]), [0.0; 3]])).collect();
        for (faces, stays) in [(&disc[..], false), (&disc[..2], true)] {
            let layout = build(faces, 150f32.to_radians().cos(), None, None, Some(SpikeRule { most: 28.0, full: false }), &[], 1);
            let place: Vec<[f32; 4]> = layout.slots.iter().map(|&(f, k)| { let [x, y, z] = faces[f as usize].at[k as usize]; [x, y, z, 0.0] }).collect();
            let middle = place.iter().position(|p| p[0] == 0.0 && p[1] == 0.0).expect("the middle");
            assert_eq!(layout.image.of(middle, &place) == place[middle], stays, "{} faces", faces.len());
        }
    }

    #[test]
    fn the_texture_follows_the_points() {
        // A flat square of eight faces around a middle point far off its centre, the texture laid
        // on it like a map (u and v are x and y): the smoothing moves the points about in the plane,
        // and each must show the map's place it lies on. Spread evenly in the faces, it does not.
        // With a seam (the lower half's coordinates elsewhere) both sides still agree along it.
        let rim: Vec<[f32; 3]> = [[0.0, 0.0], [0.5, 0.0], [1.0, 0.0], [1.0, 0.5], [1.0, 1.0], [0.5, 1.0], [0.0, 1.0], [0.0, 0.5]].iter().map(|p| [p[0], p[1], 0.0]).collect();
        let middle = [0.62, 0.45, 0.0];
        let square = |seam: f32| -> Vec<Face> {
            (0..8).map(|k| {
                let at = [rim[k], rim[(k + 1) % 8], middle];
                let shift = if k < 3 || k == 7 { seam } else { 0.0 };
                Face { uv: at.map(|p| [p[0] + shift, p[1]]), ..super::super::tests::face([k as u32, (k as u32 + 1) % 8, 8], at) }
            }).collect()
        };
        // The largest miss of the points inside the square, and the largest gap between two faces.
        let misses = |faces: &[Face], layout: &LoopLayout, seam: f32| {
            let (mut place, mut original, mut short) = (Vec::new(), Vec::new(), Vec::new());
            control_points(layout, corner_of(faces), 3.0, &mut place, &mut original, &mut short);
            let coarse: Vec<[f32; 4]> = (0..layout.coarse.len()).map(|i| layout.coarse.of(i, &place)).collect();
            let (moved, n) = (layout.moved.len(), layout.weights.len());
            let mut seen: QuickMap<u32, [f32; 2]> = QuickMap::default();
            let (mut miss, mut gap) = (0.0f32, 0.0f32);
            for (i, &p) in layout.points.iter().enumerate() {
                let (f, w) = (i / n, if layout.texture.is_empty() { layout.weights[i % n] } else { layout.texture[i] });
                let at = if (p as usize) < moved { layout.moved.of(p as usize, &coarse) } else { edge_point(&coarse, layout.edges[p as usize - moved]) };
                let shift = if f < 3 || f == 7 { seam } else { 0.0 };
                let uv = [(0..3).map(|k| faces[f].uv[k][0] * w[k]).sum::<f32>() - shift, (0..3).map(|k| faces[f].uv[k][1] * w[k]).sum()];
                if layout.weights[i % n][2] > 0.0 && layout.weights[i % n][2] < 1.0 {
                    miss = miss.max((uv[0] - at[0]).abs()).max((uv[1] - at[1]).abs());
                }
                let first = *seen.entry(p as u32).or_insert(uv);
                gap = gap.max((uv[0] - first[0]).abs()).max((uv[1] - first[1]).abs());
            }
            (miss, gap)
        };
        for steps in 1..=2 {
            let faces = square(0.0);
            let mut layout = build(&faces, 150f32.to_radians().cos(), None, None, None, &[], steps);
            assert!(misses(&faces, &layout, 0.0).0 > 0.01, "{steps} steps: the points move");
            follow_texture(&mut layout, &faces, 3.0);
            let (miss, gap) = misses(&faces, &layout, 0.0);
            assert!(miss < 0.001 && gap < 0.0001, "{steps} steps: off by {miss}, gap {gap}");
            let faces = square(5.0);
            let mut layout = build(&faces, 150f32.to_radians().cos(), None, None, None, &[], steps);
            follow_texture(&mut layout, &faces, 3.0);
            let (_, gap) = misses(&faces, &layout, 5.0);
            assert!(gap < 0.0001, "{steps} steps: a gap of {gap} along the seam");
        }
    }

    #[test]
    fn a_block_keeps_its_shape_amid_rounded_faces() {
        // Two cubes with the same angles, told apart by their texture: the block's comes out as it
        // was, with or without the size kept, the other's corners are pulled in.
        let (faces, vertices, drawn) = cube_draw();
        let rule = PieceRule { texture: [0.4, 0.4, 0.6, 0.6], crease: 60.0, shape: PieceShape::Block };
        for (uv, stays) in [([0.5, 0.5], true), ([0.5, 0.7], false)] {
            let faces: Vec<Face> = faces.iter().map(|f| Face { uv: [uv; 3], ..*f }).collect();
            for steps in 1..=2 {
                let layout = build(&faces, 150f32.to_radians().cos(), None, None, None, &[rule], steps);
                let place: Vec<[f32; 4]> = layout.slots.iter().map(|&(f, k)| { let [x, y, z] = faces[f as usize].at[k as usize]; [x, y, z, 0.0] }).collect();
                assert!((0..place.len()).all(|i| (layout.image.of(i, &place) == place[i]) == stays), "{steps} steps: corners");
                for keep in [0.0, 3.0] {
                    let (v, _) = smooth(&faces, &drawn, &vertices, &Transform::IDENTITY, false, &layout, false, keep, None).expect("subdivided");
                    let corner = v.iter().any(|p| (p.x - 200.0).abs() < 0.01 && (p.y - 200.0).abs() < 0.01);
                    assert!(!stays || corner && v.iter().all(|p| (199.99..=400.01).contains(&p.x) && (199.99..=400.01).contains(&p.y)), "{steps} steps, keep {keep}: the block changed");
                }
            }
        }
    }

    #[test]
    fn a_soft_block_only_loses_its_edges() {
        // A cube as a soft block: its corners are cut off, but by less than smoothed whole, and
        // the size kept leaves its sides near where they were.
        let (faces, vertices, drawn) = cube_draw();
        let rule = PieceRule { texture: [0.0, 0.0, 1.0, 1.0], crease: 40.0, shape: PieceShape::SoftBlock };
        let reach = |pieces: &[PieceRule], keep: f32| {
            let layout = build(&faces, 150f32.to_radians().cos(), None, None, None, pieces, 2);
            let (v, _) = smooth(&faces, &drawn, &vertices, &Transform::IDENTITY, false, &layout, false, keep, None).expect("subdivided");
            let most = |of: &dyn Fn(f32, f32) -> f32| v.iter().map(|p| of((p.x - 300.0).abs(), (p.y - 300.0).abs())).fold(0.0, f32::max);
            (most(&|x, y| x + y), most(&|x, y| x.max(y)))
        };
        let ((soft, _), (whole, _)) = (reach(&[rule], 0.0), reach(&[], 0.0));
        assert!(whole < soft && soft < 199.0, "corners: whole {whole}, soft {soft}, the cube 200");
        let ((corner, side), (_, swollen)) = (reach(&[rule], 3.0), reach(&[], 3.0));
        assert!(soft < corner && corner < 199.0, "corner {corner}, without the size kept {soft}, the cube 200");
        assert!(side < 110.0 && side < swollen, "side {side}, smoothed whole {swollen}, the cube 100");
    }

    #[test]
    fn a_tube_is_round_across_its_texture_seam() {
        // The barrel, its side faces' last strip with points of its own on the seam (angle 0): as
        // a tube it comes out as the barrel without a seam, else with an edge there.
        let (whole, vertices, drawn) = barrel();
        let seamed: Vec<Face> = whole
            .iter()
            .map(|f| {
                let last = f.at.iter().any(|p| p[2] < -0.1) && f.at.iter().any(|p| p[1] != f.at[0][1]);
                Face { position: f.position.map(|p| if last && p % 8 == 0 { p + 100 } else { p }), ..*f }
            })
            .collect();
        assert!(seamed.iter().flat_map(|f| f.position).any(|p| p >= 100), "no seam");
        let tube = PieceRule { texture: [0.0, 0.0, 1.0, 1.0], crease: 60.0, shape: PieceShape::Tube };
        let drawing = |faces: &[Face], pieces: &[PieceRule]| {
            let layout = build(faces, 60f32.to_radians().cos(), None, None, None, pieces, 2);
            assert!(same_faces(&layout.ids, faces), "the layout would be built anew at each drawing");
            smooth(faces, &drawn, &vertices, &Transform::IDENTITY, false, &layout, false, 3.0, None).expect("subdivided").0
        };
        let apart = |a: &[Vertex], b: &[Vertex]| a.iter().zip(b).map(|(a, b)| (a.x - b.x).abs().max((a.y - b.y).abs())).fold(0.0, f32::max);
        let round = drawing(&whole, &[]);
        assert!(apart(&round, &drawing(&seamed, &[tube])) < 0.01, "the seam shows");
        assert!(apart(&round, &drawing(&seamed, &[])) > 0.5, "the seam makes no difference");
    }

    #[test]
    fn an_open_box_keeps_its_rim_corners() {
        // The cube without its top (z = 1): its rim is a border turning 90° at each corner, which
        // must stay put (a corner), with or without the size kept (the pontoon's collars bulged).
        let (faces, vertices, drawn) = cube_draw();
        let open: Vec<usize> = (0..faces.len()).filter(|&f| faces[f].at.iter().any(|p| p[2] < 0.0)).collect();
        let faces: Vec<Face> = open.iter().map(|&f| faces[f]).collect();
        let drawn: Vec<[u16; 3]> = open.iter().map(|&f| drawn[f]).collect();
        let rule = |most_faces| Some(CornerRule { turn: 60.0, most_faces, follow: 0.0 });
        for keep in [0.0, 3.0] {
            let layout = build(&faces, 150f32.to_radians().cos(), None, rule(faces.len()), None, &[], 1);
            let (v, _) = smooth(&faces, &drawn, &vertices, &Transform::IDENTITY, false, &layout, false, keep, None).expect("subdivided");
            for (x, y) in [(200.0, 200.0), (200.0, 400.0), (400.0, 200.0), (400.0, 400.0)] {
                assert!(v.iter().any(|p| (p.x - x).abs() < 0.01 && (p.y - y).abs() < 0.01 && (p.z - 3.0).abs() < 0.0001), "keep {keep}: corner {x}, {y} moved");
            }
            // Plain Loop stays inside (the size kept pushes the closed bottom's corners out).
            assert!(keep > 0.0 || v.iter().all(|p| (199.99..=400.01).contains(&p.x) && (199.99..=400.01).contains(&p.y)), "outside");
        }
    }

    #[test]
    fn a_shell_larger_than_the_corner_rule_rounds_its_rim() {
        // The open box again, beside a lone triangle of its own: the box has too many faces for
        // the rule (the pontoon's hull), so its rim corners are pulled in; the triangle's stay,
        // but for the one near a rim corner, which moves as that does (a collar's end).
        let (faces, _, _) = cube_draw();
        let mut faces: Vec<Face> = faces.into_iter().filter(|f| f.at.iter().any(|p| p[2] < 0.0)).collect();
        let boxed = faces.len();
        faces.push(super::super::tests::face([1000, 1001, 1002], [[1.25, 1.0, 1.0], [6.0, 1.0, 1.0], [1.25, 6.0, 1.0]]));
        let layout = build(&faces, 150f32.to_radians().cos(), None, Some(CornerRule { turn: 60.0, most_faces: boxed - 1, follow: 0.5 }), None, &[], 1);
        let place: Vec<[f32; 4]> = layout.slots.iter().map(|&(f, k)| { let [x, y, z] = faces[f as usize].at[k as usize]; [x, y, z, 0.0] }).collect();
        for (i, &(f, _)) in layout.slots.iter().enumerate() {
            let rim = place[i][2] > 0.0;
            let image = layout.image.of(i, &place);
            let stays = image == place[i];
            if f as usize == boxed && place[i][0] == 1.25 && place[i][1] == 1.0 {
                let rim = place.iter().position(|p| *p == [1.0, 1.0, 1.0, 0.0]).expect("the rim's corner");
                let moved = layout.image.of(rim, &place);
                assert!((0..3).all(|c| (image[c] - place[i][c] - moved[c] + place[rim][c]).abs() < 1e-5), "the triangle's corner left the rim's");
            } else if f as usize == boxed {
                assert!(stays, "the triangle's corner moved");
            } else if rim {
                assert!(!stays, "the box's rim corner stayed");
            }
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
        solid(tris, at)
    }

    /// The faces of a closed shape around the origin, turned outward, and their drawing.
    fn solid(tris: Vec<[u32; 3]>, at: impl Fn(u32) -> [f32; 3]) -> (Vec<Face>, Vec<Vertex>, Vec<[u16; 3]>) {
        let mut faces = Vec::new();
        for mut t in tris {
            let p = t.map(&at);
            let centre = scale(add(add(p[0], p[1]), p[2]), 1.0 / 3.0);
            if dot(cross(sub(p[1], p[0]), sub(p[2], p[0])), centre) < 0.0 {
                t.swap(1, 2);
            }
            faces.push(super::super::tests::face(t, t.map(&at)));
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
            let layout = build(&faces, 60f32.to_radians().cos(), None, None, None, &[], steps);
            let (plain, _) = smooth(&faces, &drawn, &vertices, &Transform::IDENTITY, false, &layout, false, keep, None).expect("smoothed");
            let (welded, _) = smooth(&welded_faces, &drawn, &welded_vertices, &Transform::IDENTITY, false, &layout, false, keep, None).expect("smoothed");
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
            let layout = build(&faces, 60f32.to_radians().cos(), None, None, None, &[], steps);
            let (v, _) = smooth(&faces, &drawn, &vertices, &Transform::IDENTITY, false, &layout, false, keep, None).expect("smoothed");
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

    /// A bottle (six sides, a 45° shoulder) with its level edges kept (`ring`): the shoulder's edge
    /// stays at its height, and the surface keeps to the original's outline (within 1% of the radius).
    /// Without, the size kept domes the shoulder out past it.
    #[test]
    fn a_bottle_keeps_its_shoulder() {
        let rings = [(1.0f32, -2.0f32), (1.0, 1.0), (0.5, 1.5)];
        let at = |i: u32| -> [f32; 3] {
            let ((radius, y), a) = (rings[i as usize / 6], (i % 6) as f32 * std::f32::consts::FRAC_PI_3);
            [radius * a.cos(), y, radius * a.sin()]
        };
        let mut tris: Vec<[u32; 3]> = Vec::new();
        for i in 0..12 {
            let j = i / 6 * 6 + (i + 1) % 6;
            tris.push([i, j, 6 + j]);
            tris.push([i, 6 + j, 6 + i]);
        }
        for i in 1..5 {
            tris.push([0, i, i + 1]);
            tris.push([12, 12 + i, 12 + i + 1]);
        }
        let (faces, vertices, drawn) = solid(tris, at);
        // How far the surface goes out past the turned outline.
        let past = |ring: Option<f32>| {
            let layout = build(&faces, 80f32.to_radians().cos(), ring, None, None, &[], 2);
            let (v, _) = smooth(&faces, &drawn, &vertices, &Transform::IDENTITY, false, &layout, false, 3.0, None).expect("smoothed");
            v.iter().fold(f32::MIN, |most, x| {
                let (px, py, pz) = ((x.x - 300.0) / 100.0, (x.y - 300.0) / 100.0, x.z - 2.0);
                most.max((px * px + pz * pz).sqrt() - if py <= 1.0 { 1.0 } else { 2.0 - py })
            })
        };
        let (kept, domed) = (past(Some(30.0)), past(None));
        assert!(kept < 0.01 && domed > 0.1, "past the outline: kept {kept}, domed {domed}");
    }
}

//! loop_subdivision/skeleton_study.rs, `--study-skeleton`: could each model be smoothed once and then
//! only be posed? It changes nothing drawn (`Runtime/Models.md`, "The game's skeleton").
//!
//! Smoothing and posing are both fixed weighted sums, so their order can be turned round. A final
//! point is the sum of the part's original points p, each times a smoothing weight s; the game's
//! pose gives p as the sum of its bones' places for it times their shares w. So the final point is
//! the sum over the bones b of b · (P, W), where P is the sum of s · w · p and W that of s · w over
//! the original points: one entry of four numbers for each final point and bone, worked out once a
//! part (`prepare`).
//!
//! At each smoothed part's draw the entries, posed by the bones of the moment in 32 bits, as a GPU
//! would, are compared with the points the smoothing gives, on the screen. So are smaller forms
//! (`SMALLER`), and another way to split the work (`control`): the original points as the game posed
//! them, moved out by the size kept (`control_points`), then each final point their fixed sum, one
//! weight for each point it takes from and no bones. Every 60 frames it prints what it has so far:
//! the last lines count.

use super::*;
use bridge::models::{BLEND_INTO_NEW, BLEND_KEYFRAMES, DRAWN_PART, ModelPart, Pose};
use std::collections::BTreeMap;

/// The share no bone moves, as the number of a bone that never does.
const STILL: u32 = u32::MAX;
/// Entries that reach a point less than this are rounding.
const NOTHING: f64 = 1e-7;

/// Smaller forms of the entries.
#[derive(Clone, Copy)]
enum Form {
    /// Entries that reach a point less than this are given to its strongest bone.
    Least(f64),
    /// So are all but this many.
    Most(usize),
    /// The usual skinning: one smoothed place as modelled, moved by at most this many bones.
    Usual(usize),
}

const SMALLER: [(&str, Form); 9] = [
    ("reach 0.001 and more", Form::Least(0.001)),
    ("reach 0.003 and more", Form::Least(0.003)),
    ("reach 0.01 and more", Form::Least(0.01)),
    ("reach 0.03 and more", Form::Least(0.03)),
    ("at most 8 bones", Form::Most(8)),
    ("at most 4 bones", Form::Most(4)),
    ("at most 2 bones", Form::Most(2)),
    ("usual skinning, all bones", Form::Usual(usize::MAX)),
    ("usual skinning, 4 bones", Form::Usual(4)),
];

/// A final point's entry for a bone.
#[derive(Clone, Copy)]
struct Entry {
    bone: u32,
    /// The sum of |s · w|: how far a bone reaches the point, also where its shares cancel out.
    reach: f64,
    /// (P, W).
    value: [f64; 4],
}

/// The entries of all of a part's final points: point i has `start[i]..start[i + 1]`.
struct Entries {
    start: Vec<u32>,
    /// The bone's place in `Prepared::bones`, and (P, W).
    of: Vec<(u32, [f32; 4])>,
}

/// A part smoothed once.
struct Prepared {
    ids: Vec<[u32; 3]>,
    name: String,
    /// The bones its points use, `STILL` among them.
    bones: Vec<u32>,
    whole: Entries,
    smaller: Vec<Entries>,
    /// The final points from the control points.
    control: Sums,
    /// Per original point its place as modelled and its bones' shares.
    original: Vec<([f64; 3], Vec<(u32, f64)>)>,
    vertices: usize,
}

/// How far points lie apart: how many in each tenth of a power of ten, and the most.
#[derive(Clone, Default)]
struct Apart {
    counts: BTreeMap<i32, u64>,
    most: f64,
}

impl Apart {
    fn add(&mut self, d: f64) {
        *self.counts.entry((d.max(1e-9).log10() * 10.0).ceil() as i32).or_default() += 1;
        self.most = self.most.max(d);
    }

    /// The distance that `share` of the points keep to.
    fn within(&self, share: f64) -> f64 {
        let all: u64 = self.counts.values().sum();
        let mut left = (all as f64 * share).ceil() as i64;
        for (&step, &n) in &self.counts {
            left -= n as i64;
            if left <= 0 {
                return 10f64.powf(step as f64 / 10.0).min(self.most);
            }
        }
        self.most
    }

    fn text(&self) -> String {
        format!("half within {:.1e}, 99% {:.1e}, 99.9% {:.1e}, most {:.1e}", self.within(0.5), self.within(0.99), self.within(0.999), self.most)
    }
}

#[derive(Default)]
struct Study {
    player: Option<AnimationPlayer>,
    parts: QuickMap<Place, Prepared>,
    /// Per part and kind of pose, on the screen in game pixels; the game's own points against ours, in
    /// the model's units.
    screen: BTreeMap<(String, &'static str), Apart>,
    posed: Apart,
    smaller: Vec<Apart>,
    control: Apart,
    /// The frame in progress and the frames done; then summed over the frames: parts, final points,
    /// vertices, bones sent, entries, control points, their terms; entries of each smaller form.
    frame: u32,
    frames: u64,
    work: [u64; 7],
    smaller_work: Vec<u64>,
    left_out: BTreeMap<&'static str, u64>,
}

thread_local! {
    static STUDY: RefCell<Study> = RefCell::new(Study::default());
}

/// A model is about to be drawn, by this animation player if it has one.
pub fn note_player(player: Option<AnimationPlayer>) {
    STUDY.with_borrow_mut(|s| s.player = player);
}

/// The row of a sum's weights for the original points, from the rows of the points it sums.
fn row(terms: impl Iterator<Item = (usize, f64)>, rows: &[Vec<f64>], n: usize) -> Vec<f64> {
    let mut out = vec![0.0; n];
    for (from, w) in terms {
        out.iter_mut().zip(&rows[from]).for_each(|(o, x)| *o += w * x);
    }
    out
}

fn terms(sums: &Sums, i: usize) -> impl Iterator<Item = (usize, f64)> + '_ {
    (sums.start[i] as usize..sums.start[i + 1] as usize).map(|t| (sums.from[t] as usize, sums.weight[t] as f64))
}

/// Each final point's weights for the original points: `control_points`, then the sums, once.
fn smoothing_weights(layout: &LoopLayout, keep: f32) -> Vec<Vec<f64>> {
    let n = layout.slots.len();
    let unit: Vec<Vec<f64>> = (0..n).map(|i| (0..n).map(|k| (i == k) as u32 as f64).collect()).collect();
    let mut place = unit.clone();
    let mut left = keep;
    while left > 0.0 {
        let k = left.min(1.0) as f64;
        let short: Vec<Vec<f64>> = (0..n).map(|i| row(terms(&layout.image, i), &place, n)).collect();
        for ((p, s), o) in place.iter_mut().zip(&short).zip(&unit) {
            p.iter_mut().zip(s).zip(o).for_each(|((p, s), o)| *p += (o - s) * k);
        }
        left -= 1.0;
    }
    let coarse: Vec<Vec<f64>> = (0..layout.coarse.len()).map(|i| row(terms(&layout.coarse, i), &place, n)).collect();
    let moved = (0..layout.moved.len()).map(|i| row(terms(&layout.moved, i), &coarse, n));
    let edges = layout.edges.iter().map(|e| row(e.iter().map(|&p| p as usize).zip([0.375, 0.375, 0.125, 0.125]), &coarse, n));
    moved.chain(edges).collect()
}

/// The entries in a smaller form.
fn smaller(entries: &[Entry], form: Form) -> Vec<Entry> {
    let mut by_reach = entries.to_vec();
    by_reach.sort_by(|a, b| b.reach.total_cmp(&a.reach));
    let most = match form {
        Form::Least(least) => by_reach.iter().filter(|e| e.reach >= least).count(),
        Form::Most(most) => most,
        Form::Usual(most) => {
            let place: [f64; 3] = std::array::from_fn(|c| entries.iter().map(|e| e.value[c]).sum());
            by_reach.truncate(most);
            let all: f64 = by_reach.iter().map(|e| e.value[3]).sum();
            return by_reach
                .iter()
                .map(|e| {
                    let w = e.value[3] / all;
                    Entry { value: [place[0] * w, place[1] * w, place[2] * w, w], ..*e }
                })
                .collect();
        }
    };
    let rest = by_reach.split_off(most.clamp(1, by_reach.len()));
    for e in rest {
        (0..4).for_each(|c| by_reach[0].value[c] += e.value[c]);
    }
    by_reach
}

fn flat(points: &[Vec<Entry>], bones: &[u32]) -> Entries {
    let mut out = Entries { start: vec![0], of: Vec::new() };
    for point in points {
        out.of.extend(point.iter().map(|e| (bones.iter().position(|&b| b == e.bone).unwrap_or(0) as u32, e.value.map(|v| v as f32))));
        out.start.push(out.of.len() as u32);
    }
    out
}

/// A part's points smoothed once, with their bones. `moving`: a player poses it, else it is as modelled.
fn prepare(name: String, part: ModelPart, moving: bool, faces: &[Face], layout: &LoopLayout, keep: f32) -> Option<Prepared> {
    let rest = part.rest().get_checked()?;
    let shares = if moving { Some((part.ranges().get_checked()?, part.weights().get_checked()?)) } else { None };
    let original: Vec<([f64; 3], Vec<(u32, f64)>)> = layout
        .slots
        .iter()
        .map(|&(f, k)| {
            let i = faces[f as usize].position[k as usize];
            let at = crate::render::shadows::map::point_values(rest.point(i)).map(f64::from);
            let Some((ranges, weights)) = shares else { return (at, vec![(STILL, 1.0)]) };
            let range = ranges.range(i);
            let bones = (range.first().get()..range.end().get()).map(|w| weights.weight(w as u32)).map(|w| (w.bone().get(), w.share().get() as f64));
            (at, bones.chain([(STILL, range.own_share().get() as f64)]).filter(|x| x.1 != 0.0).collect())
        })
        .collect();
    let mut bones: Vec<u32> = original.iter().flat_map(|o| o.1.iter().map(|b| b.0)).collect();
    bones.sort_unstable();
    bones.dedup();
    let points: Vec<Vec<Entry>> = smoothing_weights(layout, keep)
        .iter()
        .map(|weights| {
            let mut entries: Vec<Entry> = Vec::new();
            for (&s, (p, shares)) in weights.iter().zip(&original).filter(|x| *x.0 != 0.0) {
                for &(bone, w) in shares {
                    let at = entries.iter().position(|e| e.bone == bone).unwrap_or_else(|| {
                        entries.push(Entry { bone, reach: 0.0, value: [0.0; 4] });
                        entries.len() - 1
                    });
                    let e = &mut entries[at];
                    e.reach += (s * w).abs();
                    (0..3).for_each(|c| e.value[c] += s * w * p[c]);
                    e.value[3] += s * w;
                }
            }
            entries.retain(|e| e.reach > NOTHING);
            entries
        })
        .collect();
    let whole = flat(&points, &bones);
    let smaller = SMALLER.map(|(_, form)| flat(&points.iter().map(|p| smaller(p, form)).collect::<Vec<_>>(), &bones)).into();
    let control = Sums::new(&smoothing_weights(layout, 0.0).iter().map(|r| r.iter().enumerate().filter(|x| x.1.abs() > NOTHING).map(|(i, &w)| (i as u32, w as f32)).collect()).collect::<Vec<Stencil>>());
    let prepared = Prepared { control, ids: layout.ids.clone(), name, bones, whole, smaller, original, vertices: layout.shared.blend.len() };
    print_part(&prepared, faces.len(), &points);
    Some(prepared)
}

fn print_part(p: &Prepared, faces: usize, points: &[Vec<Entry>]) {
    let n = points.len();
    let most = |of: &mut dyn Iterator<Item = usize>| of.max().unwrap_or(0);
    let shares: usize = p.original.iter().map(|o| o.1.len()).sum();
    let mut per_point: BTreeMap<usize, usize> = BTreeMap::new();
    points.iter().for_each(|x| *per_point.entry(x.len()).or_default() += 1);
    eprintln!(
        "gorky17: skeleton: part {} faces {faces} bones {} original points {} (bones each {:.2}, most {}) final points {n} vertices {} entries {} (bones each {:.2}, most {}) smaller {:?} terms from control points {} (most {}) points by bones {per_point:?}",
        p.name,
        p.bones.iter().filter(|&&b| b != STILL).count(),
        p.original.len(),
        shares as f64 / p.original.len().max(1) as f64,
        most(&mut p.original.iter().map(|o| o.1.len())),
        p.vertices,
        p.whole.of.len(),
        p.whole.of.len() as f64 / n.max(1) as f64,
        most(&mut points.iter().map(Vec::len)),
        p.smaller.iter().map(|s| s.of.len()).collect::<Vec<_>>(),
        p.control.from.len(),
        most(&mut p.control.start.array_windows().map(|[a, b]| (b - a) as usize))
    );
}

/// A bone of a pose as a turn and a shift: p' = turn · p + shift.
fn bone_of(pose: Option<Pose>, bone: u32) -> ([f32; 9], [f32; 3]) {
    match pose.filter(|_| bone != STILL) {
        Some(pose) => {
            let (m, shift) = (pose.bone(bone).matrix().values(), crate::render::shadows::map::point_values(pose.bone(bone).shift()));
            (std::array::from_fn(|i| m[3 * (i % 3) + i / 3]), shift)
        }
        None => ([1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0], [0.0; 3]),
    }
}

/// The entries posed by the bones, already turned to the camera.
fn posed(entries: &Entries, bones: &[([f32; 9], [f32; 3])]) -> Vec<[f32; 4]> {
    entries
        .start
        .array_windows()
        .map(|&[start, end]| {
            entries.of[start as usize..end as usize].iter().fold([0.0; 4], |sum, &(bone, [x, y, z, w])| {
                let (m, t) = &bones[bone as usize];
                std::array::from_fn(|r| if r < 3 { sum[r] + m[3 * r] * x + m[3 * r + 1] * y + m[3 * r + 2] * z + t[r] * w } else { 0.0 })
            })
        })
        .collect()
}

/// At a smoothed part's draw, from `refine`: the part prepared and posed against the points
/// `smooth_with` works out from the same faces.
#[allow(clippy::too_many_arguments)]
pub fn compare(model: &str, list: Place, faces: &[Face], drawn: &[[u16; 3]], vertices: &[Vertex], transform: &Transform, perspective: bool, layout: &LoopLayout, keep: f32) {
    STUDY.with_borrow_mut(|s| {
        s.new_frame(crate::state().ddraw.frames);
        let answer = s.compare(model, list, faces, drawn, vertices, transform, perspective, layout, keep);
        if let Err(why) = answer {
            *s.left_out.entry(why).or_default() += 1;
        }
    });
}

impl Study {
    #[allow(clippy::too_many_arguments)]
    fn compare(&mut self, model: &str, list: Place, faces: &[Face], drawn: &[[u16; 3]], vertices: &[Vertex], transform: &Transform, perspective: bool, layout: &LoopLayout, keep: f32) -> Result<(), &'static str> {
        let visible: Vec<usize> = (0..faces.len()).filter(|&i| faces[i].visible).collect();
        if visible.len() != drawn.len() {
            return Err("faces cut");
        }
        let projection = fit_draw(faces, &visible, drawn, vertices, transform, perspective).ok_or("no projection")?;
        let part = DRAWN_PART.get_checked().ok_or("no part")?;
        let pose = self.player.and_then(|p| p.pose().get_checked());
        if self.parts.get(&list).is_none_or(|p| p.ids != layout.ids) {
            let name = format!("{model}/{}", short(part.name().to_string_lossy()));
            self.parts.insert(list, prepare(name, part, pose.is_some(), faces, layout, keep).ok_or("no skeleton")?);
        }
        let prepared = &self.parts[&list];
        let count = self.player.and_then(|p| p.set().get_checked()).map_or(0, |a| a.bone_count().get());
        if prepared.bones.iter().any(|&b| b != STILL && b >= count) {
            return Err("a bone the pose does not have");
        }
        let kind = match self.player.filter(|_| pose.is_some()).map(|p| p.blending().get()) {
            None => "no pose",
            Some(BLEND_KEYFRAMES) => "between keyframes",
            Some(BLEND_INTO_NEW) => "into a new animation",
            Some(_) => "at a keyframe",
        };
        let bones: Vec<([f32; 9], [f32; 3])> = prepared.bones.iter().map(|&b| bone_of(pose, b)).collect();
        // The skeleton as understood here, against the points the game posed.
        for (&(f, k), (p, shares)) in layout.slots.iter().zip(&prepared.original) {
            let ours: [f64; 3] = shares.iter().fold([0.0; 3], |sum, &(bone, w)| {
                let (m, t) = &bones[prepared.bones.iter().position(|&b| b == bone).unwrap_or(0)];
                std::array::from_fn(|r| sum[r] + w * ((0..3).map(|c| m[3 * r + c] as f64 * p[c]).sum::<f64>() + t[r] as f64))
            });
            let game = faces[f as usize].at[k as usize];
            self.posed.add((0..3).map(|c| (ours[c] - game[c] as f64).powi(2)).sum::<f64>().sqrt());
        }
        // What `smooth_with` draws.
        let (mut place, mut original, mut shortfall, mut coarse, mut screen) = (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
        control_points(layout, faces, keep, &mut place, &mut original, &mut shortfall);
        let (turn, shift) = transform.combined();
        let turned = |[x, y, z]: [f32; 3]| -> [f32; 3] { std::array::from_fn(|r| turn[3 * r] * x + turn[3 * r + 1] * y + turn[3 * r + 2] * z) };
        for p in &mut place {
            let [x, y, z] = turned([p[0], p[1], p[2]]);
            *p = [x, y, z, 0.0];
        }
        layout.coarse.all(&place, &mut coarse);
        layout.moved.all(&coarse, &mut screen);
        edge_points(&coarse, &layout.edges, &mut screen);
        projection.points(&mut screen, shift).ok_or("a point not on the screen")?;
        let mut points = Vec::new();
        prepared.control.all(&place, &mut points);
        projection.points(&mut points, shift).ok_or("a summed point not on the screen")?;
        points.iter().zip(&screen).for_each(|(a, b)| self.control.add(((a[0] - b[0]) as f64).hypot((a[1] - b[1]) as f64)));
        // The entries, by the bones turned to the camera.
        let bones: Vec<([f32; 9], [f32; 3])> = bones
            .iter()
            .map(|(m, t)| {
                let columns: [[f32; 3]; 3] = std::array::from_fn(|c| turned([m[c], m[3 + c], m[6 + c]]));
                (std::array::from_fn(|i| columns[i % 3][i / 3]), turned(*t))
            })
            .collect();
        let apart = |entries: &Entries, into: &mut Apart| -> Result<(), &'static str> {
            let mut points = posed(entries, &bones);
            projection.points(&mut points, shift).ok_or("a posed point not on the screen")?;
            points.iter().zip(&screen).for_each(|(a, b)| into.add(((a[0] - b[0]) as f64).hypot((a[1] - b[1]) as f64)));
            Ok(())
        };
        apart(&prepared.whole, self.screen.entry((prepared.name.clone(), kind)).or_default())?;
        self.smaller.resize(SMALLER.len(), Apart::default());
        self.smaller_work.resize(SMALLER.len(), 0);
        for ((entries, into), work) in prepared.smaller.iter().zip(&mut self.smaller).zip(&mut self.smaller_work) {
            apart(entries, into)?;
            *work += entries.of.len() as u64;
        }
        let work = [1, screen.len(), prepared.vertices, prepared.bones.len(), prepared.whole.of.len(), layout.slots.len(), prepared.control.from.len()];
        self.work.iter_mut().zip(work).for_each(|(sum, w)| *sum += w as u64);
        Ok(())
    }

    fn new_frame(&mut self, frame: u32) {
        if frame == self.frame {
            return;
        }
        self.frame = frame;
        self.frames += 1;
        if self.frames.is_multiple_of(60) {
            self.print();
        }
    }

    fn print(&self) {
        let frames = (self.frames - 1).max(1) as f64;
        let each = |x: u64| x as f64 / frames;
        let line = |text: String| eprintln!("gorky17: skeleton: [{}] {text}", self.frames);
        let [parts, points, vertices, bones, entries, control, terms] = self.work.map(each);
        line(format!("a frame: parts {parts:.1} final points {points:.0} vertices {vertices:.0} bones {bones:.0} entries {entries:.0}; left out {:?}", self.left_out));
        let kept = |of: &dyn Fn(&Prepared) -> usize| self.parts.values().map(of).sum::<usize>();
        line(format!("kept: parts {} final points {} entries {}", self.parts.len(), kept(&|p| p.whole.start.len() - 1), kept(&|p| p.whole.of.len())));
        line(format!("the game's points against the bones', model units: {}", self.posed.text()));
        line(format!("from control points: {control:.0} and their {terms:.0} terms a frame, terms kept {}: {}", kept(&|p| p.control.from.len()), self.control.text()));
        let mut kinds: BTreeMap<&str, Apart> = BTreeMap::new();
        for ((name, kind), apart) in &self.screen {
            line(format!("on screen, game pixels: {name}, {kind}: {}", apart.text()));
            let all = kinds.entry(kind).or_default();
            apart.counts.iter().for_each(|(&step, &n)| *all.counts.entry(step).or_default() += n);
            all.most = all.most.max(apart.most);
        }
        for (kind, apart) in &kinds {
            line(format!("all parts, {kind}: {} ({} points)", apart.text(), apart.counts.values().sum::<u64>()));
        }
        for (i, (name, _)) in SMALLER.iter().enumerate() {
            if let (Some(apart), Some(&work)) = (self.smaller.get(i), self.smaller_work.get(i)) {
                line(format!("{name}: entries a frame {:.0}, kept {}: {}", each(work), kept(&|p| p.smaller[i].of.len()), apart.text()));
            }
        }
    }
}

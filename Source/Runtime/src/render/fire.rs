//! fire.rs: volumetric fire on a burning character, instead of the flat "Flame" sprite over it.
//!
//! **The original:** `character_status_draw` lays one animated picture of a blaze over the whole
//! character (flame.rs).
//!
//! **Here:** a small fire on what is uppermost of the body: the shoulders, the arms, a bent back, a
//! creature's head (not a person's: `HEADS`). It is a fluid in three dimensions, worked out on the
//! GPU (fire.metal, renderer/fire.rs): hot gas rises, draws the air in and curls, and glows as hot
//! soot does. This module says what burns:
//! - each burning body's faces are taken as the game draws them (`note_part`), in the world, all of
//!   them, also those turned from the camera;
//! - those that face up and have nothing of the body over them, and the arms (`burning_points`), feed
//!   the fire;
//! - the fire's box (`Fire::place`) stands in the world and follows the body in whole cells, so the
//!   fire trails behind who walks and stays where it is as the camera moves.
//!
//! The renderer draws the fire's picture with the scene's depth, so what stands before it hides it,
//! and it is laid over the scene where the game would draw its sprite (`draw`). A fire put out burns down in a
//! moment (`AFTER`) instead of vanishing. It glows for the ground mist too (`lights::glow`).
//!
//! Metal only, not in the original's look, and in battles only (the walk's world is flattened:
//! render/flame.rs); elsewhere the game's sprite is drawn. `--no-volumetric-fire` turns this off (the original).

use std::cell::RefCell;

use bridge::{Place, place};
use bridge::characters::Character;
use bridge::models::{DRAWN_PART, MESH_TRANSFORM, MeshFaces, ModelPart, PERSPECTIVE, PERSPECTIVE_SCALE, VIEW_TRANSFORM};
use bridge::renderer::{PROJECTION_HEIGHT, PROJECTION_WIDTH};

use crate::render::{blast_fire, fire_burst, flame_jet, ground_fire, plasma_jet, rocket_trail, smoke_cloud};
use crate::render::renderer::Mem;
use crate::render::shadows::map::{SCREEN_DEPTH, point_values, transform_values};

/// How finely the fires are worked out and drawn (`--fire-quality`): everything goes by the cells,
/// the finest wisps and the pictures' pixels too, so a lower level is the same fire in less detail.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Quality {
    Low,
    Medium,
    High,
}

impl Quality {
    pub fn parse(name: &str) -> Option<Quality> {
        match name {
            "low" => Some(Quality::Low),
            "medium" => Some(Quality::Medium),
            "high" => Some(Quality::High),
            _ => None,
        }
    }
    /// The box of a body's fire.
    pub fn grid(self) -> Grid {
        match self {
            Quality::Low => Grid { low: [32, 40, 32], tall: 28.75, pixel: 1.3, shape: Shape::Body },
            Quality::Medium => Grid { low: [40, 48, 40], tall: 36.0, pixel: 0.9, shape: Shape::Body },
            Quality::High => Grid { low: [48, 64, 48], tall: 46.0, pixel: 0.67, shape: Shape::Body },
        }
    }
    /// The burning ground's: ACROSS tiles each way, about half a body's height each.
    pub fn ground(self) -> Grid {
        match self {
            Quality::Low => Grid { low: [40, 16, 40], tall: 27.0, pixel: 1.3, shape: Shape::Ground },
            Quality::Medium => Grid { low: [48, 24, 48], tall: 32.0, pixel: 0.9, shape: Shape::Ground },
            Quality::High => Grid { low: [64, 32, 64], tall: 43.0, pixel: 0.67, shape: Shape::Ground },
        }
    }
    /// A flame thrower's: as wide each way as its flame is long, and room around it.
    pub fn jet(self) -> Grid {
        match self {
            Quality::Low => Grid { low: [48, 32, 48], tall: 27.0, pixel: 1.3, shape: Shape::Jet },
            Quality::Medium => Grid { low: [56, 40, 56], tall: 32.0, pixel: 0.9, shape: Shape::Jet },
            Quality::High => Grid { low: [72, 48, 72], tall: 41.0, pixel: 0.67, shape: Shape::Jet },
        }
    }
    /// The Medusa's jet of plasma: some 2.2 metres each way and 1.4 up, in cells fine enough for its narrow core.
    pub fn plasma(self) -> Grid {
        match self {
            Quality::Low => Grid { low: [48, 32, 48], tall: 40.0, pixel: 1.1, shape: Shape::Plasma },
            Quality::Medium => Grid { low: [56, 40, 56], tall: 47.0, pixel: 0.9, shape: Shape::Plasma },
            Quality::High => Grid { low: [72, 48, 72], tall: 60.0, pixel: 0.67, shape: Shape::Plasma },
        }
    }
    /// A Molotov's burst: some 4.6 metres each way and 5 up.
    pub fn burst(self) -> Grid {
        match self {
            Quality::Low => Grid { low: [40, 48, 40], tall: 16.0, pixel: 1.5, shape: Shape::Burst },
            Quality::Medium => Grid { low: [56, 64, 56], tall: 22.0, pixel: 1.2, shape: Shape::Burst },
            Quality::High => Grid { low: [64, 72, 64], tall: 25.0, pixel: 1.0, shape: Shape::Burst },
        }
    }
    /// An explosion's: some 5.6 metres each way and 6.4 up, room for its smoke.
    pub fn blast(self) -> Grid {
        match self {
            Quality::Low => Grid { low: [40, 48, 40], tall: 13.0, pixel: 1.5, shape: Shape::Blast },
            Quality::Medium => Grid { low: [56, 64, 56], tall: 18.0, pixel: 1.2, shape: Shape::Blast },
            Quality::High => Grid { low: [64, 72, 64], tall: 20.5, pixel: 1.0, shape: Shape::Blast },
        }
    }
    /// What an explosion leaves burning: some 3.6 metres each way (blast_fire.rs, `WIDE`) and 1.4 up.
    pub fn remains(self) -> Grid {
        match self {
            Quality::Low => Grid { low: [48, 24, 48], tall: 24.0, pixel: 1.3, shape: Shape::Remains },
            Quality::Medium => Grid { low: [64, 24, 64], tall: 32.0, pixel: 0.9, shape: Shape::Remains },
            Quality::High => Grid { low: [80, 32, 80], tall: 40.0, pixel: 0.67, shape: Shape::Remains },
        }
    }
    /// A rocket's trail: along its way, some 9.6 metres, 2.4 up and 1.8 to 2.4 wide; larger cells for a longer way (rocket_trail.rs, `box_for`).
    pub fn trail(self) -> Grid {
        match self {
            Quality::Low => Grid { low: [96, 24, 24], tall: 18.0, pixel: 1.5, shape: Shape::Trail },
            Quality::Medium => Grid { low: [128, 32, 24], tall: 24.0, pixel: 1.2, shape: Shape::Trail },
            Quality::High => Grid { low: [160, 40, 32], tall: 30.0, pixel: 1.0, shape: Shape::Trail },
        }
    }
    /// A cloud of cold smoke: a grenade's some 4.8 metres each way and up, a shot's as many cells in a smaller box (smoke_cloud.rs, `What::scale`).
    pub fn cloud(self) -> Grid {
        match self {
            Quality::Low => Grid { low: [32, 32, 32], tall: 12.0, pixel: 1.5, shape: Shape::Cloud },
            Quality::Medium => Grid { low: [48, 48, 48], tall: 18.0, pixel: 1.2, shape: Shape::Cloud },
            Quality::High => Grid { low: [64, 64, 64], tall: 24.0, pixel: 1.0, shape: Shape::Cloud },
        }
    }
}

/// The kinds of fire (fire.metal).
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Shape {
    Body,
    /// The burning ground, a floor that repeats (`FIRE_GROUND`).
    Ground,
    /// A flame thrower's (`FIRE_JET`).
    Jet,
    /// The Medusa's plasma: a jet that only glows (`FIRE_PLASMA` too).
    Plasma,
    /// Where a Molotov breaks (`FIRE_BURST`).
    Burst,
    /// An explosion's: a burst that leaves smoke (`FIRE_SMOKE` too).
    Blast,
    /// What an explosion leaves burning: a burst of patches that lie on the ground (`FIRE_REMAINS` too).
    Remains,
    /// A rocket's flame and the smoke it leaves along its way: a burst fed from the nozzle (`FIRE_SMOKE` and `FIRE_TRAIL` too).
    Trail,
    /// Smoke without fire, of a grenade, a shot or the guided missile: a burst of it (`FIRE_SMOKE` and `FIRE_COLD` too).
    Cloud,
}

/// A level's box.
#[derive(Clone, Copy, Debug)]
pub struct Grid {
    /// Its cells for the flow: across, up, away (fire.metal, `FIRE_LOW`): multiples of 8, so that
    /// the gas's tiles and the grid half as fine come out even.
    pub low: [usize; 3],
    /// The flow's cells in a body's height (or two thirds of its length, if that is more: `size_of`).
    pub tall: f32,
    /// How many of the game's pixels one of a fire's picture is wide, before it is scaled up.
    pub pixel: f32,
    pub shape: Shape,
}

impl Grid {
    /// The cells for the gas.
    pub fn fine(self) -> [usize; 3] {
        self.low.map(|n| 2 * n)
    }
    /// How fine it is next to the finest, and the looks in each stride (fire.metal, `FIRE_DETAIL`, `FIRE_LOOKS`).
    pub fn detail(self) -> (f32, i32) {
        // (Finer wisps than these make the low fire on the ground grainy. A burst's cells are so large that
        // wisps of their size would look like wool.)
        let finer = if matches!(self.shape, Shape::Burst | Shape::Blast | Shape::Trail | Shape::Cloud) { 1.25 } else { 1.0 };
        ((finer * self.tall / 46.0).min(if self.shape == Shape::Ground { 0.7 } else { 1.0 }), if self.pixel > 0.7 { 2 } else { 1 })
    }
}
/// The lights a fire gives (fire.metal, `FIRE_LIGHTS`) and the noise's texels a side.
pub const LIGHTS: usize = 12;
pub const NOISE: usize = 32;

/// The fluid's step in seconds, and the most of them a frame.
pub const STEP: f32 = 1.0 / 60.0;
const MOST_STEPS: u32 = 3;
/// How tall a body is taken to be, in metres: the flames are as large on every body as on a man.
pub const METRES_TALL: f32 = 1.8;
/// How long a fire is followed after its body stopped burning, in seconds.
const AFTER: f64 = 1.6;
/// How long the fire on a dead body takes to burn down once the body fades out (which takes some
/// three seconds), in seconds.
const FADES: f32 = 2.6;
/// How long it takes to catch, in seconds.
const CATCHES: f32 = 0.4;
/// The steps of a fire that already burned as its body came into view, in its first frame: it is not
/// seen catching again.
const WARM_STEPS: u32 = 14;
/// The most fires at once; the others keep the game's sprite.
const MOST: usize = 9;
/// More hits and smoke trails than a location ever holds (`pass`).
const MOST_BENEATH: usize = 10_000;
/// The most points of a body that feed its fire.
const MOST_POINTS: usize = 4000;
/// The people's models and the bones of their heads, with what they wear on them (Fire.md, "What burns"):
/// a head on fire would be a death, not a wound. The creatures' heads burn as the rest of them.
const HEADS: [(&[u8], &[u32]); 13] = [
    (b"Sulivan", &[15]),
    (b"owicz", &[15]),
    (b"Trantin", &[15, 16]),
    (b"Kozov", &[15]),
    (b"slavsky", &[15]),
    (b"bt", &[15]),
    (b"cpt", &[15]),
    (b"nato", &[15]),
    (b"specnaz", &[15]),
    (b"lamar", &[15]),
    (b"hutchens", &[24]),
    (b"mac_fadden", &[26]),
    (b"girl", &[18, 19, 20, 21, 22]),
];
/// The steepest face that burns, by its normal's part up: past upright, so arms that hang down burn too.
const STEEPEST: f32 = -0.2;
/// The strength of the fire's light on what is around it.
const LIGHT: f32 = 320.0;

pub type Vector = [f32; 3];

pub fn sub(a: Vector, b: Vector) -> Vector {
    std::array::from_fn(|k| a[k] - b[k])
}
pub fn cross(a: Vector, b: Vector) -> Vector {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
pub fn length(a: Vector) -> f32 {
    a.iter().map(|v| v * v).sum::<f32>().sqrt()
}
pub fn times(m: &[f32; 9], p: Vector) -> Vector {
    std::array::from_fn(|r| m[3 * r] * p[0] + m[3 * r + 1] * p[1] + m[3 * r + 2] * p[2])
}
fn smoothstep(from: f32, to: f32, v: f32) -> f32 {
    let t = ((v - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Which frames a fire's fluid takes a step in: 60 a second, whatever the frame rate. After a pause
/// of the picture it goes on from where it was, not faster.
pub struct Pace {
    /// The time not stepped yet, in seconds.
    left: f32,
}

impl Pace {
    /// `later`: half a step behind the others. On a screen with twice as many frames as steps they
    /// take turns.
    pub fn new(later: bool) -> Pace {
        Pace { left: if later { 0.5 * STEP } else { 0.0 } }
    }
    /// The steps due as `gone` seconds have passed.
    pub fn steps(&mut self, gone: f32) -> u32 {
        let due = self.left + gone;
        // A quarter of a step early rather than none in one frame and two in the next.
        let steps = ((due / STEP + 0.25) as u32).min(MOST_STEPS);
        self.left = (due - steps as f32 * STEP).min(STEP);
        steps
    }
}

/// A face of a burning body in the world (y up): its corners, and how far it faces up (the up
/// part of its normal, 1 straight up).
#[derive(Clone, Copy, Debug)]
struct Face {
    corners: [Vector; 3],
    up: f32,
    /// How much of it may burn: 0 on a person's head, 1 off it.
    burns: f32,
}

/// A character's fire.
struct Fire {
    who: Character,
    number: u64,
    /// The frame (`State::frame`) its flame was last asked for, and when.
    asked: u64,
    burned: f64,
    /// Whether its picture is this frame's.
    drawn: bool,
    /// Its body fades out (flame.rs, `fading`).
    fading: bool,
    /// How much of it burns, 0 to 1.
    strength: f32,
    pace: Pace,
    /// Its box was off the screen: its fluid rests, and starts anew as it comes into view.
    unseen: bool,
    /// The body's faces gathered since the last frame.
    faces: Vec<Face>,
    /// Those of the last frame with any.
    surface: Vec<Face>,
    /// The points that feed it, in the fine cells of the world, and how strongly.
    points: Vec<[f32; 4]>,
    /// The middle and radius of a person's head, in the world.
    head: Option<(Vector, f32)>,
    /// The flow's cell in the world's units, and the box's first corner in cells; none before the first frame.
    cell: f32,
    corner: Option<[i32; 3]>,
    /// The middle of what burns in the world, for its glow, and the body's size there.
    middle: Vector,
    size: f32,
}

#[derive(Default)]
struct State {
    fires: Vec<Fire>,
    frame: u64,
    numbers: u64,
    /// The last frame's time.
    last: Option<f64>,
    /// The frame of the last pass the renderer did.
    passed: Option<u64>,
    /// The fires to be laid over the scene once `after` is drawn, the last of what lies beneath them (`beneath_drawn`).
    over: Vec<u64>,
    after: Option<Place>,
    /// The frame each character's status was last drawn in: who came into view, and who only caught fire.
    seen: std::collections::HashMap<Character, u64>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

/// Whether the fires are drawn.
pub fn wanted() -> bool {
    crate::state().direct3d && !crate::render::original_look::drawing() && followed()
}

/// Whether what burns is noted: where the fires are drawn, and while the window shows the original's look, in which
/// they burn on unseen (`go_on`).
pub fn followed() -> bool {
    crate::state().volumetric_fire && crate::render::original_look::followed() && PERSPECTIVE.get()
}

/// A location was loaded (depth_calibration.rs).
pub fn new_location() {
    ground_fire::new_location();
    flame_jet::new_location();
    fire_burst::new_location();
    crate::render::embers::new_location();
    blast_fire::new_location();
    rocket_trail::new_location();
    smoke_cloud::new_location();
    plasma_jet::new_location();
    STATE.with_borrow_mut(|s| {
        s.fires.clear();
        s.seen.clear();
    });
}

/// For the hook on `draw_sprite` at the flame's call: the fire of `who` instead of the game's
/// sprite; false where the sprite is to be drawn.
pub fn draw(who: Character) -> bool {
    if !followed() {
        return false;
    }
    let now = crate::state().frame_time().as_secs_f64();
    let number = STATE.with_borrow_mut(|s| {
        // The renderer's pass comes earlier in each frame: without one there is no fire of ours.
        if s.passed != Some(s.frame) {
            return None;
        }
        let frame = s.frame;
        if let Some(fire) = s.fires.iter_mut().find(|f| f.who == who) {
            (fire.asked, fire.burned) = (frame, now);
            return Some(fire.number);
        }
        if s.fires.len() >= MOST {
            return None;
        }
        s.numbers += 1;
        let in_view = s.seen.get(&who).is_some_and(|&seen| seen + 2 >= frame);
        s.fires.push(Fire { who, number: s.numbers, asked: frame, burned: now, drawn: false, fading: false, strength: if in_view { 0.0 } else { 1.0 }, pace: Pace::new(s.numbers % 2 == 1), unseen: false, faces: Vec::new(), surface: Vec::new(), points: Vec::new(), head: None, cell: 0.0, corner: None, middle: [0.0; 3], size: 0.0 });
        Some(s.numbers)
    });
    number.is_some() && wanted()
}

/// After a character's status is drawn: its fire over the scene, also while it burns down.
pub fn status_drawn(who: Character) {
    if !followed() {
        return;
    }
    beneath_drawn(None);
    let number = STATE.with_borrow_mut(|s| {
        if s.seen.len() > 256 {
            s.seen.clear();
        }
        s.seen.insert(who, s.frame);
        s.fires.iter().find(|f| f.who == who && f.drawn).map(|f| f.number)
    });
    if !wanted() {
        return;
    }
    let state = crate::state();
    if let (Some(number), Some((target, depth))) = (number, state.ddraw.target_and_depth()) {
        if let Some(m) = state.ddraw.metal.as_mut() {
            m.fire_over(target, depth, number);
        }
    }
}

/// After a hit's blood or a rocket's trail was drawn, or (`None`) by when all of them must have been: the fires that waited for the last.
pub fn beneath_drawn(object: Option<Place>) {
    let over = STATE.with_borrow_mut(|s| if object.is_none() || s.after == object { std::mem::take(&mut s.over) } else { Vec::new() });
    if over.is_empty() {
        return;
    }
    let state = crate::state();
    if let (Some((target, depth)), Some(m)) = (state.ddraw.target_and_depth(), state.ddraw.metal.as_mut()) {
        over.into_iter().for_each(|n| m.fire_over(target, depth, n));
    }
}

/// The bones of a person's head; none for a creature.
fn head_of(who: Character) -> &'static [u32] {
    let Some(model) = who.model().get_checked() else { return &[] };
    HEADS.iter().find(|(name, _)| model.name().eq_ignore_ascii_case(name)).map_or(&[], |(_, bones)| bones)
}

/// Whether it is a person, not a creature.
pub fn is_person(who: Character) -> bool {
    !head_of(who).is_empty()
}

/// How far the bones of a `head` move a point of `part`, 0 to 1.
fn head_share(part: ModelPart, point: u32, head: &[u32]) -> f32 {
    let (Some(ranges), Some(weights)) = (part.ranges().get_checked(), part.weights().get_checked()) else { return 0.0 };
    let range = ranges.range(point);
    (range.first().get()..range.end().get()).map(|i| weights.weight(i as u32)).filter(|w| head.contains(&w.bone().get())).map(|w| w.share().get()).sum()
}

/// From the hook on the mesh faces routines (hooks.rs), after scenery_light.rs has noted the part:
/// the faces of a burning body, all of them, put in the world.
pub fn note_part(faces: Option<MeshFaces>, count: i32) {
    if !followed() || !(1..=100_000).contains(&count) || STATE.with_borrow(|s| s.fires.is_empty()) {
        return;
    }
    let (Some(who), Some(faces)) = (crate::render::scenery_light::body_part(), faces) else { return };
    STATE.with_borrow_mut(|s| {
        let Some(fire) = s.fires.iter_mut().find(|f| f.who == who) else { return };
        // A body fading out is drawn with its status, after the others.
        fire.fading |= crate::render::flame::drawing_status(who);
        let (matrix, translation) = transform_values(MESH_TRANSFORM);
        let head = head_of(who);
        let part = DRAWN_PART.get_checked().filter(|_| !head.is_empty());
        for i in 0..count as u32 {
            let face = faces.face(i);
            let mut corners = [[0.0; 3]; 3];
            let mut burns = 1.0f32;
            for (k, corner) in corners.iter_mut().enumerate() {
                let Some((vertex, at)) = face.vertex(k as u32).get_checked().and_then(|v| Some((v, v.position().get_checked()?))) else { return };
                if let Some(part) = part {
                    burns = burns.min(1.0 - head_share(part, vertex.position_index().get(), head));
                }
                let p = times(&matrix, point_values(at));
                *corner = std::array::from_fn(|r| p[r] + translation[r]);
            }
            // The game draws a face when its plane gives at most 0 at the eye: its normal points in.
            let n = times(&matrix, point_values(face.normal()));
            let long = length(n);
            if long > 1e-9 && corners.iter().flatten().all(|v| v.is_finite()) {
                fire.faces.push(Face { corners, up: -n[1] / long, burns: burns.max(0.0) });
            }
        }
    });
}

/// The least and the greatest corner of `faces`.
fn bounds(faces: &[Face]) -> [Vector; 2] {
    let corners = || faces.iter().flat_map(|f| f.corners);
    [corners().fold([f32::MAX; 3], |a, p| std::array::from_fn(|k| a[k].min(p[k]))), corners().fold([f32::MIN; 3], |a, p| std::array::from_fn(|k| a[k].max(p[k])))]
}

/// A body's size by its bounds: its height, or two thirds of its length for one on all fours.
fn size_of([low, high]: [Vector; 2]) -> f32 {
    let wide = (high[0] - low[0]).max(high[2] - low[2]);
    (high[1] - low[1]).max(wide / 1.5)
}

/// The middle of the surface of `faces`.
fn middle_of(faces: &mut dyn Iterator<Item = &Face>) -> Option<Vector> {
    let (sum, all) = faces.fold(([0.0f32; 3], 0.0f32), |(sum, all), f| {
        let area = length(cross(sub(f.corners[1], f.corners[0]), sub(f.corners[2], f.corners[0])));
        (std::array::from_fn(|k| sum[k] + area * f.corners.iter().map(|c| c[k]).sum::<f32>() / 3.0), all + area)
    });
    (all > 0.0).then(|| sum.map(|v| v / all))
}

/// The middle and radius of a person's head, what of `faces` does not burn; none for a creature.
fn head_ball(faces: &[Face]) -> Option<(Vector, f32)> {
    let head = || faces.iter().filter(|f| f.burns < 0.5);
    let middle = middle_of(&mut head())?;
    let radius = head().flat_map(|f| f.corners).map(|p| length(sub(p, middle))).fold(0.0, f32::max);
    (radius > 0.0).then_some((middle, radius))
}

/// Gives `each` points spread evenly over a face, about one for each `apart`².
fn spread(f: &Face, apart: f32, mut each: impl FnMut(Vector)) {
    let [a, b, c] = f.corners;
    let (ab, ac) = (sub(b, a), sub(c, a));
    let area = 0.5 * length(cross(ab, ac));
    let n = ((area / (apart * apart)).ceil() as usize).clamp(1, 400);
    // The plastic number's sequence, folded into the triangle.
    let (mut s, mut t) = (0.5f32, 0.5f32);
    for _ in 0..n {
        let (u, v) = if s + t > 1.0 { (1.0 - s, 1.0 - t) } else { (s, t) };
        each([a[0] + u * ab[0] + v * ac[0], a[1] + u * ab[1] + v * ac[1], a[2] + u * ab[2] + v * ac[2]]);
        s += 0.754_877_7;
        t += 0.569_840_3;
        s -= (s >= 1.0) as u8 as f32;
        t -= (t >= 1.0) as u8 as f32;
    }
}

/// The points of a body that feed its fire (in `cell`s, w how strongly): over its faces that face
/// up, with nothing of the body close over them, and down its arms: its outline's upper side, most at
/// the top, none at the feet and none on or beside a person's head.
fn burning_points(faces: &[Face], cell: f32) -> Vec<[f32; 4]> {
    if faces.is_empty() {
        return Vec::new();
    }
    let [low, high] = bounds(faces);
    let size = size_of([low, high]).max(1e-6);
    // The body's top over each square of the ground, a twentieth of its size.
    let square = size / 20.0;
    let across = |p: Vector| [((p[0] - low[0]) / square) as usize, ((p[2] - low[2]) / square) as usize];
    let columns = [((high[0] - low[0]) / square) as usize + 1, ((high[2] - low[2]) / square) as usize + 1];
    if columns[0] * columns[1] > 10_000 {
        return Vec::new();
    }
    let mut tops = vec![f32::MIN; columns[0] * columns[1]];
    let place = |p: Vector| {
        let [x, z] = across(p);
        z.min(columns[1] - 1) * columns[0] + x.min(columns[0] - 1)
    };
    for f in faces {
        // Twice as many as there are squares each way: none under the face is missed.
        spread(f, 0.5 * square, |p| {
            let i = place(p);
            tops[i] = tops[i].max(p[1]);
        });
    }
    let tall = (high[1] - low[1]).max(1e-6);
    // Who stands upright burns on the shoulders and arms, a body as long as it is high along its back.
    let upright = smoothstep(0.7, 1.7, tall / (high[0] - low[0]).max(high[2] - low[2]).max(1e-6));
    let (from, whole) = (0.12 + 0.24 * upright, 0.4 + 0.24 * upright);
    // The steep faces of an upright body burn out on its arms, not on its chest and back: by how far
    // they are from its middle.
    let away = |from: Vector, p: Vector| (p[0] - from[0]).hypot(p[2] - from[2]);
    let middle = middle_of(&mut faces.iter()).unwrap_or(low);
    // Beside a person's head hardly anything burns: the flames would go up its face.
    let head = head_ball(faces);
    let mut points = Vec::new();
    for f in faces.iter().filter(|f| f.up > STEEPEST) {
        let facing = smoothstep(STEEPEST, 0.4, f.up) * f.burns;
        // A hanging arm's steep side is under its own shoulder; a flat face under something is hidden.
        let steep = 1.0 - smoothstep(0.3, 0.7, f.up);
        let (near, under) = (0.05 + 0.13 * steep, 0.13 + 0.27 * steep);
        // Nothing of it burns below where the fire starts.
        if facing <= 0.02 || f.corners.iter().all(|p| p[1] - low[1] < from * tall) {
            continue;
        }
        spread(f, 0.9 * cell, |p| {
            let open = 1.0 - smoothstep(near, under, (tops[place(p)] - p[1]) / size);
            // The very top less than what is just below it: the flames of the rest meet there.
            let up = (p[1] - low[1]) / tall;
            let high_up = smoothstep(from, whole, up) * (1.0 - 0.3 * smoothstep(0.85, 0.97, up));
            let arm = 1.0 - upright * steep * (1.0 - smoothstep(0.09, 0.15, away(middle, p) / size));
            let beside = head.map_or(1.0, |(head, size)| smoothstep(0.9, 1.4, away(head, p) / size));
            let strength = facing * open * high_up * arm * beside;
            if strength > 0.02 {
                points.push([p[0] / cell, p[1] / cell, p[2] / cell, strength]);
            }
        });
    }
    // Too many: evenly fewer.
    let every = points.len().div_ceil(MOST_POINTS).max(1);
    points.into_iter().step_by(every).collect()
}

/// Where a box's corner stands, by where it is `wanted` and where it stood (cells): it stays through a
/// sway, and moves on by whole cells.
pub fn follow(before: Option<[i32; 3]>, wanted: Vector) -> [i32; 3] {
    std::array::from_fn(|k| match before {
        Some(b) if (wanted[k] - b[k] as f32).abs() < 2.5 => b[k],
        _ => wanted[k].round() as i32,
    })
}

impl Fire {
    /// Where its box stands by the frame's faces: how far it moved, in cells.
    fn place(&mut self, grid: Grid) -> [i32; 3] {
        let faces = std::mem::take(&mut self.faces);
        if faces.is_empty() {
            return [0; 3];
        }
        let [low, high] = bounds(&faces);
        if self.corner.is_none() {
            self.size = size_of([low, high]);
            self.cell = (self.size / grid.tall).max(1e-6);
        }
        self.surface = faces;
        let cell = self.cell;
        self.middle = [0.5 * (low[0] + high[0]), high[1], 0.5 * (low[2] + high[2])];
        // Half the body's height of room over it, the rest of the box around and under its top.
        let wanted = [
            self.middle[0] / cell - 0.5 * grid.low[0] as f32,
            high[1] / cell + 0.46 * grid.tall - grid.low[1] as f32,
            self.middle[2] / cell - 0.5 * grid.low[2] as f32,
        ];
        let before = self.corner;
        let corner = follow(before, wanted);
        self.corner = Some(corner);
        before.map_or([0; 3], |b| std::array::from_fn(|k| corner[k] - b[k]))
    }
}

/// The camera: the world to the camera's space, back, and the projection.
pub struct Ways {
    matrix: [f32; 9],
    translation: Vector,
    back: [f32; 9],
    scale: f32,
    size: [f32; 2],
    /// Without perspective (one battle's camera): what is far is seen as large as what is near.
    flat: bool,
    /// How far beside the screen counts as on it (`Burn::reach`; game pixels).
    beside: f32,
}

impl Ways {
    pub fn now() -> Option<Ways> {
        let (matrix, translation) = transform_values(VIEW_TRANSFORM);
        let flat = !PERSPECTIVE.get();
        let scale = if flat { 1.0 } else { PERSPECTIVE_SCALE.get() };
        let ways = Ways::new(matrix, translation, scale, [PROJECTION_WIDTH.get() as f32, PROJECTION_HEIGHT.get() as f32])?;
        Some(Ways { flat, ..ways })
    }

    pub fn flat(&self) -> bool {
        self.flat
    }

    fn new(matrix: [f32; 9], translation: Vector, scale: f32, size: [f32; 2]) -> Option<Ways> {
        let row = |r: usize| [matrix[3 * r], matrix[3 * r + 1], matrix[3 * r + 2]];
        let (a, b, c) = (row(0), row(1), row(2));
        let columns = [cross(b, c), cross(c, a), cross(a, b)];
        let whole: f32 = (0..3).map(|k| a[k] * columns[0][k]).sum();
        if !(whole.abs() > 1e-12) || !(scale.abs() > 1e-6) {
            return None;
        }
        Some(Ways { matrix, translation, back: std::array::from_fn(|i| columns[i % 3][i / 3] / whole), scale: scale * SCREEN_DEPTH, size, flat: false, beside: 0.0 })
    }

    /// Where a point of the world is on screen (game pixels) and its depth there; none behind the camera.
    pub fn screen(&self, p: Vector) -> Option<[f32; 3]> {
        let c = times(&self.matrix, p);
        let c: Vector = std::array::from_fn(|k| c[k] + self.translation[k]);
        if !(c[2] < -1e-4) && !self.flat {
            return None;
        }
        let [x, y] = [c[0], c[1]].map(|v| v * self.scale / if self.flat { 1.0 } else { c[2] });
        Some([(x + 1.0) * 0.5 * self.size[0], (1.0 - y) * 0.5 * self.size[1], -c[2] * SCREEN_DEPTH])
    }

    /// The place in the world of a point on screen (game pixels) at a depth there.
    pub fn at(&self, [x, y, depth]: [f32; 3]) -> Vector {
        let far = -depth / SCREEN_DEPTH;
        let across = if self.flat { 1.0 } else { far } / self.scale;
        self.world([(2.0 * x / self.size[0] - 1.0) * across, (1.0 - 2.0 * y / self.size[1]) * across, far])
    }

    /// How long `l` of the world is along each of the camera's axes (a battle's camera stretches them unlike).
    pub fn sides(&self, l: f32) -> Vector {
        std::array::from_fn(|r| l * length([self.matrix[3 * r], self.matrix[3 * r + 1], self.matrix[3 * r + 2]]))
    }

    /// A way of the world in the camera's space.
    pub fn turned(&self, way: Vector) -> Vector {
        times(&self.matrix, way)
    }

    /// A place of the world in the camera's space.
    pub fn placed(&self, p: Vector) -> Vector {
        let c = times(&self.matrix, p);
        std::array::from_fn(|k| c[k] + self.translation[k])
    }

    /// A way of the camera's space in the world.
    pub fn world_way(&self, way: Vector) -> Vector {
        times(&self.back, way)
    }

    /// A place of the camera's space in the world.
    pub fn world(&self, place: Vector) -> Vector {
        times(&self.back, sub(place, self.translation))
    }

    /// What a game pixel right, one down and one of depth are in the camera's space, each along its own axis; the first
    /// two at depth 1 with perspective (as many times that as the depth is).
    pub fn pixel(&self) -> Vector {
        let far = if self.flat { 1.0 } else { -1.0 / SCREEN_DEPTH } / self.scale;
        [2.0 / self.size[0] * far, -2.0 / self.size[1] * far, -1.0 / SCREEN_DEPTH]
    }

    /// The projection's size (game pixels).
    pub fn size(&self) -> [f32; 2] {
        self.size
    }

    /// The camera as seen from `frame`, in its cells: where it is, and what to go for each of the camera's depths
    /// through a point of the screen (x, y from -1 to 1): x times the second, y times the third and the fourth.
    /// Without perspective (`flat`) the way is the fourth alone, and starts at the first with x times the second and
    /// y times the third.
    pub fn through(&self, frame: &Frame) -> [Vector; 4] {
        let cells = |v: Vector| frame.cells(times(&self.back, v));
        // (The camera looks down its own -z, where x and y are divided by z.)
        let side = if self.flat { 1.0 } else { -1.0 } / self.scale;
        [
            frame.cells(sub(times(&self.back, self.translation.map(|v| -v)), frame.corner)),
            cells([side, 0.0, 0.0]),
            cells([0.0, side, 0.0]),
            cells([0.0, 0.0, -1.0]),
        ]
    }

    /// How long `l` of the world is at a point of it: across the screen (game pixels), and in depth.
    pub fn length(&self, p: Vector, l: f32) -> (f32, f32) {
        let row = |r: usize| length([self.matrix[3 * r], self.matrix[3 * r + 1], self.matrix[3 * r + 2]]);
        let deep = if self.flat { 1.0 } else { times(&self.matrix, p)[2] + self.translation[2] };
        (l * row(0) * (self.scale / deep).abs() * 0.5 * self.size[0], l * row(2) * SCREEN_DEPTH)
    }
}

/// The most puffs of a flame thrower's flame, or gobs of a burst's fuel (fire.metal, `FIRE_PUFFS`).
pub const PUFFS: usize = 32;

/// A puff of a flame thrower's flame, or a gob of a burst's fuel (fire.metal, `FirePuff`).
#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(C)]
pub struct Puff {
    /// Its middle, and w how wide it is by now.
    pub at: [f32; 4],
    /// Where it flies (cells a second); w: the share of its life that is over, or how hard a gob burns.
    pub way: [f32; 4],
}

/// What feeds a fire.
pub enum Fuel {
    /// A burning body.
    Body {
        /// In the fine cells, from the box's corner; w how strongly each burns.
        points: Vec<[f32; 4]>,
        /// The middle of a person's head from the box's corner, and its radius; 0 for none.
        head: [f32; 4],
    },
    /// The ground: how strongly each tile of the battle's grid burns (0 to 255), row by row.
    Ground(Box<[u8; ground_fire::TILES]>),
    /// A flame thrower's: the puffs of its flame from the muzzle on, in the flow's cells from the box's corner,
    /// how long each flies (seconds), and the muzzle.
    Jet { puffs: Vec<Puff>, life: f32, muzzle: Vector },
    /// The Medusa's: the same with her mouth, and the way out of it (a length of 1).
    Plasma { puffs: Vec<Puff>, life: f32, mouth: Vector, toward: Vector },
    /// A burst's: its gobs of fuel, in the same cells, where on the ground it is, how much the gas still swells (1 at first), and
    /// its pool's radius and how much of that has dried up.
    Burst { puffs: Vec<Puff>, middle: Vector, swells: f32, pool: [f32; 2] },
    /// A rocket's: the gas its nozzle shot out since the last step, in the same cells, and where the nozzle is, w how strong the light of its flame.
    Trail { puffs: Vec<Puff>, flame: [f32; 4] },
    /// Cold smoke: the puffs that give it off, in the same cells, where it comes from, and its colour.
    Cloud { puffs: Vec<Puff>, middle: Vector, colour: Vector },
}

impl Fuel {
    /// The shader's `Fire::head`: a person's head, a flame thrower's muzzle, a burst's middle and its swelling, or a rocket's flame and its light.
    pub fn place(&self) -> [f32; 4] {
        match self {
            Fuel::Body { head, .. } => *head,
            Fuel::Ground(_) => [0.0; 4],
            Fuel::Plasma { mouth: muzzle, .. } | Fuel::Jet { muzzle, .. } => [muzzle[0], muzzle[1], muzzle[2], 0.0],
            Fuel::Burst { middle, swells, .. } => [middle[0], middle[1], middle[2], *swells],
            Fuel::Trail { flame, .. } => *flame,
            Fuel::Cloud { middle, .. } => [middle[0], middle[1], middle[2], 0.0],
        }
    }
    /// The shader's `Fire::colour`: cold smoke's, or the way of a jet of plasma.
    pub fn colour(&self) -> [f32; 4] {
        match self {
            Fuel::Cloud { colour: [r, g, b], .. } | Fuel::Plasma { toward: [r, g, b], .. } => [*r, *g, *b, 0.0],
            _ => [1.0, 1.0, 1.0, 0.0],
        }
    }
}

/// Where a fire's cells lie in the world: the point they are counted from, and a cell's three sides.
#[derive(Clone, Copy, Debug)]
pub struct Frame {
    pub corner: Vector,
    pub sides: [Vector; 3],
}

impl Frame {
    /// A place in cells in the world.
    pub fn world(&self, p: Vector) -> Vector {
        std::array::from_fn(|k| self.corner[k] + (0..3).map(|i| p[i] * self.sides[i][k]).sum::<f32>())
    }
    /// A way in the world in cells (the sides need not be square to each other).
    pub fn cells(&self, way: Vector) -> Vector {
        let [a, b, c] = self.sides;
        let over = |across: Vector, side: Vector| {
            let along = |v: Vector| (0..3).map(|k| across[k] * v[k]).sum::<f32>();
            along(way) / along(side)
        };
        [over(cross(b, c), a), over(cross(c, a), b), over(cross(a, b), c)]
    }
}

/// A fire for the renderer (`Renderer::fire_pass`): its box and what feeds it, lengths in the
/// flow's cells.
pub struct Burn {
    /// A body's from 1 on; the ground's is `ground_fire::NUMBER`, a flame thrower's from `flame_jet::NUMBER` on, a burst's from `fire_burst::NUMBER` on, what it leaves from `blast_fire::NUMBER` on, a rocket's trail from `rocket_trail::NUMBER` on, a cloud of smoke from `smoke_cloud::NUMBER` on, a jet of plasma from `plasma_jet::NUMBER` on.
    pub number: u64,
    pub grid: Grid,
    pub new: bool,
    pub steps: u32,
    pub step: f32,
    /// The cells in a metre.
    pub metre: f32,
    pub time: f32,
    pub seed: f32,
    pub strength: f32,
    /// The box's first corner in the world, for what is fixed there, and how far it moved since the last frame.
    pub origin: Vector,
    pub shift: [i32; 3],
    pub fuel: Fuel,
    pub frame: Frame,
    /// The corners of what is seen of it: the whole box, or where the ground burns.
    pub seen: [Vector; 2],
}

impl Burn {
    /// The rectangle on screen its fire and light can reach (game pixels), if any of it is in front of the camera.
    pub fn reach(&self, ways: &Ways) -> Option<[f32; 4]> {
        let rect = self.corners(ways)?.iter().fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |r, [x, y]| [r[0].min(*x), r[1].min(*y), r[2].max(*x), r[3].max(*y)]);
        (rect[2] > -ways.beside && rect[3] > 0.0 && rect[0] < ways.size[0] + ways.beside && rect[1] < ways.size[1]).then_some(rect)
    }

    /// Where the corners of the box its fire and light can reach are on screen (game pixels); none
    /// with one behind the camera.
    pub fn corners(&self, ways: &Ways) -> Option<[[f32; 2]; 8]> {
        let mut corners = [[0.0; 2]; 8];
        let [low, high] = self.seen;
        let ground = self.grid.shape == Shape::Ground;
        for (i, on_screen) in corners.iter_mut().enumerate() {
            let corner: Vector = std::array::from_fn(|k| {
                // The light goes further than the flames: by a fifth of a body's box, or over the tile beside.
                let beyond = match self.grid.shape {
                    Shape::Ground => ground_fire::BEYOND * self.grid.low[0] as f32 / ground_fire::ACROSS as f32,
                    Shape::Jet => flame_jet::BEYOND * self.metre,
                    Shape::Burst | Shape::Blast | Shape::Remains => fire_burst::BEYOND * self.metre,
                    Shape::Trail => rocket_trail::BEYOND * self.metre,
                    Shape::Cloud | Shape::Plasma => 0.0,
                    Shape::Body => 0.2 * self.grid.low[k] as f32,
                };
                match (i >> k & 1 == 0, k) {
                    (true, 1) => low[1] - if ground { 0.0 } else { 0.25 * self.grid.low[1] as f32 },
                    (false, 1) => high[1],
                    (true, _) => low[k] - beyond,
                    (false, _) => high[k] + beyond,
                }
            });
            let [x, y, _] = ways.screen(self.frame.world(corner))?;
            *on_screen = [x, y];
        }
        Some(corners)
    }

    /// The shader's `FireView`; `first`: its picture's first pixel in the twin.
    pub fn view(&self, ways: &Ways, first: [f32; 2]) -> [[f32; 4]; 7] {
        let [from, right, up, ahead] = ways.through(&self.frame);
        let with = |v: Vector, w: f32| [v[0], v[1], v[2], w];
        [
            with(from, self.metre),
            with(right, first[0]),
            with(up, first[1]),
            with(ahead, LIGHT),
            [ways.size[0], ways.size[1], SCREEN_DEPTH, self.time],
            with(self.seen[0], match self.grid.shape {
                Shape::Jet => flame_jet::BEYOND,
                Shape::Burst | Shape::Blast | Shape::Remains => fire_burst::BEYOND,
                Shape::Trail => rocket_trail::BEYOND,
                Shape::Cloud | Shape::Plasma => 0.0,
                Shape::Ground | Shape::Body => ground_fire::BEYOND,
            }),
            with(self.seen[1], 0.0),
        ]
    }
}

/// The outline around `points` with `room` on all sides, as the corners of a strip of triangles that fills it.
pub fn outline(points: &[[f32; 2]], room: f32) -> Vec<[f32; 2]> {
    let mut all: Vec<[f32; 2]> = points.iter().flat_map(|p| [[-1.0, -1.0], [1.0, -1.0], [-1.0, 1.0], [1.0, 1.0]].map(|r| [p[0] + r[0] * room, p[1] + r[1] * room])).collect();
    all.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    all.dedup();
    // Along one side of it, then back along the other, each time without the corners that lie inside.
    let side = |points: &mut dyn Iterator<Item = [f32; 2]>| {
        let mut kept: Vec<[f32; 2]> = Vec::new();
        for p in points {
            while let [.., a, b] = kept[..]
                && (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]) <= 0.0
            {
                kept.pop();
            }
            kept.push(p);
        }
        kept.pop();
        kept
    };
    let mut around = side(&mut all.iter().copied());
    around.extend(side(&mut all.iter().rev().copied()));
    // From one corner on, one from each side in turn.
    let n = around.len();
    (0..n).map(|i| around[if i % 2 == 0 { (n - i / 2) % n } else { i.div_ceil(2) }]).collect()
}

/// The frame's fires, after the 3D scene's bodies (render/shadows/penumbra.rs, `upload`): what burns
/// goes to the renderer, for `status_drawn`.
pub fn pass() {
    // (A second drawing of the moment is no frame: counted, the bodies' flames seemed not asked for and died down.)
    if crate::render::original_look::drawing() {
        return;
    }
    STATE.with_borrow_mut(|s| s.frame += 1);
    if !wanted() {
        return;
    }
    let (Some(ways), Some(target)) = (Ways::now(), crate::state().ddraw.target_and_depth()) else { return };
    burn_on(&ways, Some(target));
}

/// Before a frame in the original's look is drawn in the window (original_look.rs, `live_frame`): the fires burn
/// on without a picture, by what the frame before drew, so they are there as F1 goes back to the port's look.
pub fn go_on() {
    STATE.with_borrow_mut(|s| s.frame += 1);
    if !wanted() {
        return;
    }
    let Some(ways) = Ways::now() else { return };
    // What the port's wide frame shows beside the original's burns too.
    let beside = 0.5 * crate::game::widescreen::width().saturating_sub(crate::game::widescreen::NARROW) as f32;
    burn_on(&Ways { beside, ..ways }, None);
}

/// The window goes back to the port's look (original_look.rs, `switch`): the bodies are drawn again before the next pass.
pub fn look_returned() {
    STATE.with_borrow_mut(|s| s.fires.iter_mut().for_each(|f| f.faces.clear()));
}

/// The fires of a frame: their fluids moved on, and their pictures made for the `target` and its depths; without one
/// the fluids alone.
fn burn_on(ways: &Ways, target: Option<(Mem, Option<Mem>)>) {
    let state = crate::state();
    let grid = state.fire_quality.grid();
    let now = state.frame_time().as_secs_f64();
    let Some(m) = state.ddraw.metal.as_mut() else { return };
    STATE.with_borrow_mut(|s| {
        let gone = s.last.map_or(0.0, |last| (now - last).clamp(0.0, 0.25) as f32);
        s.last = Some(now);
        s.fires.retain(|f| now - f.burned < AFTER && now >= f.burned);
        let frame = s.frame;
        let mut burns = Vec::new();
        for f in &mut s.fires {
            f.drawn = false;
            let new = f.corner.is_none();
            let steps = f.pace.steps(gone);
            let steps = if new { steps.max(1) } else { steps };
            // The box moves only with a step, which takes the gas along.
            let shift = if steps > 0 { f.place(grid) } else { [0; 3] };
            f.faces.clear();
            let Some(corner) = f.corner else { continue };
            // Its flame is asked for in every frame it burns, after this pass.
            let burning = f.asked + 1 >= frame;
            f.strength = if f.fading { (f.strength - gone / FADES).max(0.0) } else if burning { (f.strength + gone / CATCHES).min(1.0) } else { (f.strength - gone / 0.25).max(0.0) };
            let far = (0..3).any(|k| shift[k].unsigned_abs() as usize > grid.low[k] / 2);
            let place = Frame { corner: corner.map(|v| v as f32 * f.cell), sides: std::array::from_fn(|k| std::array::from_fn(|i| if i == k { f.cell } else { 0.0 })) };
            let mut burn = Burn {
                number: f.number,
                grid,
                new: false,
                steps: 0,
                step: STEP,
                metre: f.size / METRES_TALL / f.cell,
                time: (now % 600.0) as f32,
                seed: (f.number % 7) as f32 * 4.37,
                strength: f.strength,
                origin: corner.map(|v| v as f32),
                shift: if far { [0; 3] } else { shift },
                fuel: Fuel::Body { points: Vec::new(), head: [0.0; 4] },
                frame: place,
                seen: [[0.0; 3], grid.low.map(|n| n as f32)],
            };
            // Off the screen the fluid rests.
            if burn.reach(ways).is_none() {
                f.unseen = true;
                continue;
            }
            let new = new || far || std::mem::take(&mut f.unseen);
            let steps = if new && f.strength >= 1.0 { WARM_STEPS } else if new { steps.max(1) } else { steps };
            // What burns is only asked for by a step.
            if steps > 0 {
                f.points = burning_points(&f.surface, 0.5 * f.cell);
                f.head = head_ball(&f.surface);
            }
            f.drawn = true;
            burn.fuel = Fuel::Body {
                points: f.points.iter().map(|p| [p[0] - 2.0 * corner[0] as f32, p[1] - 2.0 * corner[1] as f32, p[2] - 2.0 * corner[2] as f32, p[3]]).collect(),
                head: f.head.map_or([0.0; 4], |(p, radius)| {
                    let at: Vector = std::array::from_fn(|k| p[k] / f.cell - corner[k] as f32);
                    [at[0], at[1], at[2], radius / f.cell]
                }),
            };
            burns.push(Burn { new, steps, ..burn });
        }
        burns.extend(ground_fire::burn(now, gone, ways));
        // (Before the bursts: a rocket's explosion covers the end of its trail.)
        burns.extend(rocket_trail::burns(now, gone, ways));
        burns.extend(smoke_cloud::burns(now, gone, ways));
        burns.extend(flame_jet::burns(now, gone, ways));
        burns.extend(plasma_jet::burns(now, gone, ways));
        burns.extend(fire_burst::burns(now, gone, ways));
        burns.extend(blast_fire::burns(now, gone, ways));
        let done = match target {
            Some((target, _)) => m.fire_pass(target, &burns, ways),
            None => m.fire_steps(&burns),
        };
        s.passed = done.then_some(frame);
        if s.passed.is_none() {
            s.fires.iter_mut().for_each(|f| f.drawn = false);
        }
        ground_fire::passed(s.passed.is_some());
        flame_jet::passed(s.passed.is_some());
        fire_burst::passed(s.passed.is_some());
        rocket_trail::passed(s.passed.is_some());
        smoke_cloud::passed(s.passed.is_some());
        plasma_jet::passed(s.passed.is_some());
        // The ground's, the flame throwers' and the bursts' are laid over the scene at once, also while they burn down with
        // nothing left of the game's; the bodies' where their status is drawn. But the blood and the rockets'
        // trails, which the late pass draws first (blood.rs), lie under them.
        s.over = burns.iter().filter(|b| b.grid.shape != Shape::Body && s.passed.is_some() && target.is_some()).map(|b| b.number).collect();
        s.after = if state.original_blood || s.over.is_empty() { None } else { bridge::world::objects(MOST_BENEATH).take_while(|o| crate::game::motion::blood::beneath(*o)).last().map(place) };
        if let (None, Some((target, depth))) = (s.after, target) {
            s.over.drain(..).for_each(|n| m.fire_over(target, depth, n));
        }
        if state.log_fire {
            for b in &burns {
                let fed = match &b.fuel {
                    Fuel::Body { points, .. } => format!("{} points", points.len()),
                    Fuel::Plasma { puffs, .. } | Fuel::Jet { puffs, .. } | Fuel::Burst { puffs, .. } | Fuel::Trail { puffs, .. } | Fuel::Cloud { puffs, .. } => format!("{} puffs", puffs.len()),
                    Fuel::Ground(tiles) => format!("{} tiles", tiles.iter().filter(|t| **t > 0).count()),
                };
                eprintln!("gorky17: fire {}: {fed}, cell {:.6}, box at {:?} moved {:?}, {} steps, strength {:.2}, on screen {:.0?}{}", b.number, length(b.frame.sides[0]), b.origin, b.shift, b.steps, b.strength, b.reach(ways), if target.is_none() { ", unseen" } else { "" });
            }
        }
        for f in s.fires.iter().filter(|f| f.drawn && f.strength > 0.0) {
            // Its glow on the ground mist: about a quarter of the body wide, a little over its top.
            let at = |up: f32, right: f32| ways.screen([f.middle[0] + right * f.size, f.middle[1] + up * f.size, f.middle[2]]);
            if let (Some(a), Some(b)) = (at(0.0, 0.0), at(0.25, 0.0)) {
                let flicker = 0.85 + 0.15 * ((now * 11.0).sin() * (now * 6.3 + f.number as f64).cos()) as f32;
                crate::render::lights::glow([a[0], 0.5 * (a[1] + b[1])], a[2], (a[1] - b[1]).abs(), [1.0, 0.45, 0.13].map(|c| c * f.strength * flicker));
            }
        }
    });
}

/// The noise's texels (4 signed bytes each: three smooth random fields, and one twice as fine), level
/// by level: they repeat.
pub fn noise() -> Vec<u8> {
    let random = |x: usize, y: usize, z: usize, k: usize| {
        let mut h = (x as u32).wrapping_mul(0x9e37_79b1) ^ (y as u32).wrapping_mul(0x85eb_ca77) ^ (z as u32).wrapping_mul(0x27d4_eb2f) ^ (k as u32 + 1).wrapping_mul(0xc2b2_ae3d);
        h = (h ^ h >> 15).wrapping_mul(0x2c1b_3c6d);
        h = (h ^ h >> 12).wrapping_mul(0x297a_2d39);
        (h ^ h >> 15) as f32 / u32::MAX as f32 * 2.0 - 1.0
    };
    let ease = |t: f32| t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
    let mut bytes = Vec::with_capacity(4 * NOISE * NOISE * NOISE);
    for z in 0..NOISE {
        for y in 0..NOISE {
            for x in 0..NOISE {
                for k in 0..4 {
                    // A random value every four texels, in the last field every other one.
                    let every = if k < 3 { 4 } else { 2 };
                    let points = NOISE / every;
                    let (c, t) = ([x, y, z].map(|v| v / every), [x, y, z].map(|v| ease((v % every) as f32 / every as f32)));
                    let mut value = 0.0;
                    for i in 0..8usize {
                        let on = [i & 1, i >> 1 & 1, i >> 2];
                        let weight: f32 = (0..3).map(|a| if on[a] == 1 { t[a] } else { 1.0 - t[a] }).product();
                        value += weight * random((c[0] + on[0]) % points, (c[1] + on[1]) % points, (c[2] + on[2]) % points, k);
                    }
                    bytes.push((value * 127.0).round() as i8 as u8);
                }
            }
        }
    }
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A box's faces, wound any way: `up` is given.
    fn block(low: Vector, high: Vector) -> Vec<Face> {
        let p = |i: usize| -> Vector { std::array::from_fn(|k| if i >> k & 1 == 0 { low[k] } else { high[k] }) };
        // Corner numbers: bit 0 x, bit 1 y, bit 2 z.
        [([2, 3, 6, 7], 1.0), ([0, 1, 4, 5], -1.0), ([0, 1, 2, 3], 0.0), ([4, 5, 6, 7], 0.0), ([0, 2, 4, 6], 0.0), ([1, 3, 5, 7], 0.0)]
            .iter()
            .flat_map(|&([a, b, c, d], up)| [Face { corners: [p(a), p(b), p(c)], up, burns: 1.0 }, Face { corners: [p(b), p(c), p(d)], up, burns: 1.0 }])
            .collect()
    }

    #[test]
    fn only_the_uncovered_upper_side_burns() {
        // Legs and a torso, a wider pair of shoulders on it, and a foot that sticks out.
        let mut body = block([-0.2, 0.0, -0.1], [0.2, 1.4, 0.1]);
        body.extend(block([-0.3, 1.4, -0.15], [0.3, 1.6, 0.15]));
        body.extend(block([-0.2, 0.0, 0.1], [0.2, 0.1, 0.5]));
        let points = burning_points(&body, 0.02);
        assert!(points.len() > 100);
        assert!(points.iter().all(|p| p[1] * 0.02 > 0.95), "nothing far below the shoulders, nor the foot");
        assert!(points.iter().all(|p| (p[1] * 0.02 - 1.6).abs() < 1e-3 || (p[0] * 0.02).abs() > 0.15 || p[3] < 0.3), "the top, and the sides below it, the chest hardly");
        assert!(points.len() <= MOST_POINTS);
    }

    #[test]
    fn a_persons_head_does_not_burn_but_hanging_arms_do() {
        let mut body = block([-0.15, 0.0, -0.1], [0.15, 1.5, 0.1]);
        for x in [-0.35, 0.25] {
            body.extend(block([x, 0.8, -0.05], [x + 0.1, 1.45, 0.05]));
        }
        let creature = { let mut all = body.clone(); all.extend(block([-0.1, 1.5, -0.1], [0.1, 1.8, 0.1])); all };
        body.extend(block([-0.1, 1.5, -0.1], [0.1, 1.8, 0.1]).into_iter().map(|f| Face { burns: 0.0, ..f }));
        let height = |p: &[f32; 4]| p[1] * 0.02;
        assert!(burning_points(&creature, 0.02).iter().any(|p| height(p) > 1.7), "a creature's does");
        let points = burning_points(&body, 0.02);
        assert!(points.iter().all(|p| height(p) < 1.51), "nothing on the head");
        assert!(points.iter().any(|p| (p[0] * 0.02).abs() > 0.3 && height(p) < 1.3), "down the arm");
        assert!(points.iter().all(|p| (p[0] * 0.02).abs() > 0.2), "not the chest, nor beside the head");
    }

    #[test]
    fn a_body_on_all_fours_burns_along_its_back() {
        let points = burning_points(&block([-0.8, 0.3, -0.2], [0.8, 0.7, 0.2]), 0.02);
        let (least, most) = points.iter().fold((f32::MAX, f32::MIN), |(a, b), p| (a.min(p[0]), b.max(p[0])));
        assert!(least * 0.02 < -0.7 && most * 0.02 > 0.7);
    }

    #[test]
    fn the_view_looks_where_the_camera_projects() {
        // A camera turned and tilted, the world moved before it.
        let (s, c) = 0.5f32.sin_cos();
        let (u, v) = 0.3f32.sin_cos();
        let matrix = [v, 0.0, u, s * u, c, -s * v, -c * u, s, c * v];
        let ways = Ways::new(matrix, [0.1, -0.2, -3.0], -1.7, [640.0, 480.0]).unwrap();
        // Its cells turned about the way up, as the battle's grid may be.
        let (t, w) = 0.4f32.sin_cos();
        let frame = Frame { corner: [0.06, -0.16, 0.1], sides: [[0.02 * w, 0.0, 0.02 * t], [0.0, 0.02, 0.0], [-0.02 * t, 0.0, 0.02 * w]] };
        let burn = Burn { number: 1, grid: Quality::High.grid(), new: false, steps: 1, step: STEP, metre: 25.0, time: 0.0, seed: 0.0, strength: 1.0, origin: [3.0, -8.0, 5.0], shift: [0; 3], fuel: Fuel::Body { points: Vec::new(), head: [0.0; 4] }, frame, seen: [[0.0; 3], [48.0, 64.0, 48.0]] };
        let place = [0.3, 0.2, -0.4];
        let [x, y, depth] = ways.screen(place).unwrap();
        let view = burn.view(&ways, [0.0; 2]);
        let (nx, ny) = (2.0 * x / 640.0 - 1.0, 1.0 - 2.0 * y / 480.0);
        let found = burn.frame.world(std::array::from_fn(|k| view[0][k] + depth / SCREEN_DEPTH * (view[1][k] * nx + view[2][k] * ny + view[3][k])));
        for k in 0..3 {
            let found = found[k];
            assert!((found - place[k]).abs() < 1e-3, "{k}: {found} for {}", place[k]);
        }
    }

    #[test]
    fn an_outline_covers_its_points_once() {
        // The corners of a square, a point beside it and two inside.
        let points = [[0.0, 0.0], [10.0, 0.0], [0.0, 10.0], [10.0, 10.0], [15.0, 5.0], [5.0, 5.0], [3.0, 7.0]];
        let strip = outline(&points, 0.0);
        assert_eq!(strip.len(), 5);
        let area = |s: &[[f32; 2]]| s.windows(3).map(|t| 0.5 * ((t[1][0] - t[0][0]) * (t[2][1] - t[0][1]) - (t[1][1] - t[0][1]) * (t[2][0] - t[0][0])).abs()).sum::<f32>();
        assert_eq!(area(&strip), 125.0);
        assert_eq!(area(&outline(&points[..4], 1.0)), 144.0);
    }

    #[test]
    fn the_box_follows_in_whole_cells() {
        let first = follow(None, [10.3, -4.6, 0.0]);
        assert_eq!(first, [10, -5, 0]);
        assert_eq!(follow(Some(first), [12.0, -6.9, 0.4]), first);
        assert_eq!(follow(Some(first), [16.2, -4.6, 0.0]), [16, -5, 0]);
    }

    #[test]
    fn each_quality_has_whole_groups_and_tiles() {
        for quality in [Quality::Low, Quality::Medium, Quality::High] {
            let grid = quality.grid();
            // 8 x 8 x 4 cells of the flow's grid a group, and whole blocks of 2 on the half one.
            assert!((0..3).all(|k| grid.low[k] % [8, 8, 4][k] == 0 && grid.low[k] / 2 % 2 == 0), "{quality:?}: {:?}", grid.low);
            // A body has room for its flames above it and beside it.
            assert!(grid.low[1] as f32 > 1.3 * grid.tall && grid.low[0] as f32 > grid.tall, "{quality:?}");
            let ground = quality.ground();
            assert!((0..3).all(|k| ground.low[k] % 8 == 0) && ground.low[0] == ground.low[2], "{quality:?}: {:?}", ground.low);
        }
    }

    #[test]
    fn the_noise_repeats_without_a_seam() {
        let bytes = noise();
        let at = |x: usize, y: usize, z: usize| bytes[4 * ((z * NOISE + y) * NOISE + x)] as i8 as i32;
        let step = |a: i32, b: i32| (a - b).abs();
        let inside = (0..NOISE * NOISE).flat_map(|i| (1..NOISE).map(move |x| (x, i % NOISE, i / NOISE))).map(|(x, y, z)| step(at(x, y, z), at(x - 1, y, z))).max().unwrap();
        let seam = (0..NOISE * NOISE).map(|i| step(at(0, i % NOISE, i / NOISE), at(NOISE - 1, i % NOISE, i / NOISE))).max().unwrap();
        assert!(seam <= inside + 4, "{seam} {inside}");
    }
}

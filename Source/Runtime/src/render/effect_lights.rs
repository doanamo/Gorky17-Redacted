//! effect_lights.rs: the light of shots, blasts, beams, electricity and fire on the scenery and the
//! characters in a battle, and the shadows the characters throw in it. The original's effects glow, but
//! light nothing.
//!
//! **The lights** are those lights.rs gathers for the ground mist: whatever glows. The guns make none there: the
//! game draws only a puff of smoke at their muzzles. So each shot is given one of its own
//! here (`shot`, `muzzles`), before the gun in the shooter's hands, as strong as its blast is large.
//!
//! **The pass** (renderer/effect_lights.rs, effect_lights.metal) follows the shadow maps', whose way back from a
//! pixel to the camera's space it takes: every light within reach adds to what is seen there, by how far it is
//! and how the surface faces it. The two strongest lights throw shadows (`Slots`): each has a cube of depths
//! around it with this frame's casters in it, and the painted scenery blocks it by its depths. All is counted in metres (`Ways::sides`), as a battle's camera stretches its axes.
//!
//! The bodies also turn dark on the side away from a strong light near them, and have its rim (`shines`, model_light.metal).
//!
//! In battles only: a walk's world is flattened. `--no-effect-lights`, `--effect-light-strength`
//! (Runtime/Light.md, "Light from attacks and fire").

use std::cell::RefCell;

use bridge::program::{CURRENT_SCREEN, SCREEN_LOCATION};
use bridge::world::{WorldObject, objects};

use crate::render::fire::{METRES_TALL, Vector, Ways, length, sub};
use crate::render::fire_burst::{tall, world_of};
use crate::render::lights::{self, Flash, Light, MOST};
use crate::render::shadows::map::{Receivers, corners_of, inverse3, screen_to_camera, with_casters};
use crate::render::zoom::View;

/// The lights that throw shadows, each with a cube of its own (effect_lights.metal, `EFFECT_CUBES`).
pub const CUBES: usize = 2;
/// A muzzle's flash: its colour (linear), how strong a light one is whose blast in the mist reaches `RIFLE`, and
/// how long it stays whole, in seconds; then it eases out over `EASES_OUT` where it was, far longer than a real
/// flash, so that it and its shadows are seen. Between a burst's shots it fades as every light does, and flickers.
const POWDER: [f32; 3] = [1.0, 0.60, 0.26];
const RIFLE: f32 = 22.0;
const FLASH: f32 = 2.2;
const LASTS: f64 = 0.045;
const EASES_OUT: f64 = 0.55;
/// How far before the shooter's hands the flash is, in metres, but never past this share of the way to the
/// target: the light must stand free of both, or whom it is in throws no shadow.
const BARREL: f32 = 0.8;
const BARREL_SHARE: f32 = 0.45;
/// How high the hands are of a shooter whose model doesn't tell, in metres.
const HANDS: f32 = 1.2;
/// How far a light reaches: metres, and as many more for each 1 of its strength.
const REACH: [f32; 2] = [3.0, 2.2];
/// How far the light of a stun gun's current reaches, in metres: who stands beside the shocked one, not the battle.
const SHOCK_REACH: f32 = 3.4;
/// How far a shocked body, which takes none of its own light, goes from its middle: as many times its mean spread each way.
const BODY: f32 = 2.6;
/// How large what glows is, its radius in metres: a shot's flash, and anything else: this much, as much more for each 1 of its
/// strength, and no more than the last. The larger, the softer the shadows behind a body.
const SHOT_SIZE: f32 = 0.05;
const GLOW_SIZE: [f32; 3] = [0.06, 0.03, 0.14];
/// A caster is left out of a light's cube if the light is within this many times its mean width of its middle:
/// a burning body holds its light within it, and would put all around it in its shadow.
const WITHIN: f32 = 1.2;
/// The nearest and farthest a cube sees, in metres.
const SEES: [f32; 2] = [0.1, 14.0];
/// How soon the shadows of a light come up that was there before it got a cube, in seconds.
const EASES: f32 = 0.15;
/// A light keeps its cube until another is this many times as strong.
const KEEPS: f32 = 1.6;
/// Lights nearer than this to each other are the same one in the next frame, in metres.
const SAME: f32 = 0.8;
/// More objects than a location ever holds.
const MOST_OBJECTS: usize = 10_000;

/// A gun being fired.
struct Muzzle {
    who: WorldObject,
    /// The way of the shot over the battle's grid, in tiles.
    way: [f32; 2],
    strength: f32,
    reach: f32,
    /// When each of its shots goes off, the next one last.
    shots: Vec<f64>,
    /// Where the shot going off is, in the world.
    at: Option<Vector>,
}

/// A light in the camera's space, in metres.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Placed {
    at: Vector,
    colour: [f32; 3],
    reach: f32,
    shot: bool,
    body: Option<Body>,
}

/// A body as a ball stretched to its shape: what takes a way from its middle (metres) to one of length 1 at its
/// edge, squared: xx, yy, zz, xy, xz, yz.
type Body = [f32; 6];

impl Placed {
    fn strength(&self) -> f32 {
        self.colour.iter().copied().fold(0.0, f32::max)
    }

    /// The radius of what glows, in metres.
    fn size(&self) -> f32 {
        if self.shot { SHOT_SIZE } else { (GLOW_SIZE[0] + GLOW_SIZE[1] * self.strength()).min(GLOW_SIZE[2]) }
    }
}

/// A light as the bodies drawn in the next frame see it (model_light.rs): where in the world, its colour with its
/// strength, how far it reaches and what a metre is there, and whose body it is of.
#[derive(Clone, Copy, Debug)]
pub struct Shine {
    pub at: Vector,
    pub colour: [f32; 3],
    pub reach: f32,
    pub metre: f32,
    pub of: Option<WorldObject>,
}

/// Which lights have the cubes: each cube's light, and how much of its shadow shows.
#[derive(Clone, Copy, Default, Debug)]
struct Slots([Option<(Vector, f32)>; CUBES]);

impl Slots {
    /// The cubes for this frame's `lights`, strongest first, `gone` seconds after the last frame, in which `before`
    /// were lit: for each cube its light and how much of the shadow shows.
    fn next(&mut self, lights: &[Placed], before: &[Vector], gone: f32) -> [Option<(usize, f32)>; CUBES] {
        let near = |a: Vector, b: Vector| length(sub(a, b)) < SAME;
        let mut given = [None; CUBES];
        // Who has a cube keeps it, unless one that would get none is much stronger.
        let least = lights.get(CUBES - 1).map_or(0.0, Placed::strength) / KEEPS;
        for (slot, given) in self.0.iter().zip(&mut given) {
            if let Some((at, share)) = *slot {
                *given = lights.iter().position(|l| near(l.at, at) && (l.shot || l.strength() >= least)).map(|i| (i, (share + gone / EASES).min(1.0)));
            }
        }
        if given[0].is_some() && given[0].map(|g| g.0) == given[1].map(|g| g.0) {
            given[1] = None;
        }
        // A shot's shadows are there for a moment only: it has a cube while it lasts, whatever burns around it.
        let shot = lights.iter().position(|l| l.shot);
        if let Some(i) = shot.filter(|i| given.iter().flatten().all(|g| g.0 != *i)) {
            // (None first, then the weakest: the lights come strongest first.)
            let weakest = (0..CUBES).max_by_key(|&k| given[k].map_or(usize::MAX, |g| g.0)).unwrap_or(0);
            given[weakest] = Some((i, 1.0));
        }
        for k in 0..CUBES {
            if given[k].is_none() {
                let free = (0..lights.len()).find(|i| given.iter().flatten().all(|g| g.0 != *i));
                // A light that has just come up throws its shadow at once.
                given[k] = free.map(|i| (i, if before.iter().any(|b| near(*b, lights[i].at)) { 0.0 } else { 1.0 }));
            }
        }
        self.0 = given.map(|g| g.map(|(i, share)| (lights[i].at, share)));
        given
    }
}

#[derive(Default)]
struct State {
    muzzles: Vec<Muzzle>,
    slots: Slots,
    before: Vec<Vector>,
    last: Option<f64>,
}

thread_local! {
    static SHINES: RefCell<Vec<Shine>> = const { RefCell::new(Vec::new()) };
    static STATE: RefCell<State> = RefCell::new(State::default());
}

/// effect_lights.metal's `EffectLights`: the camera space's metres and how many lights there are; the way up and how
/// strong the light is; what the cubes see and how much of their shadows shows; how large their lights are; the lights' places and 1 over
/// their reach; their colours and their cubes (less than 0 for none); the bodies that take none of them (`Body`, all 0 for none), two
/// rows each.
pub type Params = [f32; 144];

/// What the pass draws.
pub struct Frame<'a> {
    pub params: Params,
    /// The casters' triangles in metres, each point with the cubes it is left out of (a bit each).
    pub casters: Vec<[f32; 4]>,
    pub receivers: &'a Receivers,
}

/// Whether the effects light what is around them here.
pub fn here() -> bool {
    let s = crate::state();
    s.effect_lights && s.effect_light_strength > 0.0 && s.direct3d && s.shadow_maps && CURRENT_SCREEN.get() == SCREEN_LOCATION
        && !crate::render::original_look::drawing() && !crate::render::enemy_pictures::recording()
        && crate::render::ground::now().is_some_and(|f| !f.ground.walk())
}

/// Hook on `attack_effect_start`: an attack of class `kind` (mist/attacks.rs) starts, from the attacker's tile to
/// the target's. A gun's muzzle flashes with each of its shots.
pub fn shot(kind: i32, attacker: Option<WorldObject>, from: (i32, i32), to: (i32, i32)) {
    let (Some((size, (count, every))), Some(who)) = (crate::render::mist::attacks::flash(kind), attacker) else { return };
    if !here() {
        return;
    }
    let now = crate::state().frame_time().as_secs_f64();
    STATE.with_borrow_mut(|s| {
        s.muzzles.retain(|m| m.who != who);
        s.muzzles.push(Muzzle {
            who,
            way: [(to.0 - from.0) as f32, (to.1 - from.1) as f32],
            // (A smaller gun's falls off less than its blast, or its shadows are hardly seen.)
            strength: FLASH * (size / RIFLE).powf(if size < RIFLE { 0.6 } else { 1.3 }),
            reach: 2.0 * size,
            shots: (0..count.max(1)).rev().map(|i| now + (i as f32 * every) as f64).collect(),
            at: None,
        });
    });
}

/// How much of a shot's light is left `gone` seconds after it went off, and whether that was all of it: the
/// `last` of a burst, or a single one, eases out.
fn fades(gone: f64, last: bool) -> (f32, bool) {
    let left = (1.0 - (gone - LASTS) / EASES_OUT).clamp(0.0, 1.0) as f32;
    match last {
        true => (left * left, left == 0.0),
        false => (1.0, gone >= LASTS),
    }
}

/// Where the flash of a gun is that goes off now, in the world (`metre` long there).
fn muzzle(m: &Muzzle, metre: f32) -> Option<Vector> {
    let who = m.who.as_character()?;
    let feet = || Some([who.x().get_checked()?.get(), who.y().get_checked()?.get(), who.z().get_checked()?.get()]);
    let over = |feet| {
        let [x, y, z] = world_of(feet);
        [x, y + HANDS * metre, z]
    };
    let hands = who.attachment_point(b"two_hands").map(world_of).or_else(|| feet().map(over))?;
    // A tile is half as long as a man is tall.
    let far = 0.5 * METRES_TALL * metre * m.way[0].hypot(m.way[1]);
    let before = (BARREL * metre).min(BARREL_SHARE * far);
    let toward = crate::render::smoke_cloud::over_grid(m.way);
    Some(std::array::from_fn(|k| hands[k] + before * toward[k]))
}

/// The muzzles that flash now, as lights of this frame (lights.rs, `pass`).
pub fn muzzles() {
    let now = crate::state().frame_time().as_secs_f64();
    STATE.with_borrow_mut(|s| {
        if s.muzzles.is_empty() {
            return;
        }
        let Some(ways) = Ways::now() else { return };
        let metre = tall() / METRES_TALL;
        s.muzzles.retain(|m| !m.shots.is_empty() && objects(MOST_OBJECTS).any(|o| o == m.who));
        for m in &mut s.muzzles {
            let Some(&next) = m.shots.last() else { continue };
            if now < next {
                continue;
            }
            let at = match m.at {
                Some(at) => at,
                None => {
                    let Some(at) = muzzle(m, metre) else {
                        m.shots.pop();
                        continue;
                    };
                    *m.at.insert(at)
                }
            };
            let (share, over) = fades(now - next, m.shots.len() == 1);
            // (Each shot has at least one frame, however long that is.)
            if over {
                m.shots.pop();
                m.at = None;
            }
            if let Some([x, y, z]) = ways.screen(at) {
                lights::flash(Flash { at: [x, y], z, colour: POWDER.map(|c| c * m.strength * share), reach: m.reach, shot: true, shocked: None });
            }
        }
    });
}

/// The casters each cube leaves out (a bit each), by object: those its light is within.
fn left_out(triangles: &[[f32; 3]], owners: &[Option<WorldObject>], metres: Vector, up: Vector, cubes: &[Option<Vector>; CUBES]) -> Vec<(Option<WorldObject>, u32)> {
    let mut out = Vec::new();
    let mut from = 0;
    while from < owners.len() {
        // (An object's faces come one after the other; a weapon's or a second part's are weighed for themselves.)
        let to = owners[from..].iter().position(|o| *o != owners[from]).map_or(owners.len(), |n| from + n);
        let points = || triangles[from..to].iter().map(|p| -> Vector { std::array::from_fn(|k| p[k] / metres[k]) });
        let n = (to - from) as f32;
        let middle = points().fold([0.0; 3], |m: Vector, p| std::array::from_fn(|k| m[k] + p[k] / n));
        let over = |v: Vector| (0..3).map(|k| v[k] * up[k]).sum::<f32>();
        let aside = |v: Vector| (length(v).powi(2) - over(v).powi(2)).max(0.0);
        let wide = (points().map(|p| aside(sub(p, middle))).sum::<f32>() / n).sqrt();
        let tall = points().map(|p| over(sub(p, middle)).abs()).fold(0.0, f32::max);
        let bits = cubes.iter().enumerate().fold(0, |bits, (k, light)| {
            let within = light.is_some_and(|l| aside(sub(l, middle)).sqrt() < WITHIN * wide && over(sub(l, middle)).abs() < tall + 0.2);
            bits | (within as u32) << k
        });
        out.push((owners[from], bits));
        from = to;
    }
    out
}

/// The shape of a body around `middle` by its `corners` (camera space).
fn body(corners: &[[f32; 3]], middle: Vector, metres: Vector) -> Option<Body> {
    let n = corners.len() as f32;
    let mut spread = [0.0f32; 9];
    for p in corners {
        let v: Vector = std::array::from_fn(|k| p[k] / metres[k] - middle[k]);
        (0..9).for_each(|i| spread[i] += v[i / 3] * v[i % 3] / n);
    }
    // (No thinner than a few centimetres, or it has no inverse.)
    (0..3).for_each(|k| spread[4 * k] += 0.002);
    let m = inverse3(&spread)?.0.map(|v| v / (BODY * BODY));
    m.iter().all(|v| v.is_finite()).then_some([m[0], m[4], m[8], m[1], m[2], m[5]])
}

/// Where a light of lights.rs is in the camera's space, in metres.
fn place(l: &Light, view: View, metres: Vector, size: [f32; 2]) -> Option<Placed> {
    use bridge::models::{PERSPECTIVE, PERSPECTIVE_SCALE};
    let found = crate::render::ground::now()?;
    let (map, z) = found.ground.on_map(found.size, l.place)?;
    let [x, y] = view.screen_point(map);
    let p = screen_to_camera(x, y, z, size[0], size[1], PERSPECTIVE.get().then(|| PERSPECTIVE_SCALE.get()));
    let strength = l.colour.iter().copied().fold(0.0, f32::max);
    let at = std::array::from_fn(|k| p[k] / metres[k]);
    let reach = if l.shocked.is_some() { SHOCK_REACH } else { REACH[0] + REACH[1] * strength };
    let placed = Placed { at, colour: l.colour, reach, shot: l.shot, body: l.shocked.and_then(|who| body(&corners_of(who), at, metres)) };
    placed.at.iter().all(|v| v.is_finite()).then_some(placed)
}

/// The lights the last frame had, for the bodies: they are drawn before this frame's are known.
pub fn shines() -> Vec<Shine> {
    if !here() {
        return Vec::new();
    }
    SHINES.with_borrow(Vec::clone)
}

/// The frame's lights over its scene (render/shadows/penumbra.rs, `upload`), after the shadows and before the mist.
pub fn pass() {
    SHINES.with_borrow_mut(Vec::clear);
    if !here() {
        return;
    }
    let lit = lights::now();
    let state = crate::state();
    let now = state.frame_time().as_secs_f64();
    let strength = state.effect_light_strength;
    let Some(ways) = Ways::now() else { return };
    let metres = ways.sides(tall() / METRES_TALL);
    if metres.iter().any(|m| !(*m > 1e-9)) {
        return;
    }
    let view = View::now();
    SHINES.with_borrow_mut(|s| {
        s.extend(lit.iter().filter_map(|l| place(l, view, metres, ways.size()).map(|p| (l, p))).map(|(l, p)| {
            let metre = tall() / METRES_TALL;
            Shine { at: ways.world(std::array::from_fn(|k| p.at[k] * metres[k])), colour: l.colour.map(|c| c * strength), reach: p.reach * metre, metre, of: l.shocked }
        }));
    });
    let mut placed: Vec<Placed> = lit.iter().filter_map(|l| place(l, view, metres, ways.size())).collect();
    placed.sort_by(|a, b| b.strength().total_cmp(&a.strength()));
    placed.truncate(MOST);
    let given = STATE.with_borrow_mut(|s| {
        let gone = s.last.map_or(0.0, |last| (now - last).clamp(0.0, 0.25)) as f32;
        s.last = Some(now);
        let given = s.slots.next(&placed, &s.before, gone);
        s.before = placed.iter().map(|l| l.at).collect();
        given
    });
    if placed.is_empty() {
        return;
    }
    let Some((target, depth)) = state.ddraw.target_and_depth() else { return };
    let Some(m) = state.ddraw.metal.as_mut() else { return };
    let up = {
        let v = ways.turned([0.0, 1.0, 0.0]);
        let v: Vector = std::array::from_fn(|k| v[k] / metres[k]);
        let long = length(v).max(1e-9);
        v.map(|c| c / long)
    };
    let mut params: Params = [0.0; 144];
    params[..4].copy_from_slice(&[metres[0], metres[1], metres[2], placed.len() as f32]);
    params[4..8].copy_from_slice(&[up[0], up[1], up[2], strength]);
    params[8..12].copy_from_slice(&[SEES[0], SEES[1], given[0].map_or(0.0, |g| g.1), given[1].map_or(0.0, |g| g.1)]);
    for (k, given) in given.iter().enumerate() {
        params[12 + k] = given.map_or(0.0, |g| placed[g.0].size());
    }
    for (i, l) in placed.iter().enumerate() {
        let cube = given.iter().position(|g| g.is_some_and(|g| g.0 == i)).map_or(-1.0, |c| c as f32);
        params[16 + 4 * i..20 + 4 * i].copy_from_slice(&[l.at[0], l.at[1], l.at[2], 1.0 / l.reach]);
        params[48 + 4 * i..52 + 4 * i].copy_from_slice(&[l.colour[0], l.colour[1], l.colour[2], cube]);
        params[80 + 8 * i..86 + 8 * i].copy_from_slice(&l.body.unwrap_or_default());
    }
    let cubes = given.map(|g| g.map(|g| placed[g.0].at));
    with_casters(|triangles, owners, receivers| {
        let runs = left_out(triangles, owners, metres, up, &cubes);
        let mut casters = Vec::with_capacity(triangles.len());
        let mut run = 0;
        for (i, p) in triangles.iter().enumerate() {
            if i > 0 && owners[i] != owners[i - 1] {
                run += 1;
            }
            casters.push([p[0] / metres[0], p[1] / metres[1], p[2] / metres[2], runs[run].1 as f32]);
        }
        m.effect_lights_pass(target, depth, &Frame { params, casters, receivers });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn light(x: f32, strength: f32) -> Placed {
        Placed { at: [x, 0.0, -5.0], colour: [strength, 0.0, 0.0], reach: 5.0, shot: false, body: None }
    }

    #[test]
    fn the_strongest_lights_throw_shadows_and_keep_them() {
        let mut slots = Slots::default();
        // Three that have just come up: the two strongest, at once.
        let first = [light(0.0, 1.0), light(5.0, 0.9), light(10.0, 0.8)];
        assert_eq!(slots.next(&first, &[], 0.01), [Some((0, 1.0)), Some((1, 1.0))]);
        // One flickers above another: the cubes stay.
        let flicker = [light(10.0, 1.0), light(0.0, 0.9), light(5.0, 0.8)];
        let before = first.map(|l| l.at);
        assert_eq!(slots.next(&flicker, &before, 0.01).map(|g| g.map(|g| g.0)), [Some(1), Some(2)]);
        // A blast among them takes one at once.
        let blast = [light(20.0, 3.0), light(0.0, 2.9), light(5.0, 0.8)];
        assert_eq!(slots.next(&blast, &before, 0.01), [Some((1, 1.0)), Some((0, 1.0))]);
        // It is gone: what was lit all along gets its shadow back over a moment.
        let after = [light(0.0, 1.0), light(5.0, 0.9)];
        let given = slots.next(&after, &blast.map(|l| l.at), 0.01);
        assert_eq!(given, [Some((0, 1.0)), Some((1, 0.0))]);
        assert!(slots.next(&after, &after.map(|l| l.at), 0.05)[1].is_some_and(|g| g.1 > 0.3 && g.1 < 0.4));
        assert_eq!(slots.next(&[], &[], 0.01), [None, None]);
    }

    #[test]
    fn a_shot_has_its_shadows_among_fires() {
        let mut slots = Slots::default();
        let fires = [light(0.0, 1.6), light(5.0, 1.2)];
        slots.next(&fires, &[], 0.01);
        let before = fires.map(|l| l.at);
        // Hardly brighter than the second fire, then ever weaker: it takes that one's cube and keeps it.
        let shot = |strength| Placed { shot: true, ..light(10.0, strength) };
        assert_eq!(slots.next(&[fires[0], shot(1.3), fires[1]], &before, 0.01), [Some((0, 1.0)), Some((1, 1.0))]);
        assert_eq!(slots.next(&[fires[0], fires[1], shot(0.1)], &before, 0.01), [Some((0, 1.0)), Some((2, 1.0))]);
        // Then the fire has it back, its shadows eased in.
        assert_eq!(slots.next(&fires, &before, 0.01), [Some((0, 1.0)), Some((1, 0.0))]);
    }

    #[test]
    fn a_shocked_body_ends_before_who_stands_beside_it() {
        // Two metres long, half a metre wide and high, in a space three times as deep as wide.
        let corners: Vec<[f32; 3]> = (0..44).map(|i| [0.2 * (i / 4) as f32 - 1.0, 0.25 * (2 * (i & 1)) as f32 - 0.25, 3.0 * (0.25 * (i & 2) as f32 - 0.25)]).collect();
        let m = body(&corners, [0.0; 3], [1.0, 1.0, 3.0]).unwrap();
        let far = |v: Vector| m[0] * v[0] * v[0] + m[1] * v[1] * v[1] + m[2] * v[2] * v[2] + 2.0 * (m[3] * v[0] * v[1] + m[4] * v[0] * v[2] + m[5] * v[1] * v[2]);
        assert!(far([1.0, 0.0, 0.0]) < 1.0 && far([0.0, 0.25, 0.25]) < 1.0);
        assert!(far([2.0, 0.0, 0.0]) > 1.0 && far([0.0, 0.0, 0.9]) > 1.0);
    }

    #[test]
    fn a_shot_flashes_and_eases_out() {
        assert_eq!(fades(0.0, true), (1.0, false));
        assert_eq!(fades(LASTS, true), (1.0, false));
        // Quick at first, then ever slower, to nothing.
        let half = fades(LASTS + 0.5 * EASES_OUT, true);
        assert!(half.0 < 0.3 && half.0 > 0.2 && !half.1);
        assert_eq!(fades(LASTS + EASES_OUT, true), (0.0, true));
        // Between a burst's shots it goes at once, for the next one to flash again.
        assert_eq!(fades(LASTS, false), (1.0, true));
    }

    #[test]
    fn a_light_within_a_body_is_not_shut_in_by_it() {
        // A body 0.6 m wide and 1.8 m tall around the origin.
        let body: Vec<[f32; 3]> = (0..8).map(|i| [0.3 * (2 * (i & 1)) as f32 - 0.3, 0.9 * (i & 2) as f32 - 0.9, 0.15 * (i & 4) as f32 - 0.3]).collect();
        let owners = vec![None; 8];
        let cubes = [Some([0.05, 0.2, 0.0]), Some([1.2, 0.2, 0.0])];
        assert_eq!(left_out(&body, &owners, [1.0; 3], [0.0, 1.0, 0.0], &cubes), vec![(None, 1)]);
    }
}

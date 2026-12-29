//! lights.rs: the lights of a location that come and go, attacks and fire, for what they fall on
//! (the ground mist, mist.rs, and the scenery and the bodies, effect_lights.rs). The original's effects glow, but light nothing.
//!
//! **How they are recognised** (`Runtime/Mist.md`, "Lights of attacks and fire"): the game has no
//! lights, only what it draws, and every effect that glows (a shot's flash, an explosion, a beam,
//! lightning, flames, sparks) is drawn by adding its colours to the picture, in the location's
//! late pass after the bodies. So the renderer's draws that add (`note`), from the frame's shadow
//! hook on (`frame`, which opens the gathering) to the frame's end, are the lights: each
//! triangle's place on screen and depth give where it is in the location (ground.rs), its size and
//! its colours (the vertices' times the texture's mean under it) how strong. Texts and status
//! marks add too, and are left out. The triangles of a frame are gathered into a few lights by
//! where they are, and a light fades out over a moment after its effect has gone, so a flash of
//! one tick is seen and doesn't flicker with the frame rate. The Medusa's electric current is one
//! light with a short reach of its own (`draw_current`): it is large on screen, but thin bolts.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use bridge::Flow;
use bridge::windows::Buffer as GuestBuffer;
use bridge::world::WorldObject;

use crate::render::ground::Found;
use crate::render::renderer::Vertex;
use crate::render::zoom::View;

/// Game pixels a side of the squares on screen whose triangles become one light.
const SQUARE: f32 = 64.0;
/// How long a light takes to fade to about a third once its effect is gone, in seconds.
const FADE: f32 = 0.11;
/// The most lights given out, the strongest.
pub const MOST: usize = 8;
/// A light's strength: by how much its glow adds to the picture in all (its size in square game
/// pixels times its mean colour's largest part), 1 for `GLOW`, at the most `FULL`. Its colour is
/// the glow's own, deepened (`DEEP`): a flame's texture is mostly dark around a bright core, and
/// its mean is duller than the fire.
const GLOW: f32 = 600.0;
const FULL: f32 = 3.5;
const DEEP: f32 = 1.5;
/// A light that comes up at least this strong where none was, or one weaker than `FAINT` of it (the flame of the
/// rocket that explodes there), is a blast (`bursts`).
const BURST: f32 = 1.6;
const FAINT: f32 = 0.33;
/// How far it reaches, in game pixels at the ground: this, and as much again as it is wide.
const REACH: f32 = 34.0;
/// How far the Medusa's current reaches, however wide its bolts are spread, in game pixels at the
/// ground. Its large, mostly dark pictures lie over each other in several squares, and blaze for more
/// than a second: reaching as far as they are wide, they lit the mist of the whole battle.
const CURRENT_REACH: f32 = 80.0;
/// The one square all of the current is gathered in, off the screen.
const CURRENT: (i32, i32) = (i32::MIN, i32::MIN);
/// Lights nearer than this to each other (in the pattern's unit, a 640-pixel picture's width) are one.
const SAME: f32 = 0.09;

/// A light: where it is (across and away over the ground and its height, ground.rs), its colour
/// (linear, with its strength) and how far it reaches (the same units as its place).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Light {
    pub place: [f32; 3],
    pub colour: [f32; 3],
    pub reach: f32,
    /// A gun's shot (`flash`), whose shadows go before a fire's (effect_lights.rs).
    pub shot: bool,
    /// Whose body the light is of, which takes none of it (shock_light.rs).
    pub shocked: Option<WorldObject>,
}

/// A texture's texels in guest memory, for its mean colour under a draw.
#[derive(Clone, Copy)]
pub struct Texels {
    pub surface: u32,
    pub pixels: u32,
    pub pitch: u32,
    pub width: u32,
    pub height: u32,
    /// The red, green, blue and alpha masks.
    pub masks: [u32; 4],
}

/// The glow of a frame in one square of the screen: sums over its triangles, weighted by area.
#[derive(Clone, Copy, Default)]
struct Glow {
    area: f32,
    at: [f32; 2],
    z: f32,
    colour: [f32; 3],
}

#[derive(Default)]
struct State {
    /// The draws that add are gathered (from the shadow hook to the frame's end).
    open: bool,
    squares: HashMap<(i32, i32), Glow>,
    lights: Vec<Light>,
    /// When the lights were last worked out (the game's clock, seconds).
    last: Option<f64>,
    /// The lights that came up in the last `frame`, strong enough to throw the mist about: where, and
    /// how strong (0 to 1).
    bursts: Vec<([f32; 3], f32)>,
    /// The lights the port makes for this frame where the game draws none (`flash`).
    flashes: Vec<Flash>,
    /// The frame's lights (`pass`).
    now: Vec<Light>,
    /// The mean colours of textures' parts: by surface, and the part's corners in texels.
    means: HashMap<(u32, [u32; 4]), [f32; 3]>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
    /// The Medusa's current is being drawn.
    static DRAWING_CURRENT: Cell<bool> = const { Cell::new(false) };
}

/// Hook on `electric_current_draw`: what the original draws in it is gathered as one light of
/// `CURRENT_REACH`.
pub fn draw_current(current: WorldObject) -> Flow<()> {
    DRAWING_CURRENT.set(true);
    bridge::effects::electric_current_draw::original(current);
    DRAWING_CURRENT.set(false);
    Flow::Done(())
}

/// Whether the renderer's draws are wanted (`note`).
pub fn gathering() -> bool {
    STATE.with_borrow(|s| s.open)
}

/// A frame was shown (ddraw.rs, `Flip`): its glow is complete.
pub fn new_frame() {
    STATE.with_borrow_mut(|s| s.open = false);
}

/// A location's background was loaded: no light is left from the last.
pub fn new_location() {
    STATE.with_borrow_mut(|s| {
        s.lights.clear();
        s.bursts.clear();
        s.squares.clear();
        s.flashes.clear();
        s.now.clear();
        s.last = None;
    });
}

/// A texture was rewritten or released (render/renderer.rs): its mean colours are forgotten.
pub fn forget_texture(surface: u32) {
    STATE.with_borrow_mut(|s| {
        if s.means.keys().any(|k| k.0 == surface) {
            s.means.retain(|k, _| k.0 != surface);
        }
    });
}

/// A draw with blending, from the renderer: Direct3D's source and destination factors, its
/// triangles (a list, or by `indices`; corners in game pixels) and its texture. Only what adds its
/// colours to the picture counts, and no text or status mark.
pub fn note(source: u32, destination: u32, vertices: &[Vertex], indices: Option<&[u16]>, texels: Option<Texels>) {
    // D3DBLEND: 2 one, 5 the source's alpha; onto a destination kept whole (2).
    if destination != 2 || !(source == 2 || source == 5) || crate::render::text_edges::drawing_char() || crate::render::flame::marking() {
        return;
    }
    let corner = |i: usize| vertices.get(match indices {
        Some(list) => *list.get(i)? as usize,
        None => i,
    });
    let count = indices.map_or(vertices.len(), <[u16]>::len);
    STATE.with_borrow_mut(|s| {
        for t in 0..count / 3 {
            let (Some(a), Some(b), Some(c)) = (corner(3 * t), corner(3 * t + 1), corner(3 * t + 2)) else { continue };
            let area = 0.5 * ((b.x - a.x) * (c.y - a.y) - (c.x - a.x) * (b.y - a.y)).abs();
            if !(area > 0.5 && area < 400_000.0) {
                continue;
            }
            // The vertices' colours (0xAARRGGBB), times their alpha where the blend takes it.
            let mut colour = [0.0f32; 3];
            for v in [a, b, c] {
                let alpha = if source == 5 { (v.diffuse >> 24) as f32 / 255.0 } else { 1.0 };
                (0..3).for_each(|k| colour[k] += (v.diffuse >> (16 - 8 * k) & 0xff) as f32 / 255.0 * alpha / 3.0);
            }
            if let Some(texels) = texels {
                let us = [a.u, b.u, c.u].map(|u| u * texels.width as f32);
                let vs = [a.v, b.v, c.v].map(|v| v * texels.height as f32);
                let low = |v: [f32; 3], most: u32| (v.iter().copied().fold(f32::MAX, f32::min).max(0.0) as u32).min(most.saturating_sub(1));
                let high = |v: [f32; 3], most: u32| (v.iter().copied().fold(f32::MIN, f32::max).ceil().max(1.0) as u32).min(most);
                let part = [low(us, texels.width), low(vs, texels.height), high(us, texels.width), high(vs, texels.height)];
                let mean = *s.means.entry((texels.surface, part)).or_insert_with(|| mean_colour(texels, part, source == 5));
                (0..3).for_each(|k| colour[k] *= mean[k]);
            }
            let at = [(a.x + b.x + c.x) / 3.0, (a.y + b.y + c.y) / 3.0];
            let square = if DRAWING_CURRENT.get() { CURRENT } else { ((at[0] / SQUARE).floor() as i32, (at[1] / SQUARE).floor() as i32) };
            let glow = s.squares.entry(square).or_default();
            glow.area += area;
            glow.at = [glow.at[0] + area * at[0], glow.at[1] + area * at[1]];
            glow.z += area * (a.z + b.z + c.z) / 3.0;
            (0..3).for_each(|k| glow.colour[k] += area * colour[k]);
        }
    });
}

/// A glow the port draws itself (fire.rs): `side` game pixels a side around `at`, at depth `z`, in
/// `colour`.
pub fn glow(at: [f32; 2], z: f32, side: f32, colour: [f32; 3]) {
    let diffuse = colour.iter().fold(0xff, |all, c| all << 8 | (c.clamp(0.0, 1.0) * 255.0) as u32);
    let corner = |x: f32, y: f32| Vertex { x: at[0] + (x - 0.5) * side, y: at[1] + (y - 0.5) * side, z, rhw: 1.0, diffuse, specular: 0, u: 0.0, v: 0.0 };
    let [a, b, c, d] = [corner(0.0, 0.0), corner(1.0, 0.0), corner(0.0, 1.0), corner(1.0, 1.0)];
    if gathering() {
        note(2, 2, &[a, b, c, b, d, c], None, None);
    }
}

/// The mean colour (as drawn, 0 to 1) of the part of a texture between two corners (texels, the
/// end exclusive), from up to 8 × 8 of its texels; times their alpha where the blend takes it.
fn mean_colour(t: Texels, [x0, y0, x1, y1]: [u32; 4], alpha: bool) -> [f32; 3] {
    let (mut sum, mut count) = ([0.0f32; 3], 0.0f32);
    let channel = |p: u32, mask: u32, missing: f32| if mask == 0 { missing } else { ((p & mask) >> mask.trailing_zeros()) as f32 / (mask >> mask.trailing_zeros()) as f32 };
    for j in 0..8 {
        for i in 0..8 {
            let (x, y) = (x0 + (x1 - x0) * (2 * i + 1) / 16, y0 + (y1 - y0) * (2 * j + 1) / 16);
            let Some(texel) = GuestBuffer::at(t.pixels + y * t.pitch + 2 * x, 2) else { continue };
            let p = texel.with(|b| u16::from_le_bytes([b[0], b[1]])) as u32;
            let a = if alpha { channel(p, t.masks[3], 1.0) } else { 1.0 };
            (0..3).for_each(|k| sum[k] += channel(p, t.masks[k], 0.0) * a);
            count += 1.0;
        }
    }
    sum.map(|v| v / count.max(1.0))
}

/// A light of the port's own where the game draws none (a gun's muzzle: effect_lights.rs; the Medusa's plasma: plasma_jet.rs; a stun gun's current: shock_light.rs): where on
/// screen (game pixels) and at what depth, its colour (linear, with its strength, as `Light`'s) and how
/// far it reaches in the mist (game pixels at the ground).
#[derive(Clone, Copy, Debug)]
pub struct Flash {
    pub at: [f32; 2],
    pub z: f32,
    pub colour: [f32; 3],
    pub reach: f32,
    /// As `Light`'s.
    pub shot: bool,
    pub shocked: Option<WorldObject>,
}

/// A light of this frame, before `pass`.
pub fn flash(flash: Flash) {
    STATE.with_borrow_mut(|s| s.flashes.push(flash));
}

/// The frame's lights are worked out, for the ground mist and for the scenery and the bodies
/// (effect_lights.rs): once a frame, at the shadow hook, before both.
pub fn pass() {
    let lit = match crate::render::ground::now() {
        Some(found) if crate::render::mist::here() || crate::render::effect_lights::here() => {
            crate::render::effect_lights::muzzles();
            crate::render::plasma_jet::light();
            crate::render::shock_light::light();
            let state = crate::state();
            frame(found, crate::render::ground::floors().as_deref(), View::now(), state.frame_time().as_secs_f64(), state.ground_mist_debug == 9)
        }
        _ => Vec::new(),
    };
    STATE.with_borrow_mut(|s| s.now = lit);
}

/// This frame's lights, the strongest first.
pub fn now() -> Vec<Light> {
    STATE.with_borrow(|s| s.now.clone())
}

/// The lights now, the strongest first, at most `MOST`: what the frame before drew and this frame's
/// flashes, joined with those fading out. From then on the frame's own glowing draws are gathered for the next.
fn frame(found: Found, floors: Option<&crate::render::ground::Floors>, view: View, seconds: f64, log: bool) -> Vec<Light> {
    STATE.with_borrow_mut(|s| {
        let step = s.last.map_or(0.0, |last| (seconds - last).clamp(0.0, 1.0)) as f32;
        s.last = Some(seconds);
        s.open = true;
        let keep = (-step / FADE).exp();
        s.lights.iter_mut().for_each(|l| l.colour = l.colour.map(|c| c * keep));
        let unit = found.ground.unit();
        // In the squares' order, so a frame's lights are the same in every run.
        let mut squares: Vec<((i32, i32), Glow)> = s.squares.drain().collect();
        squares.sort_by_key(|s| s.0);
        // The lights so far fade out; each new one takes over one of them near it.
        let mut fading = s.lights.len();
        s.bursts.clear();
        let glows = squares.into_iter().map(|(square, g)| {
            let at = [g.at[0] / g.area, g.at[1] / g.area];
            let most = g.colour.iter().copied().fold(1e-6, f32::max);
            let strength = (most / GLOW).min(FULL);
            let colour = g.colour.map(|c| (c / most).powf(DEEP) * strength);
            let reach = if square == CURRENT { CURRENT_REACH } else { REACH + g.area.sqrt() } / 640.0 * unit;
            (at, g.z / g.area, colour, strength, reach, g.area, false, None)
        });
        let flashes = std::mem::take(&mut s.flashes).into_iter().map(|f| (f.at, f.z, f.colour, f.colour.iter().copied().fold(0.0, f32::max), f.reach / 640.0 * unit, 0.0, f.shot, f.shocked));
        for (at, z, colour, strength, reach, area, shot, shocked) in glows.chain(flashes) {
            // Over the floor it is seen above, on a map that has several (ground.rs, `Floors`).
            let place = floors.map_or(found.ground, |f| f.ground(found.ground, view.map_point(at))).place(view, found.size, at, z);
            if log {
                eprintln!("gorky17: lights: glow at {:.0},{:.0} z {z:.3} area {area:.0} light {:.2} {:.2} {:.2} place {:.3} {:.3} up {:.3}", at[0], at[1], colour[0], colour[1], colour[2], place[0] / unit, place[1] / unit, place[2] / unit);
            }
            let mut light = Light { place: [place[0], place[1], place[2].max(0.0)], colour, reach, shot, shocked };
            // The stronger of the new one and one fading out near it, where the new one is.
            let mut was = 0.0;
            let near = |l: &Light| (l.place[0] - light.place[0]).hypot(l.place[1] - light.place[1]) < SAME * unit;
            if let Some(i) = s.lights[..fading].iter().position(near) {
                let old = s.lights.swap_remove(i);
                was = old.colour.iter().copied().fold(0.0, f32::max);
                fading -= 1;
                // What comes last takes the removed one's place: a new light, if any, goes behind the fading ones.
                if i < fading && fading < s.lights.len() {
                    s.lights.swap(i, fading);
                }
                light.colour = std::array::from_fn(|k| old.colour[k].max(light.colour[k]));
            }
            // (An attack's own gusts throw the mist about at a muzzle: mist/attacks.rs.)
            if area > 0.0 && strength > BURST && was < FAINT * strength {
                s.bursts.push((light.place, ((strength - BURST) / (FULL - BURST)).min(1.0)));
            }
            s.lights.push(light);
        }
        let power = |l: &Light| l.colour.iter().sum::<f32>() * l.reach * l.reach;
        s.lights.retain(|l| l.colour.iter().sum::<f32>() > 0.004);
        s.lights.sort_by(|a, b| power(b).total_cmp(&power(a)));
        s.lights.truncate(4 * MOST);
        s.lights.iter().take(MOST).copied().collect()
    })
}

/// The blasts among the lights that came up in the last `frame`: where (as a light's place), and how
/// strong, 0 to 1.
pub fn bursts() -> Vec<([f32; 3], f32)> {
    STATE.with_borrow(|s| s.bursts.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::ground::Ground;

    fn quad(x: f32, y: f32, side: f32, diffuse: u32) -> Vec<Vertex> {
        [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)]
            .map(|(i, j)| Vertex { x: x + i * side, y: y + j * side, z: 0.5, rhw: 1.0, diffuse, specular: 0, u: i, v: j })
            .to_vec()
    }

    #[test]
    fn a_glow_becomes_a_light_and_fades() {
        let found = Found { key: 1, size: [640.0, 480.0], ground: Ground { z0: 0.5, rise: 400.0, pitch: 0.5, ..Ground::default() }, step: 1.0 / 256.0 };
        let view = View { camera: [0, 0], centre: [320.0, 240.0], zoom: 1.0 };
        new_location();
        assert!(frame(found, None, view, 0.0, false).is_empty() && gathering());
        // An orange flash that adds, a grey veil that blends over (smoke): only the flash is a light.
        note(2, 2, &quad(70.0, 70.0, 50.0, 0xffff8000), None, None);
        note(5, 6, &quad(300.0, 100.0, 60.0, 0xff808080), None, None);
        new_frame();
        let lit = frame(found, None, view, 0.016, false);
        assert_eq!(lit.len(), 1);
        assert!(lit[0].colour[0] > lit[0].colour[1] && lit[0].colour[2] == 0.0 && lit[0].colour[0] == FULL, "{lit:?}");
        assert!((lit[0].place[0] - 95.0).abs() < 1.0 && lit[0].place[2].abs() < 1e-3, "{lit:?}");
        // Its effect gone, it fades and goes.
        let later = frame(found, None, view, 0.016 + FADE as f64, false);
        assert!(later.len() == 1 && later[0].colour[0] < 0.5 * lit[0].colour[0]);
        assert!(frame(found, None, view, 3.0, false).is_empty());
    }
}

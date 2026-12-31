//! mist.rs: low mist drifting over the ground of the damp locations (Direct3D on Metal only). The
//! original's air is clear.
//!
//! **How** (`Runtime/Mist.md`): after the 3D scene's bodies a pass of its own (renderer/mist.rs, the
//! shader's `mist_at`) takes each pixel, scenery or character, from its depth back to its place
//! in the location (ground.rs) and goes through the mist between it and the camera in a few
//! steps: banks and billows to knee height with gaps between, each step with the mist of the
//! place it passes over. So it has depth: it stands in front of what is behind it and around the legs of who
//! stands in it, lies in the world and stays where it is when the camera moves. This module
//! gives the shader, once per location, the painted light the mist takes (`Glow`) and each frame
//! how far its wisps have drifted (`drift`), the lights of attacks and fire (lights.rs) and the
//! fluid that those who walk through it, blasts and the scenery move (flow.rs: `Flow`, `Around`).
//!
//! **Which locations:** nothing in the game's data says where mist fits, so `MIST` lists them.

pub mod attacks;
pub mod falls;
mod flow;
mod girth;

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use bridge::program::{CURRENT_SCREEN, SCREEN_LOCATION};
use bridge::world::WorldObject;

use crate::render::background_plane::map_part;
use crate::render::ground::{self, Found};
use crate::render::lights::{self, Light};
use crate::render::renderer::Mem;
use crate::render::scenery_light::DINGHY;
use crate::render::shadows::map::SCREEN_DEPTH;
use crate::render::zoom::View;

/// The locations with mist (their backgrounds' names, which ground.rs must have): how much of it (a
/// share of `STRENGTH`), how fast it moves (a multiple of `params`' pace), and where it drifts if not
/// from right to left: the way on screen in degrees, 0 to the right and 90 away from the camera. The
/// silos' map has the most, then the damp, steamy sewers, then the open air, by the shore more than
/// further inland (the museum's grounds, the city), the museum's halls as much as that, a room a trace,
/// and a fight more than the map around it (but in the city and the silos). The hotel's roof, high over
/// the streets, has none, and the small rooms have floating dust instead (dust.rs).
const MIST: &[(&str, f32, f64, Option<f32>)] = &[
    ("01_port", SHORE, IN_PORT, None),
    ("01__port_barge", FIGHT_SHORE, IN_PORT, None),
    ("01__port_bulldozer", FIGHT_SHORE, IN_PORT, None),
    ("01__port_bulldozer2", FIGHT_SHORE, IN_PORT, None),
    ("01__port_castlegate", FIGHT_SHORE, IN_PORT, None),
    ("01__port_citadel", FIGHT_SHORE, IN_PORT, None),
    ("01__port_courtyard", FIGHT_SHORE, IN_PORT, None),
    ("01__port_heavy", FIGHT_SHORE, IN_PORT, None),
    ("01__port_park", FIGHT_SHORE, IN_PORT, None),
    ("01__port_trabant", FIGHT_SHORE, IN_PORT, None),
    ("01__port_truck", FIGHT_SHORE, IN_PORT, None),
    ("03_museum_observator", INLAND, IN_CITY, None),
    ("03__museum_chopper", FIGHT_INLAND, IN_CITY, None),
    ("03__museum_medusa'sdeath", FIGHT_INLAND, IN_CITY, None),
    ("03__museum_redcard", FIGHT_INLAND, IN_CITY, None),
    ("03__museum_stinger", FIGHT_INLAND, IN_CITY, None),
    ("04_city", INLAND, IN_CITY, None),
    ("04__city_backofvideoshop", INLAND, IN_CITY, None),
    ("04__city_crossing", INLAND, IN_CITY, None),
    ("04__city_factoryentrance", INLAND, IN_CITY, None),
    ("04__city_highway", INLAND, IN_CITY, None),
    ("04__city_hotelentrance", INLAND, IN_CITY, None),
    ("04__city_mfd", INLAND, IN_CITY, None),
    ("04__city_passing", INLAND, IN_CITY, None),
    ("04__city_streentotenenment", INLAND, IN_CITY, None),
    ("04__city_trapatthetruck", INLAND, IN_CITY, None),
    ("02_serwers", SEWERS, IN_HALL, None),
    ("02__sewers_shogoth", FIGHT_SEWERS, IN_HALL, None),
    ("01__port_silos", FIGHT_SILOS, IN_HALL, None),
    ("01_port_silos", SILOS, IN_HALL, None),
    ("01__port_store", FIGHT_INSIDE, IN_ROOM, None),
    ("01_port_chief", INSIDE, IN_ROOM, None),
    ("03_museum", MUSEUM, IN_HALL, None),
    ("03_museum_forgotten", MUSEUM, IN_HALL, None),
    ("03_museum_oldship", MUSEUM, IN_HALL, None),
    ("03__museum_child", FIGHT_MUSEUM, IN_HALL, None),
    ("03__museum_corner", FIGHT_MUSEUM, IN_HALL, None),
    ("03__museum_fatman", FIGHT_MUSEUM, IN_HALL, None),
    ("03__museum_guard", FIGHT_MUSEUM, IN_HALL, None),
    ("03__museum_lumber", FIGHT_MUSEUM, IN_HALL, None),
    ("03__museum_monitor", FIGHT_MUSEUM, IN_HALL, None),
    ("03__museum_monuments", FIGHT_MUSEUM, IN_HALL, None),
    ("03__museum_orangecard", FIGHT_MUSEUM, IN_HALL, None),
    ("03__museum_osdn", FIGHT_MUSEUM, IN_HALL, None),
    ("03__museum_stairs", FIGHT_MUSEUM, IN_HALL, None),
    ("04__elevator_messiah", FIGHT_INSIDE, IN_ROOM, None),
    ("05_laboratory", INSIDE, IN_HALL, None),
    ("05_laboratory_duty", INSIDE, IN_ROOM, None),
    ("05_laboratory_reactor", INSIDE, IN_HALL, None),
    ("05__lab_generatorentrance", FIGHT_INSIDE, IN_HALL, None),
    ("05__lab_group3", FIGHT_INSIDE, IN_HALL, None),
    ("05__lab_incubus", FIGHT_INSIDE, IN_HALL, None),
    ("05__lab_lamare", FIGHT_INSIDE, IN_HALL, None),
    ("05__lab_rightlowercorner", FIGHT_INSIDE, IN_HALL, None),
    ("05__lab_thelastbattle", FIGHT_INSIDE, IN_HALL, None),
];
/// How much mist the open air has by the shore and inland, the sewers, the silos, the museum's
/// halls and a room.
const SHORE: f32 = 0.5;
const INLAND: f32 = 0.4;
const SEWERS: f32 = 0.8;
const SILOS: f32 = 1.0;
const MUSEUM: f32 = 0.4;
const INSIDE: f32 = 0.2;
/// The same in a fight, seen from nearer: more, a room most of all, as a trace hardly shows there.
/// The city's fights have no more than its map: their pale, open streets show the mist most. The
/// silos' fight has less than its map.
const FIGHT_SHORE: f32 = 0.625;
const FIGHT_INLAND: f32 = 0.5;
const FIGHT_SEWERS: f32 = 1.0;
const FIGHT_SILOS: f32 = 0.5;
const FIGHT_MUSEUM: f32 = 0.6;
const FIGHT_INSIDE: f32 = 0.4;
/// How fast the mist moves, in all it does by itself (its drift, swell, billowing and change of
/// shape), as a multiple of the pace `params` gives its patterns: the wind from the sea is strongest
/// in the port, weaker in the city and on the museum's grounds, the air of the large interiors (the
/// museum, the sewers, the silos, the laboratory) moves slowly, and that of a small room hardly at all.
const IN_PORT: f64 = 0.9;
const IN_CITY: f64 = 0.75;
const IN_HALL: f64 = 0.4;
const IN_ROOM: f64 = 0.2;

/// Water painted as nothing, pure black, under the ground: elsewhere such black is the void around the
/// scenery, which has no mist.
struct Water {
    /// The light the mist over it is in (linear, before `PAINTED`): the water gives it none of its
    /// own, and in the night's alone it could hardly be seen.
    light: [f32; 3],
    /// How far under the ground there is still mist, instead of `UNDER`.
    under: f32,
    /// Whether the location has a void as deep as the water: that one goes on to the picture's
    /// edge, and only black with scenery all around it is water.
    void: bool,
    /// Whether black as deep in narrow gaps is water too: mist between the sewers' pipes, which
    /// run over their canals, showed as pale strips.
    gaps: bool,
}
/// The sea at night, some five of the mist's measures under the quay.
const SEA: Water = Water { light: [0.0030, 0.0036, 0.0045], under: 60.0, void: false, gaps: true };
/// The sewers' canals, up to four of them under the floor, in what the lamps on the walls leave.
const CANAL: Water = Water { light: [0.0050, 0.0048, 0.0036], under: 10.0, void: false, gaps: false };
/// The locations with such water.
const WATER: &[(&str, Water)] = &[
    ("01_port", SEA),
    ("01__port_barge", SEA),
    ("02_serwers", Water { void: true, ..CANAL }),
    ("02__sewers_shogoth", CANAL),
];
/// How far under the ground there is still mist, in its measures of height: not in a pit or an
/// opening in a wall.
const UNDER: f32 = 6.0;
/// How dense the mist is at `ground-mist-strength` 1 where a location has 1 of it, twice what the
/// port's map has (as an
/// optical depth for each of its measures of height at its foot: a crest then hides most of lit
/// ground, a gap between two wisps little), and the most at any strength.
const STRENGTH: f32 = 1.3;
const MOST: f32 = 2.5;
/// How much of what it covers the mist hides, as a share of its own opacity.
const HIDES: f32 = 0.85;
/// The mist's measure of height, in game pixels of something upright in a walking map's middle (a
/// character is some 80 tall): it stands half of it high where it is thinnest and four on a wisp's
/// crest, above the knees (the shader's `MIST_LOW`, `MIST_TOP`).
const HEIGHT: f32 = 7.5;
/// How high something must rise to stand out of the mist and in its way, in the mist's measures of
/// height: over its crests.
const STANDS_OUT: f32 = 4.5;
/// How much of the drift's way around the scenery the wisps take: with all of it they would stand
/// still in the lee of a wall, stretched out of shape.
const GOES_AROUND: f32 = 0.6;
/// How much larger a battle's picture shows its characters than a walking map does.
const BATTLE: f32 = 1.8;
/// The pitch of a battle's camera (its sine: 34 degrees) from which the mist's patterns lie on the ground as
/// they are. A lower camera sees them foreshortened into thin streaks, and looks through several at once, which
/// evens them out: there they are stretched away from it (`stretch`), to no less than this share of their scale.
const STEEP: f32 = 0.559;
const STRETCHED: f32 = 0.35;
/// How fast it drifts, in widths of a 640-pixel picture a second, and how the pace swells and
/// ebbs: shares of it, each with its turns a second.
const SPEED: f64 = 0.013;
const GUSTS: [(f64, f64); 2] = [(0.35, 0.037), (0.2, 0.097)];
/// The wisps change as they go: the second layer goes this much faster, what bends them slower,
/// and each slides across the drift by this many of its periods a second.
const PACES: [f64; 3] = [1.0, 1.45, 0.6];
const CHANGES: [f64; 3] = [0.0035, -0.0060, 0.0045];
/// The mist's lumps: how many of their pattern's periods lie in a 640-pixel picture's width, and
/// how fast they rise through it, in periods a second, which makes it billow.
const FINE: f64 = 3.4;
const RISES: f64 = 0.035;
/// The swell, waves of height running through the mist: how many times the drift's pace they go,
/// how many of them lie along a 640-pixel picture's width (the shader's scale), and how fast they
/// slide across the drift, in their periods a second.
const SWELL: [f64; 3] = [3.2, 3.6, 0.013];
/// The way it drifts on screen where a location names none: to the left, a little toward the camera.
pub const WAY: f32 = 188.0;
/// The night's own light on the mist (linear), which keeps it faintly seen in the dark, and how
/// much of the painted light around it it takes.
const NIGHT: [f32; 3] = [0.0042, 0.0050, 0.0064];
const PAINTED: f32 = 5.2;
/// How much of an attack's or a fire's light (lights.rs) the mist takes.
const LIT: f32 = 1.6;
/// The party's boat: how far its bow lies before its feet and how far around it the mist dissolves, a
/// little past its width (a walking map's pixels over the ground), how much nearer the viewer than the
/// bow, as the mist left standing there hides what is cleared behind it, its pace (a second), and how far from
/// its feet one may be aboard.
const BOW: f32 = 58.0;
const BOW_REACH: f32 = 74.0;
const BOW_NEARER: f32 = 16.0;
const BOAT_PACE: f32 = 33.0;
const BOAT: f32 = 90.0;
/// A still, wide, faint light on the mist where the boat lands: where on the port's map, its colour (linear)
/// and how far it reaches (map pixels). The clouds' shadows leave the sea next to no light, and the lane the
/// boat cuts could not be told from the mist beside it.
const LANDING: ([f32; 2], [f32; 3], f32) = ([1470.0, 170.0], [0.062, 0.074, 0.092], 300.0);
/// How many of the depth picture's steps nearer than a character's feet the scenery there must be
/// to count as hiding them.
const HIDDEN: f32 = 8.0;
/// A floor this far (Z units) from the ground the shadows' line has under a character is another one than
/// it stands on: a character lies up to 0.015 off the line.
const OTHER_FLOOR: f32 = 0.025;
/// How fast a character's ground under its feet is followed, in seconds.
const STANDS: f32 = 0.15;
/// Game pixels a side of a cell of the painted light, and how far it is blurred (cells, three
/// times): mist glows around a lamp's pool, not only on it.
const CELL: usize = 8;
const BLUR: usize = 2;

/// The shader's `Mist`, in its order.
pub type Params = [f32; 184];
/// The most characters whose feet are told to the shader.
const FEET: usize = 16;

/// A location's painted light for the GPU: named by the map's key, four bytes a cell (the
/// colour's square root, and how much of the cell is painted: none where the map is left black
/// around the scenery, which has no ground for mist to lie on).
pub struct Glow {
    pub key: u64,
    pub width: usize,
    pub height: usize,
    pub values: Vec<u8>,
}

/// How the mist's drift goes around a location's scenery, for the GPU: named by the map's key, per
/// cell of `cell` map pixels how much further along the drifting mist is there (`flow::Scenery::drift`),
/// 16 bits with a sign, the most for `flow::HELD` cells.
pub struct Around {
    pub key: u64,
    pub width: usize,
    pub height: usize,
    pub cell: f32,
    pub values: Vec<u8>,
}

/// The fluid for the GPU: its cells' picture (RGBA, 16 bits each) and which it is.
pub struct Flow {
    pub version: u64,
    pub width: usize,
    pub height: usize,
    pub bytes: Vec<u8>,
}

/// What the renderer needs for a frame's mist.
pub struct Frame<'a> {
    pub params: Params,
    /// The frame's shadow map and the shadow pass's parameters, where it ran.
    pub shadows: Option<crate::render::shadows::map::ForMist>,
    /// The Z-buffer, for the scenery's depths.
    pub depths: Mem,
    pub glow: &'a Glow,
    pub around: &'a Around,
    pub flow: Option<&'a Flow>,
    /// A walking map's floors (ground.rs), where it has any.
    pub floors: Option<&'a ground::Floors>,
    /// The clouds over it (clouds.rs), where there are any: the mist takes their shadows too.
    pub clouds: Option<(&'a crate::render::clouds::Params, &'a crate::render::clouds::Share)>,
}

#[derive(Default)]
struct State {
    /// The background loaded now, if it has mist: how much, how fast it moves, and where it drifts.
    misty: Option<(f32, f64, f32)>,
    /// The water its black under the ground is, if it is any (`WATER`).
    water: Option<&'static Water>,
    glow: Option<Glow>,
    around: Option<Around>,
    wake: Option<flow::Wake<WorldObject>>,
    /// Each character's ground under its feet (the scenery's depth there), eased, and when.
    stands: HashMap<WorldObject, f32>,
    eased: Option<f64>,
    /// How large each enemy's body is.
    girths: girth::Girths,
    /// Whether this is the port's map, where the boat lands (`LANDING`).
    landing: bool,
    /// The boat's way over the ground (a length of 1), once it is seen under way.
    course: Option<[f32; 2]>,
    /// The parts of attacks still to come (`effect_started`), and the attacks of the last seconds.
    coming: Vec<Coming>,
    attacks: Vec<Attack>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
    static LAYER: Cell<Layer> = const { Cell::new(Layer::None) };
}

/// Where the game's draws of the moment lie in the mist, when not where they are drawn.
#[derive(Clone, Copy, PartialEq)]
pub enum Layer {
    /// As drawn.
    None,
    /// Drawn under the mist, but to be seen through it (the battle's squares, which the player
    /// plans by).
    Through,
}

/// The draws the game makes in `draw` lie in `layer` of the mist (the renderer asks `layer`).
pub fn in_layer<T>(layer: Layer, draw: impl FnOnce() -> T) -> T {
    let before = LAYER.replace(if here() { layer } else { Layer::None });
    let result = draw();
    LAYER.set(before);
    result
}

pub fn layer() -> Layer {
    LAYER.get()
}

/// A location's background was loaded (background_plane.rs).
pub fn background_loaded(name: &[u8]) {
    let misty = MIST.iter().find(|(n, ..)| n.as_bytes().eq_ignore_ascii_case(name)).map(|&(_, much, pace, way)| (much, pace, way.unwrap_or(WAY)));
    let water = WATER.iter().find(|(n, _)| n.as_bytes().eq_ignore_ascii_case(name)).map(|(_, w)| w);
    STATE.with_borrow_mut(|s| *s = State { misty, water, landing: name.eq_ignore_ascii_case(b"01_port"), ..State::default() });
    lights::new_location();
    falls::new_location();
}

/// Whether there is mist here at all.
pub fn here() -> bool {
    let s = crate::state();
    s.ground_mist && s.direct3d && CURRENT_SCREEN.get() == SCREEN_LOCATION && STATE.with_borrow(|s| s.misty.is_some())
}

/// How much mist there is here (`MIST`'s share times `ground-mist-strength`, to no more than 1),
/// for the light it gives who stands in it (scenery_light.rs).
pub fn amount() -> f32 {
    if !here() {
        return 0.0;
    }
    STATE.with_borrow(|s| s.misty.map_or(0.0, |(much, ..)| (much * crate::state().ground_mist_strength).clamp(0.0, 1.0)))
}

/// An attack whose effect has started: the weapon's class, the attacker's and the target's
/// tiles, and when.
#[derive(Clone, Copy, PartialEq)]
struct Attack {
    kind: i32,
    from: (i32, i32),
    to: (i32, i32),
    at: f64,
}

/// A part of an attack that moves the mist at `due`: between the two places on the map. A strike
/// that `waits` for what is on its way comes sooner if the game says it has landed (`impact`).
struct Coming {
    attack: Attack,
    part: attacks::Part,
    due: f64,
    places: [[f32; 2]; 2],
    waits: bool,
}

/// How long an attack is remembered (seconds): its effect's later parts and its impact are not
/// taken for another attack.
const REMEMBERED: f64 = 2.0;

/// How many squares a side what stands at `object` covers: a battle's unit 1, 2 or 3, all else 1.
fn side(object: WorldObject) -> f32 {
    let squares = bridge::battle::Unit::of(object).and_then(|unit| unit.exposed().get_checked()).map_or(1, |e| e.get());
    (squares.clamp(1, 9) as f32).sqrt()
}

/// The class a weapon's attacks have in the mist's table (attacks.rs), if its class can be read.
pub fn attack_class(weapon: bridge::items::Item) -> Option<i32> {
    Some(attacks::class_of(weapon.attack_kind().get_checked()?.get(), weapon.kind_number()))
}

/// An attack's effect starts (the game's `attack_effect_start`: a shot, a launch, a blow, a blast
/// going off): of the weapon's class `kind`, from the attacker's tile to the target's on the
/// battle's grid. It moves the mist there (attacks.rs), now and as its row says.
/// `sets_off`: an explosive barrel stands on the target's tile and the attack hits: its blast is
/// the mist's when the attack strikes. The game deals the barrel's damage half a second after
/// its explosion shows, and tells nothing of it before.
pub fn effect_started(kind: i32, from: (i32, i32), to: (i32, i32), sets_off: bool) {
    attack(kind, from, to, false, sets_off);
}

/// An attack's impact (the game's `weapon_hit`, which most classes' hits go through): what was on
/// its way has landed, so its strike comes now. An impact of an attack whose effect never
/// started (a time bomb or a mine that goes off, a blast set off by something else) moves the
/// mist as a whole attack would.
pub fn impact(kind: i32, from: (i32, i32), to: (i32, i32)) {
    attack(kind, from, to, true, false);
}

fn attack(kind: i32, from: (i32, i32), to: (i32, i32), landed: bool, sets_off: bool) {
    if !here() {
        return;
    }
    let now = crate::state().frame_time().as_secs_f64();
    let log = crate::state().ground_mist_debug == 9;
    STATE.with_borrow_mut(|s| {
        s.attacks.retain(|a| now - a.at < REMEMBERED);
        let known = s.attacks.iter().rev().find(|a| a.kind == kind && a.to == to).copied();
        if landed {
            // What was on its way has landed: its strike comes now.
            // And what is left of its trail with it.
            s.coming.iter_mut().filter(|c| (c.waits || matches!(c.part, attacks::Part::Trail(_))) && c.attack.kind == kind && c.attack.to == to).for_each(|c| (c.due, c.waits) = (c.due.min(now), false));
        }
        if known.is_some() {
            if log && landed {
                eprintln!("gorky17: mist: the attack of kind {kind} lands at {now:.2} s");
            }
            return;
        }
        let place = |(x, y): (i32, i32)| crate::game::battle::unit_cards::grid_on_map(x as f64 + 0.5, y as f64 + 0.5);
        let (Some(a), Some(b)) = (place(from), place(to)) else { return };
        if log {
            eprintln!("gorky17: mist: attack of kind {kind} from map {:.0}, {:.0} to {:.0}, {:.0} at {now:.2} s{}", a[0], a[1], b[0], b[1], if landed { " (its impact, no effect before)" } else { "" });
        }
        let attack = Attack { kind, from, to, at: now };
        s.attacks.push(attack);
        // Its parts, each at its time; an impact with no effect before it: all of it now.
        let larger = if ground::now().is_some_and(|f| f.ground.walk()) { 1.0 } else { BATTLE };
        let flat = ground::now().map_or(0.5, |f| if f.ground.walk() { f.ground.pitch.sin() } else { f.ground.pitch.sin().max(0.3) });
        let parts = attacks::parts(kind, a, b, larger, flat);
        let after = |t: f32| if landed { now } else { now + t as f64 };
        s.coming.extend(parts.iter().map(|&(part, t, waits)| Coming { attack, part, due: after(t), places: [a, b], waits: waits && !landed }));
        if let (true, Some(&(_, first, _))) = (sets_off, parts.iter().find(|p| p.0 == attacks::Part::Strike)) {
            // The barrel there goes off as the attack strikes; its own impact, later, is this blast.
            let blast = Attack { kind: attacks::BARREL, from: to, to, at: after(first) };
            if log {
                eprintln!("gorky17: mist: it sets off the barrel there, at {:.2} s", blast.at);
            }
            s.attacks.push(blast);
            s.coming.push(Coming { attack: blast, part: attacks::Part::Strike, due: blast.at, places: [b, b], waits: false });
        }
        s.coming.truncate(256);
    });
}

/// The frame's mist, after the 3D scene's bodies and their shadows (render/shadows/penumbra.rs,
/// `upload`): over the twin when its next pass opens.
pub fn pass() {
    if !here() {
        return;
    }
    let s = crate::state();
    let Some((target, Some(depths))) = s.ddraw.target_and_depth() else { return };
    let Some(found) = ground::now() else { return };
    let seconds = s.frame_time().as_secs_f64();
    let (strength, debug) = (s.ground_mist_strength, s.ground_mist_debug);
    let standing = crate::render::shadows::penumbra::standing();
    // Where each stands on the scenery: its depth there (on open stairs the ramp's, as between two steps the
    // floor far below is seen), before the renderer is borrowed. None for
    // feet outside the frame drawn: the game still tells the feet of who stands just beyond its edge.
    let (stairs, _) = crate::render::shadows::ramps::stairs();
    let seen_from = View::now();
    let under: Vec<Option<f32>> = standing.iter().map(|&(_, at, _)| {
        let inside = at[0] >= 0.0 && at[1] >= 0.0 && at[0] < crate::game::widescreen::active() as f32 && at[1] < 480.0;
        inside.then(|| crate::render::shadows::map::depth_for_shadows(&depths, &stairs, &seen_from, at[0] as u32, at[1] as u32))
    }).collect();
    let Some(m) = s.ddraw.metal.as_mut() else { return };
    STATE.with_borrow_mut(|state| {
        let Some((much, pace, way)) = state.misty else { return };
        if state.glow.as_ref().is_none_or(|g| g.key != found.key) {
            state.glow = Some(glow(found, state.water));
        }
        let glow = state.glow.as_ref().expect("made above");
        let view = View::now();
        let floors = ground::floors();
        let mut lit = lights::now();
        if state.landing {
            let (at, colour, reach) = LANDING;
            let [x, y] = found.ground.on_ground(found.size, at);
            // `params` takes a share of an attack's light.
            lit.truncate(lights::MOST - 1);
            lit.push(Light { place: [x, y, 0.0], colour: colour.map(|c| c / LIT), reach, shot: false, shocked: None });
        }
        let mut params = params(found, view, seconds * pace, (strength * much * STRENGTH).min(MOST), way, debug, &lit);
        params[183] = state.water.map_or(UNDER, |w| w.under);
        // The wake: of the shadow casters' feet (the characters) and of blasts, on the map's ground.
        let ground = found.ground;
        // The fluid counts in a walking map's pixels: a battle's picture shows all larger.
        let larger = if ground.walk() { 1.0 } else { BATTLE };
        let small = |p: [f32; 2]| [p[0] / larger, p[1] / larger];
        // A battle's enemies tread a wider or narrower path than a man, by the size of their bodies.
        let enemies: Vec<WorldObject> = standing.iter().map(|s| s.0).filter(|&who| !who.is_hero_class() && bridge::battle::Unit::of(who).is_some()).collect();
        state.girths.measure(&enemies, seconds);
        let mut feet: Vec<(WorldObject, [f32; 2], f32)> = standing.iter().map(|&(who, at, _)| (who, small(view.map_point(at)), state.girths.path(who))).collect();
        // Each character's depths are a little off the scenery's under it (`Runtime/Light.md`, "Shadow
        // maps"): by how much its feet are, so the shader can stand it on the ground. The ground as
        // fitted where the scenery under the feet is the ground (its depths come in steps, and feet
        // sway across them), else the scenery's own depth (a platform).
        // Eased over a moment, and from the fit to the scenery's own depth over a step and a half:
        // a switch between the two, or a depth step crossed, moved the mist on the legs at once.
        let follow = state.eased.map_or(1.0, |last| 1.0 - (-((seconds - last).clamp(0.0, 1.0) as f32) / STANDS).exp());
        state.eased = Some(seconds);
        if state.stands.len() > 4 * FEET {
            state.stands.clear();
        }
        for (i, (&(who, at, depth), &seen)) in standing.iter().zip(&under).take(FEET).enumerate() {
            let fitted = ground_under(found, floors.as_deref(), view, at, depth);
            // Feet outside the frame have no scenery to stand on there: the character keeps what it
            // had (the fitted ground if it was never seen). Read as the far depth, as no scenery is,
            // it stood a third of the depths' range under its feet, and the characters near it
            // inside the frame, who take a share of that, sank into the mist at the frame's edge.
            let now = seen.map(|seen| {
                let off = ((seen - fitted).abs() / found.step - 1.5) / 1.5;
                // Scenery well before the feet hides them (a wall the character stands behind): that is
                // not what it stands on.
                let hidden = seen < SCREEN_DEPTH * depth - HIDDEN * found.step;
                if hidden { fitted } else { fitted + (seen - fitted) * off.clamp(0.0, 1.0) }
            });
            // Its ground against the fitted ground there, which changes as it walks; a jump is a new place.
            let kept = state.stands.entry(who).or_insert(now.map_or(0.0, |now| now - fitted));
            if let Some(now) = now {
                *kept = if (now - fitted - *kept).abs() > 6.0 * found.step { now - fitted } else { *kept + (now - fitted - *kept) * follow };
            }
            let stands = fitted + *kept;
            if crate::state().log_shadow {
                eprintln!("gorky17: mist: stands {i} at {:.1},{:.1} depth {:.5} seen {seen:.5?} fitted {fitted:.5} kept {:.5}", at[0], at[1], SCREEN_DEPTH * depth, *kept);
            }
            params[108 + 4 * i..112 + 4 * i].copy_from_slice(&[at[0], at[1], stands - SCREEN_DEPTH * depth, stands]);
            params[104] = (i + 1) as f32;
        }
        // What moves the mist at once: the lights that come up strong (a blast the game draws without
        // an attack), the attacks' impacts, and the bodies that fall.
        let mut gusts: Vec<flow::Gust> = lights::bursts().iter().map(|&(place, strength)| flow::Gust::blast(small(ground.below(found.size, [place[0], place[1]])), strength)).collect();
        let flat = if ground.walk() { ground.pitch.sin() } else { ground.pitch.sin().max(0.3) };
        if state.wake.as_ref().is_none_or(|w| w.key() != found.key) {
            // The scenery that stands in the mist: in the fluid's way, and in the drift's.
            let started = std::time::Instant::now();
            let cell = flow::CELL * larger;
            let scenery = scenery(found, cell);
            // The drift's way over the ground, down the picture (the shader's `warp.zw` goes away from the camera).
            let ahead = scenery.drift([params[22], -params[23]], flat);
            let values = ahead.iter().flat_map(|v| ((v / flow::HELD * 32767.0) as i16).to_le_bytes()).collect();
            state.around = Some(Around { key: found.key, width: scenery.cols, height: scenery.rows, cell, values });
            if crate::state().log_shadow {
                eprintln!("gorky17: mist: scenery stands in {} of {} cells, found with the drift around it in {:.1} ms", scenery.solid.iter().filter(|s| **s).count(), scenery.solid.len(), started.elapsed().as_secs_f32() * 1000.0);
            }
            state.wake = Some(flow::Wake::new(found.key, scenery));
        }
        let (Some(wake), Some(around)) = (state.wake.as_mut(), state.around.as_ref()) else { return };
        if let Some(&(boat, at, _)) = feet.iter().find(|(who, ..)| who.is_named(DINGHY)) {
            // No walker (a moored one bobs), and who sits in it treads no mist while it is under way.
            let sails = boat.as_character().and_then(|b| b.walk_goal());
            let aboard = |place: [f32; 2]| (place[0] - at[0]).hypot((place[1] - at[1]) / flat) < BOAT;
            feet.retain(|&(who, place, _)| who != boat && !(sails.is_some() && aboard(place)));
            if let Some((x, y)) = sails {
                let way = [x as f32 / larger - at[0], (y as f32 / larger - at[1]) / flat];
                let first = state.course.is_none();
                let course = *state.course.get_or_insert(way.map(|v| v / way[0].hypot(way[1]).max(1.0)));
                let bow = [at[0] + course[0] * BOW, at[1] + (course[1] * BOW + BOW_NEARER) * flat];
                if first && debug == 9 {
                    eprintln!("gorky17: mist: the boat sails at map {:.0}, {:.0}, its way {course:.2?}", at[0], at[1]);
                }
                wake.part(flow::Bow { at: bow, reach: BOW_REACH, came: first.then(|| course.map(|v| v * BOAT_PACE)) });
            }
        }
        params[176..178].copy_from_slice(&[around.cell, GOES_AROUND * flow::HELD * around.cell]);
        // The parts of attacks whose time has come.
        let (due, later): (Vec<Coming>, Vec<Coming>) = std::mem::take(&mut state.coming).into_iter().partition(|c| c.due <= seconds);
        state.coming = later;
        if debug == 9 && !gusts.is_empty() {
            eprintln!("gorky17: mist: {} lights come up as blasts at {seconds:.2} s", gusts.len());
        }
        gusts.extend(due.iter().flat_map(|c| attacks::gusts(c.attack.kind, c.part, c.places[0], c.places[1], larger, flat)));
        gusts.extend(falls::gusts(found, view, seconds, larger, flat, &state.girths));
        if debug == 9 && seconds.fract() < 0.02 {
            let (fastest, carried, away, moving, flowing) = wake.state();
            if moving > 0 {
                eprintln!("gorky17: mist: fluid at {seconds:.2} s: fastest {fastest:.1}, carried {carried:.1}, away {away:.2}, {moving} cells not at rest, {flowing} flowing");
            }
        }
        let flow = match wake.frame(small(view.map_point(view.centre)), seconds, &feet, &gusts, flat) {
            true => {
                let [x, y, across, down] = wake.place();
                params[28..32].copy_from_slice(&[x * larger, y * larger, across / larger, down / larger]);
                params[37] = flow::REACH * larger;
                Some(wake.picture())
            }
            false => None,
        };
        let shadows = crate::render::shadows::map::for_mist();
        params[105] = shadows.is_some() as u8 as f32;
        params[106] = flow::CHURNED;
        crate::render::clouds::with_clouds(|clouds| m.mist_pass(target, &Frame { params, shadows, depths, glow, around, flow, floors: floors.as_deref(), clouds }));
    });
}

/// The ground's depth under feet at screen point `at`, `depth` from the camera, as fitted. On a walking map
/// it is the floor there, unless that is another one, far below or above the feet: a platform or a bridge is
/// no floor of the map's, and what the map shows past the frame's edge no measured depth puts right. Then it
/// is the ground the shadows' line has at the feet's depth.
fn ground_under(found: Found, floors: Option<&ground::Floors>, view: View, at: [f32; 2], depth: f32) -> f32 {
    let ground = floors.map_or_else(|| found.ground.depth(view, found.size, at), |f| f.at(view.map_point(at)));
    let line = crate::render::shadows::map::line_at(depth).filter(|line| found.ground.walk() && (ground - line).abs() > OTHER_FLOOR);
    line.unwrap_or(ground)
}

/// The frame's mist on the body fading out whose depths were just drawn (whole_fade.rs): `feet` as
/// shadows/map.rs finds them (`fading_light`). It stands on the ground as it did as a caster.
pub fn on_fading(feet: Option<(WorldObject, [f32; 2], f32)>) {
    if !here() {
        return;
    }
    let stands = feet.zip(ground::now()).map(|((who, at, depth), found)| {
        let view = View::now();
        let fitted = ground_under(found, ground::floors().as_deref(), view, at, depth);
        let stands = fitted + STATE.with_borrow(|s| s.stands.get(&who).copied().unwrap_or(0.0));
        [at[0], at[1], stands - SCREEN_DEPTH * depth, stands]
    });
    if let Some(m) = crate::state().ddraw.metal.as_mut() {
        m.own_mist(stands);
    }
}

/// The shader's parameters, its patterns as they are after `seconds` at a pace of 1.
fn params(found: Found, view: View, seconds: f64, strength: f32, way: f32, debug: u32, lit: &[Light]) -> Params {
    let g = &found.ground;
    let (sin, cos) = g.pitch.sin_cos();
    let d = drift(seconds);
    let far = drifted(seconds);
    let along = over_ground(way, sin);
    let mut p = [0.0; 184];
    // The lumps go with the wide wisps and rise slowly through the mist.
    // Each offset is a whole pattern's turn from its own count of the way gone: one made from
    // another's turned-over share jumped whenever that one turned over.
    let turn = |v: f64| v.rem_euclid(1.0) as f32;
    p[172..176].copy_from_slice(&[turn(far[0][0] / 1.3 * FINE), turn(far[0][1] * 2.0), turn(seconds * RISES), FINE as f32]);
    // What bends the wisps is looked up a second time, turned and 0.6 as far along.
    p[178..180].copy_from_slice(&[turn(0.37 - 0.6 * far[2][1]), turn(0.37 - 0.6 * far[2][0])]);
    // The swell: waves of height that run through the mist ahead of its drift.
    p[180..184].copy_from_slice(&[turn(far[0][0] / 1.3 * SWELL[0] * SWELL[1]), turn(seconds * SWELL[2]), if g.walk() { 1.0 } else { BATTLE }, UNDER]);
    p[..40].copy_from_slice(&[
        view.camera[0] as f32, view.camera[1] as f32, view.centre[0], view.centre[1],
        found.size[0], found.size[1], view.pull(), if g.walk() { 2.0 } else { 1.0 },
        g.z0, g.height, g.focal.max(1.0), g.rise,
        sin, cos, 1.0 / g.unit().max(1e-6), CELL as f32,
        d[0][0], d[0][1], d[1][0], d[1][1],
        d[2][0], d[2][1], along[0], along[1],
        strength, g.tall(HEIGHT), 0.75 * g.step_up(found.step), debug as f32,
        0.0, 0.0, 0.0, 0.0,
        NIGHT[0], NIGHT[1], NIGHT[2], PAINTED,
        lit.len().min(lights::MOST) as f32, flow::REACH, HIDES, 1.2 * found.step,
    ]);
    p[107] = stretch(sin, g.walk());
    for (i, l) in lit.iter().take(lights::MOST).enumerate() {
        p[40 + 4 * i..44 + 4 * i].copy_from_slice(&[l.place[0], l.place[1], l.place[2], 1.0 / (l.reach * l.reach).max(1e-12)]);
        p[72 + 4 * i..75 + 4 * i].copy_from_slice(&l.colour.map(|c| c * LIT));
    }
    p
}

/// The way over the ground (across and away from the camera, 1 long) of a way on screen in degrees, seen by a
/// camera with this sine of its pitch: what goes away from it goes up the picture, foreshortened.
pub fn over_ground(way: f32, sin: f32) -> [f32; 2] {
    let (up, across) = way.to_radians().sin_cos();
    let along = [across, up / sin.max(0.1)];
    let length = along[0].hypot(along[1]);
    along.map(|v| v / length)
}

/// The scale of the mist's patterns away from the camera, as a share of that across the picture: a
/// battle's low camera (the sine of its pitch) sees them as deep as a steeper one would, and once more by as
/// much, as each line of sight goes through more of them.
fn stretch(sin: f32, walk: bool) -> f32 {
    if walk { 1.0 } else { (sin / STEEP).powi(2).clamp(STRETCHED, 1.0) }
}

/// How far each of the three patterns (the wide wisps, the fine ones, what bends them) has gone
/// along the drift and slid across it at `seconds`, in its own periods (the shader's scales along
/// the drift: 1.3, 3.0 and 0.45).
fn drift(seconds: f64) -> [[f32; 2]; 3] {
    drifted(seconds).map(|d| d.map(|v| v.rem_euclid(1.0) as f32))
}

/// The same, not turned over at each whole period.
fn drifted(seconds: f64) -> [[f64; 2]; 3] {
    // The pace's swell and ebb, summed up: the way gone is uneven, and never turns back.
    let gone = SPEED * (seconds + GUSTS.iter().map(|(share, turns)| -share * (std::f64::consts::TAU * turns * seconds).cos() / (std::f64::consts::TAU * turns)).sum::<f64>());
    std::array::from_fn(|i| [-gone * PACES[i] * [1.3, 3.0, 0.45][i], seconds * CHANGES[i]])
}

/// The sides of the lumps' pattern, which repeats: across, along and up.
pub const DETAIL: [usize; 3] = [64, 64, 32];

/// The lumps' pattern (a byte a point, `DETAIL` a side, level by level): noise of three sizes in
/// space, each half as large and half as strong as the one before.
pub fn detail() -> Vec<u8> {
    let lattice = |x: usize, y: usize, z: usize, seed: u32| {
        let mut h = (x as u32).wrapping_mul(0x9e37_79b1) ^ (y as u32).wrapping_mul(0x85eb_ca77) ^ (z as u32).wrapping_mul(0x27d4_eb2f) ^ seed.wrapping_mul(0xc2b2_ae3d);
        h = (h ^ h >> 15).wrapping_mul(0x2c1b_3c6d);
        h = (h ^ h >> 12).wrapping_mul(0x297a_2d39);
        (h ^ h >> 15) as f32 / u32::MAX as f32
    };
    let ease = |t: f32| t * t * (3.0 - 2.0 * t);
    let [w, h, d] = DETAIL;
    let mut sums = vec![0.0f32; w * h * d];
    for size in 0..3u32 {
        let cells = 4usize << size;
        let (wide, deep) = (w / cells, d / cells);
        for (i, sum) in sums.iter_mut().enumerate() {
            let (x, y, z) = (i % w, i / w % h, i / (w * h));
            let (cx, cy, cz) = (x / wide, y / wide, z / deep);
            let (tx, ty, tz) = (ease((x % wide) as f32 / wide as f32), ease((y % wide) as f32 / wide as f32), ease((z % deep) as f32 / deep as f32));
            let at = |dx: usize, dy: usize, dz: usize| lattice((cx + dx) % cells, (cy + dy) % cells, (cz + dz) % cells, size);
            let level = |dz: usize| {
                let (top, bottom) = (at(0, 0, dz) + (at(1, 0, dz) - at(0, 0, dz)) * tx, at(0, 1, dz) + (at(1, 1, dz) - at(0, 1, dz)) * tx);
                top + (bottom - top) * ty
            };
            *sum += (level(0) + (level(1) - level(0)) * tz) * 0.5f32.powi(size as i32 + 1);
        }
    }
    let (low, high) = sums.iter().fold((f32::MAX, f32::MIN), |(l, h), &v| (l.min(v), h.max(v)));
    sums.iter().map(|v| ((v - low) / (high - low) * 255.0) as u8).collect()
}

/// The painted light over a map: its cells' mean linear colours, blurred.
fn glow(found: Found, water: Option<&Water>) -> Glow {
    let (width, height) = (found.size[0] as usize, found.size[1] as usize);
    let (cols, rows) = (width.div_ceil(CELL), height.div_ceil(CELL));
    let mut cells = vec![[0.0f32; 3]; cols * rows];
    let mut painted = vec![[0.0f32; 3]; cols * rows];
    let mut wet = vec![0.0f32; cols * rows];
    let floors = ground::floors();
    // A strip of cells at a time (a large map's copy is tens of megabytes), every other pixel each way.
    for row in 0..rows {
        let (top, bottom) = (row * CELL, ((row + 1) * CELL).min(height));
        let (colours, depths) = map_part([0, top, width, bottom]);
        for y in (top..bottom).step_by(2) {
            for x in (0..width).step_by(2) {
                let colour = colours[(y - top) * width + x];
                let c = linear(colour);
                let cell = &mut cells[row * cols + x / CELL];
                (0..3).for_each(|k| cell[k] += c[k]);
                painted[row * cols + x / CELL][0] += (colour != 0) as u8 as f32;
                // Black under the ground is water where the location has any.
                let low = water.is_some() && colour == 0 && {
                    let depth = depths[(y - top) * width + x];
                    let ground = floors.as_ref().map_or(found.ground, |f| f.ground(found.ground, [x as f32, y as f32]));
                    depth != u16::MAX && ground.place_on_map(found.size, [x as f32, y as f32], depth as f32 / 65535.0)[2] < -found.ground.tall(HEIGHT)
                };
                wet[row * cols + x / CELL] += low as u8 as f32;
            }
        }
    }
    for (i, cell) in cells.iter_mut().enumerate() {
        let w = (width - i % cols * CELL).min(CELL).div_ceil(2);
        let h = (height - i / cols * CELL).min(CELL).div_ceil(2);
        cell.iter_mut().for_each(|v| *v /= (w * h) as f32);
        painted[i][0] /= (w * h) as f32;
        wet[i] /= (w * h) as f32;
    }
    if let Some(water) = water {
        // Mist lies over the water, in the light there.
        let void = if water.void { outside(&painted.iter().map(|p| p[0] < 0.5).collect::<Vec<_>>(), cols) } else { vec![false; cols * rows] };
        let open = if water.gaps { vec![true; cols * rows] } else { open(&wet.iter().map(|&w| w > 0.5).collect::<Vec<_>>(), cols) };
        for i in (0..cols * rows).filter(|&i| !void[i] && open[i]) {
            (0..3).for_each(|k| cells[i][k] += wet[i] * water.light[k]);
            painted[i][0] += wet[i];
        }
    }
    blur(&mut cells, cols, BLUR);
    blur(&mut painted, cols, 1);
    let values = cells.iter().zip(&painted).flat_map(|(c, p)| [c[0].sqrt(), c[1].sqrt(), c[2].sqrt(), p[0]].map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8)).collect();
    Glow { key: found.key, width: cols, height: rows, values }
}

/// Which of the black cells (`cols` a row) are the void around the scenery: those joined to the
/// picture's edge through black ones, side to side.
fn outside(black: &[bool], cols: usize) -> Vec<bool> {
    let rows = black.len() / cols.max(1);
    let mut found = vec![false; black.len()];
    let edge = |i: usize| i % cols == 0 || i % cols == cols - 1 || i / cols == 0 || i / cols == rows - 1;
    let mut next: Vec<usize> = (0..black.len()).filter(|&i| black[i] && edge(i)).collect();
    while let Some(i) = next.pop() {
        if std::mem::replace(&mut found[i], true) {
            continue;
        }
        let (x, y) = (i % cols, i / cols);
        let around = [(x > 0).then(|| i - 1), (x + 1 < cols).then(|| i + 1), (y > 0).then(|| i - cols), (y + 1 < rows).then(|| i + cols)];
        next.extend(around.into_iter().flatten().filter(|&n| black[n] && !found[n]));
    }
    found
}

/// The cells (`cols` a row) of open water and its rim: those within three of one that is wet with
/// all eight around it, as none in a narrow gap is.
fn open(wet: &[bool], cols: usize) -> Vec<bool> {
    let rows = wet.len() / cols.max(1);
    let mut found = vec![false; wet.len()];
    for y in 1..rows.saturating_sub(1) {
        for x in 1..cols.saturating_sub(1) {
            if (y - 1..=y + 1).all(|y| wet[y * cols + x - 1..=y * cols + x + 1].iter().all(|&w| w)) {
                for y in y.saturating_sub(3)..=(y + 3).min(rows - 1) {
                    found[y * cols + x.saturating_sub(3)..=y * cols + (x + 3).min(cols - 1)].fill(true);
                }
            }
        }
    }
    found
}

/// Where the scenery stands in the mist over a map (flow.rs), in cells of `cell` map pixels: the cells under what rises out of
/// the mist. Every point of a wall lies over its foot and every point of a crate's top over the
/// ground it stands on, so a few points over a cell make it solid.
fn scenery(found: Found, cell: f32) -> flow::Scenery {
    let (width, height) = (found.size[0] as usize, found.size[1] as usize);
    let (cols, rows) = ((width as f32 / cell).ceil() as usize, (height as f32 / cell).ceil() as usize);
    let out = STANDS_OUT * found.ground.tall(HEIGHT);
    let floors = ground::floors();
    let mut over = vec![0u8; cols * rows];
    // A strip at a time (a large map's copy is tens of megabytes), every other pixel each way.
    for top in (0..height).step_by(16) {
        let bottom = (top + 16).min(height);
        let (colours, depths) = map_part([0, top, width, bottom]);
        for y in (top..bottom).step_by(2) {
            for x in (0..width).step_by(2) {
                let (colour, depth) = (colours[(y - top) * width + x], depths[(y - top) * width + x]);
                if colour == 0 || depth == u16::MAX {
                    continue;
                }
                // Over its own floor, on a map that has several.
                let ground = floors.as_ref().map_or(found.ground, |f| f.ground(found.ground, [x as f32, y as f32]));
                let place = ground.place_on_map(found.size, [x as f32, y as f32], depth as f32 / 65535.0);
                if place[2] > out {
                    let below = found.ground.below(found.size, [place[0], place[1]]);
                    if below[0] >= 0.0 && below[1] >= 0.0 && below[0] < width as f32 && below[1] < height as f32 {
                        let over = &mut over[(below[1] / cell) as usize * cols + (below[0] / cell) as usize];
                        *over = over.saturating_add(1);
                    }
                }
            }
        }
    }
    // A few points over a cell, as many as a sixth of those looked at in it.
    let few = ((cell * cell / 24.0) as u8).max(2);
    let solid: Vec<bool> = over.iter().map(|&n| n >= few).collect();
    flow::Scenery { cols, rows, solid }
}

pub(super) fn linear(p: u16) -> [f32; 3] {
    let part = |v: u16, most: f32| (v as f32 / most).powi(2); // near enough to gamma 2.2
    [part(p >> 11, 31.0), part(p >> 5 & 63, 63.0), part(p & 31, 31.0)]
}

/// Each cell the mean of those within `reach` of it, across then down, three times: near a Gaussian.
pub(super) fn blur(cells: &mut [[f32; 3]], cols: usize, reach: usize) {
    let rows = cells.len() / cols.max(1);
    for (along, across, step, skip) in [(cols, rows, 1, cols), (rows, cols, cols, 1)] {
        for _ in 0..3 {
            let from = cells.to_vec();
            for line in 0..across {
                for i in 0..along {
                    let (first, last) = (i.saturating_sub(reach), (i + reach).min(along - 1));
                    let mut sum = [0.0f32; 3];
                    for k in first..=last {
                        let c = from[line * skip + k * step];
                        (0..3).for_each(|n| sum[n] += c[n]);
                    }
                    cells[line * skip + i * step] = sum.map(|v| v / (last - first + 1) as f32);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_misty_location_has_its_ground() {
        for (i, (name, much, pace, _)) in MIST.iter().enumerate() {
            assert!(MIST[i + 1..].iter().all(|(n, ..)| n != name), "{name} twice");
            assert!(*much > 0.0 && *much <= SILOS, "{name}");
            assert!(*pace > 0.0 && *pace <= IN_PORT, "{name}");
            ground::background_loaded(name.as_bytes());
            assert_eq!(ground::name(), Some(*name));
        }
        assert!(WATER.iter().all(|(w, _)| MIST.iter().any(|(n, ..)| n == w)));
        // A small room has floating dust instead (dust.rs).
        assert!(MIST.iter().all(|(n, ..)| !crate::render::dust::ROOMS.contains(n)));
    }

    #[test]
    fn no_pattern_jumps_as_another_turns_over() {
        // Every offset the shader gets moves on by a small share of a period from frame to frame,
        // also where a pattern's count of periods turns over.
        let found = Found { key: 1, size: [1600.0, 640.0], ground: ground::Ground { z0: 0.5, rise: 400.0, pitch: 0.5, ..Default::default() }, step: 1.0 / 256.0 };
        let view = View { camera: [0, 0], centre: [320.0, 240.0], zoom: 1.0 };
        let at = |seconds: f64| params(found, view, seconds, 1.0, WAY, 0, &[]);
        let mut before = at(0.0);
        for i in 1..40_000 {
            let now = at(i as f64 * 0.05);
            for k in [16, 17, 18, 19, 20, 21, 172, 173, 174, 178, 179, 180, 181] {
                let step = (now[k] - before[k] + 1.5f32).rem_euclid(1.0) - 0.5;
                assert!(step.abs() < 0.02, "offset {k} at {i}: {} to {}", before[k], now[k]);
            }
            before = now;
        }
    }

    #[test]
    fn only_a_battles_low_camera_stretches_the_patterns() {
        let of = |degrees: f32, walk| stretch(degrees.to_radians().sin(), walk);
        assert_eq!((of(30.0, true), of(48.0, false)), (1.0, 1.0));
        assert!((of(34.0, false) - 1.0).abs() < 0.001);
        assert!(of(26.0, false) < 0.7 && of(21.0, false) < of(26.0, false));
        assert_eq!(of(8.2, false), STRETCHED);
    }

    #[test]
    fn the_drift_never_turns_back() {
        let mut before = drift(0.0)[0][0];
        for i in 1..4000 {
            let now = drift(i as f64 * 0.05)[0][0];
            // Along the drift the offset falls, around 1 to 0.
            let step = (before - now + 1.0f32).rem_euclid(1.0);
            assert!(step < 0.01, "{i}: {before} to {now}");
            before = now;
        }
    }

    #[test]
    fn the_lumps_repeat_without_a_seam() {
        let p = detail();
        let [w, h, d] = DETAIL;
        let gap = |a: usize, b: usize| (p[a] as i32 - p[b] as i32).abs();
        let inside = (0..w * h * d).filter(|i| i % w != 0).map(|i| gap(i, i - 1)).max().unwrap();
        let across = (0..h * d).map(|r| gap(r * w, r * w + w - 1)).max().unwrap();
        let up = (0..w * h).map(|i| gap(i, i + (d - 1) * w * h)).max().unwrap();
        assert!(across <= inside + 2 && up <= 3 * inside, "{inside} {across} {up}");
    }

    #[test]
    fn water_is_told_from_the_void_and_from_gaps() {
        // A void at the left edge, a basin with scenery all around it, and a gap one cell wide.
        let rows = ["##.........", "##.####..#.", "##.####..#.", "##.####..#.", "##........."];
        let black: Vec<bool> = rows.iter().flat_map(|r| r.bytes().map(|b| b == b'#')).collect();
        let (void, open) = (outside(&black, 11), open(&black, 11));
        assert!((0..black.len()).all(|i| void[i] == (i % 11 < 2)));
        assert!(open[2 * 11 + 4] && open[11 + 6] && !open[2 * 11 + 9]);
    }

    #[test]
    fn light_spreads_beyond_its_pool() {
        let mut cells = vec![[0.0f32; 3]; 30 * 30];
        cells[15 * 30 + 15] = [1.0; 3];
        blur(&mut cells, 30, BLUR);
        let sum: f32 = cells.iter().map(|c| c[0]).sum();
        assert!((sum - 1.0).abs() < 1e-3 && cells[15 * 30 + 15][0] < 0.1 && cells[15 * 30 + 19][0] > 0.0);
    }
}

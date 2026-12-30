//! depth_of_field.rs: what lies nearer or further than the characters goes a little out of focus, as
//! before a film camera (Direct3D on Metal only; `Runtime/DepthOfField.md`; `--no-depth-of-field`
//! turns it off). The original's picture is sharp everywhere.
//!
//! **The zone:** the lens is not sharp at one distance but over a zone of them (`Zone`), so the player
//! can always read the fight. It starts from every character in the picture and comes in toward its middle
//! (`Focus::lean`), blurring no one by more than `LEANS`. While an attack plays
//! (game/battle/attack_focus.rs) it closes in on the attacker, those it hits and the square aimed at, and
//! the lens opens further. What gets sharp does so quickly, what blurs does so slowly (`Focus::follow`), but
//! an attack's focus leaves gradually as a whole (`EASES`), or along with the view when that moves on. Another
//! attack under way gets sharp at once meanwhile, and only what it doesn't need blurs that gradually.
//!
//! **The mouse:** while its cursor shows, the player is in control and no attack plays, the zone comes in toward the place
//! pointed at instead, which gets sharp itself. It follows slowly, so it doesn't jump over each crate the
//! mouse passes. A character pointed at is sharp whole (`Focus::keep`), not the ground seen behind it.
//!
//! **Two depths:** the painted scenery's differ from the characters' by a line that is each battle's own
//! (`shadows/map.rs`, `scenery_line`). All distances here are the characters'; the scenery's are taken there
//! first (`Way::painted`), or the ground under the characters would be out of focus with them sharp.
//!
//! **Without perspective** (`Way::walk`) the picture's rows alone are the distance, and what is higher or lower than
//! the characters blurs by that apart (`Zone::heights`). The hero the player walks with is always sharp
//! (`Focus::keep`).
//!
//! **The frame's edges** blur too: the sides of a fight are as far off as its middle, so distance alone would leave
//! them sharp. It is a band along them (`Focus::middle`), which spares those in an attack.
//!
//! **The lens** (`gain`): a location's depths are distances from its camera, but how far they reach
//! differs several times over between the battles' cameras, high above a street or low in a hall. The
//! same lens would do nothing in one and smear the other, so it is made for each picture by how
//! far what it shows of the scenery reaches (`reach`), and anew as the view scrolls.
//!
//! **The blur** (renderer/depth_of_field.rs, depth_of_field.metal) comes after the scene and all that burns
//! and bleeds in it, before the game's late effects, texts and interface, which stay sharp.

use std::cell::RefCell;
use std::collections::HashMap;

use bridge::battle::{BATTLE_RUNNING, ENEMY_TURN_RUNNING, PANEL_SHOWN};
use bridge::input::{MOUSE_X, MOUSE_Y};
use bridge::models::{PERSPECTIVE, PERSPECTIVE_SCALE, VIEW_TRANSFORM};
use bridge::panel::{ITEM_LIST_OPEN, STATS_OPEN, WEAPON_SKILLS_OPEN};
use bridge::program::{CURRENT_SCREEN, SCREEN_LOCATION};
use bridge::renderer::{PROJECTION_HEIGHT, PROJECTION_WIDTH};
use bridge::world::WorldObject;

use crate::game::battle::attack_focus::{self, Fight};
use crate::game::battle::unit_cards::grid_on_map;
use crate::game::motion::characters;
use crate::platform::mac::cursor;
use crate::render::background_plane::{map_for_light, map_part};
use crate::render::ground;
use crate::render::shadows::map::{Line, SCREEN_DEPTH, scenery_line, screen_to_camera, to_picture};
use crate::render::shadows::penumbra;
use crate::render::zoom::View;

/// How far out of focus the lens draws what lies as far off as the picture reaches (game pixels, a
/// point's radius, at `depth-of-field-strength` 1): while the player looks around, and during an attack.
const CALM: f32 = 3.0;
const FIGHT: f32 = 4.0;
/// The most, however far off: past it a wall close before the camera would be a smear.
const MOST: f32 = 5.0;
/// How strong the lens is on a walking map, as a share: the player looks for ways and things all over it.
/// And the blur toward the frame's edges there: the view keeps the party in the middle.
const WALK: f32 = 0.6;
const WALK_EDGES: f32 = 1.8;
/// The logarithm of the furthest distance over the nearest, between which the lens is made for the
/// picture's own (`reach`). Under it a camera sees nearly one distance and has little to blur; above it
/// the furthest is a small part of the picture.
const REACH: [f32; 2] = [0.04, 0.6];
/// Room around a character in the zone, as a share of its height: for its width, and the claws and
/// weapons it reaches out.
const ROOM: f32 = 0.08;
/// How fast the zone takes in what is to get sharp, and leaves what is to blur, and how fast the
/// lens opens and closes (shares of the way left a second).
const SHARPENS: f32 = 11.0;
const BLURS: f32 = 4.0;
const OPENS: f32 = 5.0;
const CLOSES: f32 = 2.5;
/// How long the focus takes to leave an attack, starting and ending gently (seconds).
const EASES: f32 = 1.6;
/// How much of the way to its middle, or to the place pointed at, the zone's ends come while no attack plays, and the most that may blur a
/// character at one of them (game pixels, before the lens's soft start takes most of it off).
const LEAN: f32 = 0.7;
const LEANS: f32 = 0.5;
/// The same for the heights' ends, when something higher or lower than everyone is pointed at.
const HEIGHT_LEANS: f32 = 1.3;
/// The blur toward the frame's edges, as a share of how far the lens is open: the middle stays clear of it, by this
/// share of the frame each way, it leans this much of the way to the mouse, and past the clear part
/// the blur is whole after this share of half the frame.
const EDGES: f32 = 0.5;
const CLEAR: f32 = 0.7;
const FRAME_LEAN: f32 = 0.12;
const FADES: f32 = 0.36;
/// How fast the focus follows the mouse, and how fast it starts and stops doing so (as the above).
const LOOKS: f32 = 3.0;
const HEEDS: f32 = 2.0;
/// How fast the lens is made for another part of the map as the view scrolls (as the above).
const REFITS: f32 = 2.0;
/// Map pixels between the points the scenery's depths are taken at, and the row the battle panel starts at.
const CELL: usize = 16;
const PANEL: f32 = 410.0;
/// A gap between two frames after which the focus is set anew (seconds), and how long a character that
/// is no longer drawn whole (killed by the hit) keeps its place in the zone.
const GAP: f64 = 0.5;
const REMEMBERED: f64 = 4.0;
/// The distance a walking map is taken to be seen from, in map pixels: one with no perspective has none
/// of its own. Most battles are seen from 1500 to 5000 of theirs.
const FROM: f32 = 3000.0;

/// How much of what a height brings nearer to the camera counts on such a map (`Way::rise`).
const RISES: f32 = 0.7;
/// How far under a character's feet the painted ground may lie to count as what it stands on, as a share of its height.
const UNDER: f32 = 0.75;
/// The height, as a distance on such a map, of what is as tall in the picture as a step of the ground
/// away from the camera: the tangent over the cosine of its pitch, 30 degrees (render/ground.rs).
const WALK_TALL: f32 = 2.0 / 3.0;

/// Distances from the camera, nearest and furthest.
type Span = [f32; 2];
/// A part of the frame: left, top, right, bottom (game pixels).
type Frame = [f32; 4];

/// Where something is: how far off, and where in the frame.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Place {
    span: Span,
    /// How high its lowest and highest are (`Way::high`).
    heights: Span,
    frame: Frame,
}

impl Place {
    fn and(self, o: Place) -> Place {
        let ([a, b, c, d], [e, f, g, h]) = (self.frame, o.frame);
        let join = |a: Span, b: Span| [a[0].min(b[0]), a[1].max(b[1])];
        Place { span: join(self.span, o.span), heights: join(self.heights, o.heights), frame: [a.min(e), b.min(f), c.max(g), d.max(h)] }
    }
}

/// What the mouse points at: the logarithm of its distance, its height, and where in the frame.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Pointed {
    distance: f32,
    height: f32,
    at: [f32; 2],
}

/// The distance from the camera of what is seen on row `y` (game pixels) at depth `z`:
/// `at + down * y + deep * z`, in any unit (only shares of distances count).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Way {
    at: f32,
    down: f32,
    deep: f32,
    /// How high what is at depth `z` is on a walking map, as a share of the distance: `rise[0] + rise[1] * z`.
    rise: [f32; 2],
    /// The characters' depth where the scenery's is `z`: `line[0] + line[1] * z` (`painted`).
    line: [f32; 2],
}

impl Way {
    /// In perspective the depth is the distance, and the scenery's depths lie on `line` with the characters'.
    fn depth(line: Line) -> Way {
        let scale = SCREEN_DEPTH / line.slope;
        Way { at: 0.0, down: 0.0, deep: 1.0, rise: [0.0; 2], line: [-line.offset * scale, scale] }
    }

    /// A walking map's depths are heights over a flat floor (render/ground.rs). With no perspective one takes for near
    /// what is near in the picture, so its rows alone tell the distance, and the height counts apart: by
    /// the distance a camera would see, a roof was as far off as ground at the picture's other end.
    fn walk(ground: ground::Ground, view: View) -> Way {
        let (sin, cos) = ground.pitch.sin_cos();
        let up = RISES * ground.rise * (cos / sin + sin / cos) / FROM;
        // The map's row at the picture's middle is `FROM` away, on the floor.
        let down = -(1.0 + view.pull()) * cos / sin;
        Way { at: FROM - view.centre[1] * down, down, deep: 0.0, rise: [ground.z0 * up, -up], line: [0.0, 1.0] }
    }

    /// The depth a character would have where the scenery's is `z`.
    fn painted(&self, z: f32) -> f32 {
        self.line[0] + self.line[1] * z
    }

    fn high(&self, z: f32) -> f32 {
        self.rise[0] + self.rise[1] * z
    }

    fn of(&self, y: f32, z: f32) -> f32 {
        (self.at + self.down * y + self.deep * z).max(1e-4)
    }
}

/// What is sharp, as logarithms of the nearest and furthest distance, the part of the frame that stays
/// clear of the blur toward its edges, and how far the lens is open.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Zone {
    span: Span,
    /// The lowest and highest that are sharp.
    heights: Span,
    frame: Frame,
    open: f32,
}

/// The shader's `DepthOfField`, but for what the renderer adds.
#[derive(Clone, Copy, Debug)]
pub struct Params {
    pub way: [f32; 3],
    /// The characters' depth where the scenery's is 0, and by how much it grows with that; None where they are the same.
    pub line: Option<[f32; 2]>,
    pub span: Span,
    /// The height of depth 0 and by how much it grows with the depth, and the lowest and highest that are sharp.
    pub rise: [f32; 4],
    /// The ground's depth, where nothing is painted (`floor`); the third number 0 where it isn't known.
    pub floor: [f32; 4],
    /// Game pixels a point is blurred by for each share of its distance it lies off the zone, and the most.
    pub gain: f32,
    pub most: f32,
    /// The part of the frame clear of the blur toward its edges; that blur in game pixels, and 1 over how far
    /// past the clear part it is whole, each way.
    pub frame: [f32; 4],
    pub edges: [f32; 3],
}

impl Params {
    /// The most a character at `place` is blurred by (game pixels), as the shader works it out: for the log.
    fn blur(&self, place: Place) -> f32 {
        let off = |d: f32| if d > self.span[1] { 1.0 - self.span[1] / d } else { (1.0 - self.span[0] / d).min(0.0).abs() };
        let up = (place.heights[1] - self.rise[3]).max(self.rise[2] - place.heights[0]).max(0.0);
        let far = off(place.span[0]).max(off(place.span[1])).hypot(up) * self.gain;
        // Its middle column: `frame` has room to its sides.
        let x = 0.5 * (place.frame[0] + place.frame[2]);
        let past = [(self.frame[0] - x).max(x - self.frame[2]).max(0.0) * self.edges[1], (self.frame[1] - place.frame[1]).max(place.frame[3] - self.frame[3]).max(0.0) * self.edges[2]];
        let t = past[0].hypot(past[1]).min(1.0);
        (far * far / (far + 0.4)).hypot(self.edges[0] * t * t * (3.0 - 2.0 * t)).min(self.most)
    }
}

/// The depths of a map (its key) at every `CELL`th pixel each way, `cols` a row.
struct Scenery {
    key: u64,
    cols: usize,
    depths: Vec<u16>,
}

struct Focus<W = WorldObject> {
    zone: Option<Zone>,
    /// How long the focus has been leaving the last attack; None once it has left (`EASES`).
    leaving: Option<f32>,
    /// The attacks under way a frame ago: the attacker and the square aimed at (`left`).
    fights: Vec<(Option<W>, (i32, i32))>,
    /// The map point in the picture's middle and the zoom, a frame ago (`passed`).
    view: Option<([f32; 2], f32)>,
    at: f64,
    scenery: Option<Scenery>,
    /// The place pointed at as the focus follows it, and how much it counts (0 to 1).
    look: Option<(Pointed, f32)>,
    /// How far the picture reaches (`reach`), as the lens is made for now.
    reach: f32,
    /// How far off the map's corner was (`moved`).
    corner: f32,
    /// Where each character last was, and when.
    seen: HashMap<W, (Place, f64)>,
}

impl<W> Default for Focus<W> {
    fn default() -> Focus<W> {
        Focus { zone: None, leaving: None, fights: Vec::new(), view: None, at: 0.0, scenery: None, look: None, reach: 0.0, corner: 0.0, seen: HashMap::new() }
    }
}

thread_local! {
    static FOCUS: RefCell<Focus> = RefCell::new(Focus::default());
}

/// Whether the player has it on.
pub fn wanted() -> bool {
    let s = crate::state();
    s.depth_of_field && s.depth_of_field_strength > 0.0 && s.direct3d
}

/// A location's background was loaded (background_plane.rs).
pub fn background_loaded() {
    FOCUS.with_borrow_mut(|f| *f = Focus::default());
    attack_focus::forget();
}

/// The logarithm of the furthest distance a picture shows over the nearest, without the tenth at either
/// end: a gap in a wall or a post close to the camera says nothing of the whole.
fn reach(mut distances: Vec<f32>) -> f32 {
    if distances.len() < 16 {
        return REACH[1];
    }
    distances.sort_unstable_by(f32::total_cmp);
    let at = |share: f32| distances[((distances.len() - 1) as f32 * share) as usize].max(1e-4);
    (at(0.9) / at(0.1)).ln()
}

/// The blur for each share of its distance a point lies off the zone, for a picture that reaches so
/// far (`reach`): the furthest gets the same in all, from a zone in the middle.
fn gain(reach: f32) -> f32 {
    1.0 / (1.0 - (-0.6 * reach.clamp(REACH[0], REACH[1])).exp())
}

/// The span with room around it for a character `tall` (in distances from the camera) whose feet and head are
/// at the distances `ends`.
fn room(ends: [f32; 2], tall: f32) -> Span {
    let (near, far) = (ends[0].min(ends[1]), ends[0].max(ends[1]));
    [(near - ROOM * tall).max(0.3 * near), far + ROOM * tall]
}

/// How tall a character is whose feet and head are at `body` in camera space, measured along the way
/// the camera looks: that space is stretched, each of its axes by its own row of the view.
fn tall(body: [[f32; 3]; 2], view: [f32; 9]) -> f32 {
    let row = |r: usize| view[3 * r..3 * r + 3].iter().map(|v| v * v).sum::<f32>().sqrt().max(1e-6);
    (0..3).map(|r| ((body[1][r] - body[0][r]) / row(r)).powi(2)).sum::<f32>().sqrt() * row(2)
}

/// How much of its way the focus has gone, `t` seconds after it began to leave an attack.
fn eased(t: f32) -> f32 {
    let t = (t / EASES).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

impl<W: Copy + Eq + std::hash::Hash> Focus<W> {
    /// The attacks `fights` are under way now: when one of a frame ago is over, the focus begins to leave it.
    fn left(&mut self, fights: &[(Fight<W>, Option<Place>)]) {
        let now: Vec<_> = fights.iter().map(|(fight, _)| (fight.who.first().copied(), fight.square)).collect();
        if self.fights.iter().any(|fight| !now.contains(fight)) {
            self.leaving = Some(0.0);
        }
        self.fights = now;
    }

    /// The zone goes on toward `goal`, an attack's or not, for `seconds`.
    fn follow(&mut self, goal: Zone, attack: bool, seconds: f32) -> Zone {
        let Some(was) = self.zone else {
            self.zone = Some(goal);
            self.leaving = None;
            return goal;
        };
        // Leaving an attack: the share of the way left that keeps to the curve, also when the goal moves.
        let curve = self.leaving.map(|t| (eased(t), eased(t + seconds))).map(|(from, to)| (to - from) / (1.0 - from).max(1e-6));
        self.leaving = self.leaving.map(|t| t + seconds).filter(|&t| t < EASES);
        // Another attack gets sharp and opens the lens at once: only what blurs keeps to the curve then.
        let part = |rate: f32, blurs: bool| {
            let leaves = curve.filter(|_| blurs || !attack);
            let usual = |rate: f32| 1.0 - (-rate * seconds).exp();
            // No faster than anything gets sharp: near its end the curve would jump after a goal that moves.
            leaves.map_or(usual(rate), |share| share.min(usual(SHARPENS)))
        };
        // An end that moves outward takes something in.
        let end = |was: f32, goal: f32, outward: bool| was + (goal - was) * part(if outward { SHARPENS } else { BLURS }, !outward);
        let zone = Zone {
            frame: std::array::from_fn(|k| end(was.frame[k], goal.frame[k], (goal.frame[k] < was.frame[k]) == (k < 2))),
            heights: [end(was.heights[0], goal.heights[0], goal.heights[0] < was.heights[0]), end(was.heights[1], goal.heights[1], goal.heights[1] > was.heights[1])],
            span: [end(was.span[0], goal.span[0], goal.span[0] < was.span[0]), end(was.span[1], goal.span[1], goal.span[1] > was.span[1])],
            open: was.open + (goal.open - was.open) * part(if goal.open > was.open { OPENS } else { CLOSES }, false),
        };
        self.zone = Some(zone);
        zone
    }

    /// The map's corner is `corner` away now. A walking map's distances count from the view's middle: as it
    /// scrolls, what is sharp goes along with the map.
    fn moved(&mut self, corner: f32) {
        let by = corner - self.corner;
        self.corner = corner;
        let go = |d: f32| (d.exp() + by).max(1e-4).ln();
        if by != 0.0 {
            self.zone = self.zone.map(|z| Zone { span: z.span.map(go), ..z });
            self.look = self.look.map(|(l, heed)| (Pointed { distance: go(l.distance), ..l }, heed));
            for (place, _) in self.seen.values_mut() {
                place.span = place.span.map(|d| (d + by).max(1e-4));
            }
        }
    }

    /// The picture's middle, `half` of its width to either side, is at the map point `middle` now, at `zoom`. When the view moves on
    /// from an attack, its focus leaves as far as the view has: it would blur all that comes into the picture.
    fn passed(&mut self, middle: [f32; 2], zoom: f32, half: f32) {
        if let (Some((was, before)), Some(t)) = (self.view.replace((middle, zoom)), &mut self.leaving) {
            let scrolled = (middle[0] - was[0]).hypot(middle[1] - was[1]) * zoom / half;
            *t += EASES * (scrolled + (zoom / before).log2().abs());
        }
    }

    /// The mouse points at `place` (None while it doesn't count) for `seconds` more.
    fn look(&mut self, place: Option<Pointed>, seconds: f32) {
        let part = |rate: f32| 1.0 - (-rate * seconds).exp();
        self.look = match (self.look, place) {
            (Some((was, heed)), Some(to)) => {
                let go = |was: f32, to: f32| was + (to - was) * part(LOOKS);
                Some((Pointed { distance: go(was.distance, to.distance), height: go(was.height, to.height), at: [0, 1].map(|k| go(was.at[k], to.at[k])) }, heed + (1.0 - heed) * part(HEEDS)))
            }
            (Some((at, heed)), None) => Some((at, heed * (1.0 - part(HEEDS)))).filter(|l| l.1 > 0.01),
            (None, Some(to)) => Some((to, 0.0)),
            (None, None) => None,
        };
    }

    /// `zone`, which spans everyone, narrowed around its middle, or as far as the mouse counts around the
    /// place pointed at: it takes in what is around that, `tall` either way (in logarithms of
    /// distances), and its ends come nearer to it, by no more than blurs `LEANS` at the lens's `gain`.
    fn lean(&self, zone: Zone, tall: f32, gain: f32) -> Zone {
        let [most, most_height] = [LEANS, HEIGHT_LEANS].map(|leans| leans / gain.max(1e-3));
        let ends = |[near, far]: Span, pointed: Option<(f32, f32)>, tall: f32| {
            let middle = 0.5 * (near + far);
            let at = pointed.map_or(middle, |(at, heed)| middle + (at - middle) * heed);
            let (first, last) = (at - tall, at + tall);
            [near + if first < near { first - near } else { (LEAN * (first - near)).min(most) }, far + if last > far { last - far } else { (LEAN * (last - far)).max(-most) }]
        };
        // Everyone stands on the ground: only pointing at something higher or lower than all of them moves the heights.
        let [low, high] = zone.heights;
        let heights = self.look.map_or(zone.heights, |(l, heed)| {
            let (under, over) = ((l.height - low).min(0.0) * heed, (l.height - high).max(0.0) * heed);
            [low + under + (LEAN * over).min(most_height), high + over + (LEAN * under).max(-most_height)]
        });
        Zone { span: ends(zone.span, self.look.map(|(l, heed)| (l.distance, heed)), tall), heights, ..zone }
    }

    /// `zone` with all of `place` in it.
    fn keep(zone: Zone, place: Place) -> Zone {
        let all = Place { span: zone.span.map(f32::exp), heights: zone.heights, frame: zone.frame }.and(place);
        Zone { span: all.span.map(f32::ln), heights: all.heights, frame: all.frame, ..zone }
    }

    /// The part of the frame (`width` wide) that stays clear of the blur toward its edges: all but a band
    /// along them, moved a little toward the mouse.
    fn middle(&self, width: f32) -> Frame {
        let half = [0.5 * width, 0.5 * PANEL];
        let at: [f32; 2] = std::array::from_fn(|k| half[k] + self.look.map_or(0.0, |(l, heed)| FRAME_LEAN * heed * (l.at[k] - half[k])));
        [at[0] - CLEAR * half[0], at[1] - CLEAR * half[1], at[0] + CLEAR * half[0], at[1] + CLEAR * half[1]]
    }

    /// The zone the picture (`width` wide) asks for: the characters `bodies` in it, and the attacks under
    /// way with the places of the squares they are aimed at. None with nobody to look at.
    fn goal(&mut self, now: f64, width: f32, bodies: &[(W, Place, bool)], fights: &[(Fight<W>, Option<Place>)]) -> Option<Zone> {
        self.seen.retain(|_, (_, at)| now - *at < REMEMBERED);
        self.seen.extend(bodies.iter().map(|&(who, place, _)| (who, (place, now))));
        let fighting = fights.iter().flat_map(|(fight, square)| fight.who.iter().filter_map(|w| self.seen.get(w).map(|s| s.0)).chain(*square)).reduce(Place::and);
        if let Some(place) = fighting {
            // Those in it are clear of the band along the edges too, wherever they stand.
            let frame = place.and(Place { frame: self.middle(width), ..place }).frame;
            return Some(Zone { span: place.span.map(f32::ln), heights: place.heights, frame, open: FIGHT });
        }
        let all = bodies.iter().filter(|b| b.2).map(|b| b.1).reduce(Place::and)?;
        Some(Zone { span: all.span.map(f32::ln), heights: all.heights, frame: self.middle(width), open: CALM })
    }
}

/// Where the mouse points: at the nearest of the characters `bodies` under it, else at the scenery, or the
/// ground where nothing is painted; with that character's place. None while that says nothing of what the player
/// looks at: while no cursor is drawn (a cutscene), in the enemies' turn, while Space hides the panel, on the panel or its popups.
fn pointed_at(scenery: &Scenery, way: Way, view: View, floor: [f32; 4], bodies: &[(WorldObject, Place, bool)]) -> Option<(Pointed, Option<Place>)> {
    let control = cursor::visible() && PANEL_SHOWN.get() && ENEMY_TURN_RUNNING.get() == 0 && !(ITEM_LIST_OPEN.get() || WEAPON_SKILLS_OPEN.get() || STATS_OPEN.get());
    let (x, y) = (MOUSE_X.get() as f32, MOUSE_Y.get() as f32);
    if !control || !(0.0..2.0 * view.centre[0]).contains(&x) || !(0.0..PANEL).contains(&y) {
        return None;
    }
    if let Some(place) = body_at([x, y], bodies) {
        let middle = |[a, b]: Span| 0.5 * (a + b);
        return Some((Pointed { distance: middle(place.span.map(f32::ln)), height: middle(place.heights), at: [x, y] }, Some(place)));
    }
    let z = match scenery.at(view.map_point([x, y])) {
        Some(z) => z,
        None if floor[2] != 0.0 => floor[0] + floor[1] / (floor[2] + floor[3] * y).max(1e-3),
        None => return None,
    };
    let z = way.painted(z);
    Some((Pointed { distance: way.of(y, z).ln(), height: way.high(z), at: [x, y] }, None))
}

/// The nearest of the characters `bodies` seen at `at` (game pixels).
fn body_at<W>([x, y]: [f32; 2], bodies: &[(W, Place, bool)]) -> Option<Place> {
    let under = bodies.iter().filter(|b| b.2).map(|b| b.1).filter(|p| (p.frame[0]..=p.frame[2]).contains(&x) && (p.frame[1]..=p.frame[3]).contains(&y));
    under.min_by(|a, b| a.span[0].total_cmp(&b.span[0]))
}

/// Where the ground of the battle's square `(x, y)` is, on the ground plane (camera space) of one
/// who stands there; None off the grid.
fn square_place(way: Way, view: View, plane: [f32; 4], (x, y): (i32, i32)) -> Option<Place> {
    let [sx, sy] = view.screen_point(grid_on_map(x as f64 + 0.5, y as f64 + 0.5)?);
    // Two points on the way of sight, and where it meets the plane.
    let k = PERSPECTIVE.get().then(|| PERSPECTIVE_SCALE.get());
    let ends = [0.05, 1.0].map(|z| screen_to_camera(sx, sy, z, PROJECTION_WIDTH.get() as f32, PROJECTION_HEIGHT.get() as f32, k));
    let [a, b] = ends.map(|p| plane[0] * p[0] + plane[1] * p[1] + plane[2] * p[2] + plane[3]);
    let t = a / (a - b);
    if !t.is_finite() {
        return None;
    }
    let [_, y, z] = to_picture(std::array::from_fn(|i| ends[0][i] + (ends[1][i] - ends[0][i]) * t));
    let d = way.of(y, z);
    ((0.0..1.0).contains(&z)).then_some(Place { span: [d, d], heights: [way.high(z); 2], frame: [sx, sy, sx, sy] })
}

/// The lowest height of a character's (`heights`) with the ground painted under its `feet` (on the screen) taken in:
/// in some rooms that lies lower than the feet, by half a body. No further down, where it stands before a pit.
fn down_to_ground(scenery: &Scenery, way: Way, view: View, heights: Span, feet: [f32; 2]) -> f32 {
    let ground = scenery.at(view.map_point(feet)).map_or(heights[0], |z| way.high(way.painted(z)));
    ground.clamp(heights[0] - UNDER * (heights[1] - heights[0]), heights[0])
}

/// The depths of the map the game holds now, read once per map.
fn scenery(focus: &mut Focus) -> Option<&Scenery> {
    let (key, width, height) = map_for_light()?;
    if focus.scenery.as_ref().is_none_or(|s| s.key != key) {
        let cols = width.div_ceil(CELL);
        let mut depths = Vec::with_capacity(cols * height.div_ceil(CELL));
        for y in (0..height).step_by(CELL) {
            let (_, z) = map_part([0, y, width, y + 1]);
            depths.extend((0..width).step_by(CELL).map(|x| z[x]));
        }
        focus.scenery = Some(Scenery { key, cols, depths });
    }
    focus.scenery.as_ref()
}

impl Scenery {
    /// The depth painted at a map point; None where there is none.
    fn at(&self, [x, y]: [f32; 2]) -> Option<f32> {
        let (col, row) = ((x.max(0.0) as usize / CELL).min(self.cols - 1), y.max(0.0) as usize / CELL);
        self.depths.get(row * self.cols + col).filter(|&&z| z != u16::MAX).map(|&z| z as f32 / 65535.0)
    }

    /// How far off all that the frame shows of it is (without the panel's rows).
    fn shown(&self, way: Way, view: View) -> Vec<f32> {
        let point = |i: usize| view.screen_point([(i % self.cols * CELL) as f32, (i / self.cols * CELL) as f32]);
        let seen = self.depths.iter().enumerate().filter(|&(_, &z)| z != u16::MAX).map(|(i, &z)| (point(i), z));
        seen.filter(|(at, _)| (0.0..2.0 * view.centre[0]).contains(&at[0]) && (0.0..PANEL).contains(&at[1])).map(|(at, z)| way.of(at[1], way.painted(z as f32 / 65535.0))).collect()
    }
}

/// The level ground's depth on the screen's rows, for the shader: `[z0, height, a, b]`, on row y
/// `z0 + height / (a + b y)`. Nothing is painted in a crack of the floor or around the scenery: that is
/// as far off as the ground would be. None where the ground isn't known.
fn floor(found: ground::Found, view: View) -> [f32; 4] {
    let g = found.ground;
    if g.walk() {
        return [g.z0, 0.0, 1.0, 0.0];
    }
    // The map's row is `first + (1 + pull) y`.
    let (sin, cos) = g.pitch.sin_cos();
    let first = view.camera[1] as f32 - view.centre[1] * view.pull();
    [g.z0, g.height, sin + (first - 0.5 * found.size[1]) / g.focal * cos, (1.0 + view.pull()) / g.focal * cos]
}

/// The frame's depth of field, after the scene and its fires and blood (render/shadows/penumbra.rs, `upload`).
pub fn pass() {
    if !wanted() || CURRENT_SCREEN.get() != SCREEN_LOCATION || crate::render::original_look::drawing() || crate::render::enemy_pictures::recording() {
        return;
    }
    let s = crate::state();
    let Some((target, depths)) = s.ddraw.target_and_depth() else { return };
    let view = View::now();
    let ground = ground::now();
    let way = match ground {
        Some(found) if !PERSPECTIVE.get() => Way::walk(found.ground, view),
        _ if PERSPECTIVE.get() => Way::depth(scenery_line(s.frame_time().as_secs_f64())),
        _ => return,
    };
    let now = s.frame_time().as_secs_f64();
    let fights = attack_focus::under_way();
    let plane = penumbra::grounds().first().copied();
    let width = 2.0 * view.centre[0];
    let axes = VIEW_TRANSFORM.matrix().values();
    let mut bodies: Vec<_> = penumbra::bodies()
        .into_iter()
        .map(|(who, body)| {
            let [feet, head] = body.map(to_picture);
            let shown = (0.0..width).contains(&feet[0]) && feet[1] > 0.0 && head[1] < PROJECTION_HEIGHT.get() as f32;
            let ends = [way.of(feet[1], feet[2]), way.of(head[1], head[2])];
            // On a walking map its rows tell how tall it is.
            let tall = if way.down == 0.0 { tall(body, axes) } else { (way.down * (feet[1] - head[1])).abs() * WALK_TALL };
            // Twice as wide as a man, whatever it holds or reaches out.
            let wide = 0.35 * (feet[1] - head[1]).abs();
            let frame = [feet[0].min(head[0]) - wide, head[1].min(feet[1]), feet[0].max(head[0]) + wide, feet[1].max(head[1])];
            let heights = [feet[2], head[2]].map(|z| way.high(z));
            (who, Place { span: room(ends, tall), heights: [heights[0].min(heights[1]), heights[0].max(heights[1])], frame }, shown)
        })
        .collect();
    let walker = characters::walker();
    let params = FOCUS.with_borrow_mut(|focus| {
        let painted = scenery(focus)?;
        let shown = reach(painted.shown(way, view));
        if way.down != 0.0 {
            for (_, place, _) in &mut bodies {
                let [left, _, right, feet] = place.frame;
                place.heights[0] = down_to_ground(painted, way, view, place.heights, [0.5 * (left + right), feet]);
            }
        }
        let fights: Vec<_> = fights
            .into_iter()
            .map(|fight| {
                let square = plane.and_then(|p| square_place(way, view, p, fight.square));
                (fight, square)
            })
            // The view may not have come to it yet.
            .filter(|(fight, square)| {
                let within = |[x, y, ..]: Frame| (0.0..width).contains(&x) && (0.0..PANEL).contains(&y);
                square.is_some_and(|s| within(s.frame)) || bodies.iter().any(|b| b.2 && fight.who.contains(&b.0))
            })
            .collect();
        let seconds = now - focus.at;
        focus.at = now;
        if !(0.0..GAP).contains(&seconds) {
            focus.zone = None;
        }
        focus.reach = if focus.zone.is_none() { shown } else { focus.reach + (shown - focus.reach) * (1.0 - (-REFITS * seconds as f32).exp()) };
        focus.moved(way.at + way.down * view.screen_point([0.0, 0.0])[1]);
        focus.left(&fights);
        focus.passed(view.map_point(view.centre), view.zoom, view.centre[0]);
        let floor = ground.map_or([0.0; 4], |found| floor(found, view));
        let jumped = focus.zone.is_none();
        if jumped {
            focus.look = None;
        }
        let pointed = if fights.is_empty() { focus.scenery.as_ref().and_then(|s| pointed_at(s, way, view, floor, &bodies)) } else { None };
        focus.look(pointed.map(|p| p.0), if jumped { 0.0 } else { seconds as f32 });
        // On a walking map the lens is weaker, and the focus may go further from the party for as much blur.
        let (lens, edges) = if PERSPECTIVE.get() || BATTLE_RUNNING.get() != 0 { (1.0, EDGES) } else { (WALK, WALK_EDGES * EDGES) };
        let gain = gain(focus.reach) * lens;
        let zone = match focus.goal(now, width, &bodies, &fights) {
            // An attack's zone is its own.
            Some(goal) if fights.is_empty() => {
                let tall = bodies.iter().map(|b| (b.1.span[1] / b.1.span[0]).ln()).fold(0.0, f32::max) * 0.5;
                let goal = focus.lean(goal, tall, gain * goal.open);
                // Whom the player walks with is what they look at, wherever the mouse and the frame's edges are.
                let goal = bodies.iter().find(|b| b.2 && Some(b.0) == walker).map_or(goal, |b| Focus::<WorldObject>::keep(goal, b.1));
                // So is a character pointed at.
                let goal = pointed.and_then(|p| p.1).map_or(goal, |place| Focus::<WorldObject>::keep(goal, place));
                focus.follow(goal, false, seconds as f32)
            }
            Some(goal) => focus.follow(goal, true, seconds as f32),
            None => focus.zone?,
        };
        let span = zone.span.map(f32::exp);
        if s.depth_of_field_debug >= 2 {
            eprintln!("gorky17: depth of field: {now:.3} s, {} attacks, {} characters, sharp {:.4} to {:.4}, open {:.2}, reaches {:.3}, pointed at {:.4} ({:.2}), heights {:.4} to {:.4}, pointed {:.4}, view {:?} x{:.2}", fights.len(), bodies.len(), span[0], span[1], zone.open, focus.reach, focus.look.map_or(0.0, |l| l.0.distance.exp()), focus.look.map_or(0.0, |l| l.1), zone.heights[0], zone.heights[1], focus.look.map_or(0.0, |l| l.0.height), view.camera, view.zoom);
        }
        // Zoomed in the picture is larger, and its blur with it.
        let size = s.depth_of_field_strength * view.zoom;
        let params = Params { way: [way.at, way.down, way.deep], line: PERSPECTIVE.get().then_some(way.line), span, rise: [way.rise[0], way.rise[1], zone.heights[0], zone.heights[1]], floor, gain: gain * zone.open * size, most: MOST * size.max(0.1), frame: zone.frame, edges: [edges * zone.open * size, 1.0 / (FADES * view.centre[0]), 1.0 / (FADES * 0.5 * PANEL)] };
        if s.depth_of_field_debug >= 2 {
            let mut blurs: Vec<_> = bodies.iter().filter(|b| b.2).map(|b| format!("{}{} {:.1}", b.0.name_text(), if fights.iter().any(|(f, _)| f.who.contains(&b.0)) { "*" } else { "" }, params.blur(b.1))).collect();
            blurs.sort();
            eprintln!("gorky17: depth of field: blurs {now:.3} s: {}", blurs.join(", "));
        }
        Some(params)
    });
    let (Some(params), Some(m)) = (params, s.ddraw.metal.as_mut()) else { return };
    m.depth_of_field_pass(target, depths, &params);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fight(of: &[u32]) -> Fight<u32> {
        Fight { who: of.to_vec(), square: (0, 0) }
    }

    #[test]
    fn everyone_in_the_picture_is_sharp_until_an_attack_closes_in() {
        let mut focus = Focus::default();
        let place = |ends, tall, x: f32| Place { span: room(ends, tall), heights: [0.0; 2], frame: [x, 100.0, x + 40.0, 200.0] };
        let bodies = [(1u32, place([0.30, 0.28], 0.03, 20.0), true), (2, place([0.50, 0.47], 0.03, 200.0), true), (3, place([0.80, 0.76], 0.05, 500.0), true), (4, place([0.95, 0.9], 0.05, 700.0), false)];
        let calm = focus.goal(0.0, 640.0, &bodies, &[]).unwrap();
        for (_, Place { span, .. }, shown) in bodies {
            assert_eq!(shown, calm.span[0] <= span[0].ln() + 1e-6 && span[1].ln() <= calm.span[1] + 1e-6);
        }
        let attack = focus.goal(0.1, 640.0, &bodies, &[(fight(&[1, 2]), Some(Place { span: [0.5; 2], heights: [0.0; 2], frame: [220.0, 200.0, 220.0, 200.0] }))]).unwrap();
        // Clear of the blur toward the edges too, though one stands at the edge.
        assert_eq!((attack.frame[0], attack.frame[2]), (20.0, calm.frame[2]));
        assert!(attack.open > calm.open && attack.span[0] <= 0.28f32.ln() && (0.5f32.ln()..0.76f32.ln()).contains(&attack.span[1]), "{attack:?}");
        // The one hit falls and is no longer drawn as the others: its place stays sharp.
        let after = focus.goal(0.5, 640.0, &bodies[..1], &[(fight(&[1, 2]), None)]).unwrap();
        assert!((after.span[1] - attack.span[1]).abs() < 0.05, "{after:?}");
    }

    #[test]
    fn what_gets_sharp_does_so_sooner_than_what_blurs() {
        let (wide, narrow) = (Zone { span: [-1.5, -0.2], heights: [0.0; 2], frame: [0.0; 4], open: CALM }, Zone { span: [-1.0, -0.8], heights: [0.0; 2], frame: [0.0; 4], open: FIGHT });
        let part = |from: Zone, to: Zone| {
            let mut focus = Focus::<u32> { zone: Some(from), ..Focus::default() };
            let mut last = from;
            for _ in 0..12 {
                last = focus.follow(to, false, 1.0 / 60.0);
            }
            (last.span[1] - from.span[1]) / (to.span[1] - from.span[1])
        };
        let (closes, widens) = (part(wide, narrow), part(narrow, wide));
        assert!(widens > 0.85 && (0.3..0.7).contains(&closes), "{widens} {closes}");
    }

    #[test]
    fn the_focus_leaves_an_attack_gradually() {
        let (wide, narrow) = (Zone { span: [-1.5, -0.2], heights: [0.0; 2], frame: [0.0; 4], open: CALM }, Zone { span: [-1.0, -0.8], heights: [0.0; 2], frame: [0.0; 4], open: FIGHT });
        let mut focus = Focus::<u32>::default();
        focus.follow(narrow, true, 0.0);
        focus.leaving = Some(0.0);
        let frames = (EASES * 60.0) as usize;
        let mut gone = vec![0.0];
        for _ in 0..frames + 30 {
            gone.push((focus.follow(wide, false, 1.0 / 60.0).span[1] + 0.8) / 0.6);
        }
        // Slow to start, never fast, and there in the end.
        assert!(gone[frames / 8] < 0.06 && (0.45..0.55).contains(&gone[frames / 2]) && gone[frames + 30] > 0.99, "{gone:?}");
        assert!(gone.windows(2).all(|w| (-1e-5..0.02).contains(&(w[1] - w[0]))), "{gone:?}");
        assert!(focus.leaving.is_none());
    }

    #[test]
    fn an_attack_over_leaves_gradually_while_another_plays() {
        let zone = |span| Zone { span, heights: [0.0; 2], frame: [0.0; 4], open: FIGHT };
        let mut focus = Focus::<u32>::default();
        let place = |d: f32| Some(Place { span: [d, d], heights: [0.0; 2], frame: [0.0; 4] });
        focus.left(&[(fight(&[1, 2]), place(0.8))]);
        focus.follow(zone([-0.4, -0.2]), true, 0.0);
        // The next one is nearer: it is soon sharp, the one who has just shot still.
        let mut last = zone([0.0; 2]);
        for _ in 0..18 {
            focus.left(&[(fight(&[3, 2]), place(0.6))]);
            last = focus.follow(zone([-0.6, -0.4]), true, 1.0 / 60.0);
        }
        assert!(last.span[0] < -0.59 && last.span[1] > -0.23, "{last:?}");
        for _ in 0..90 {
            last = focus.follow(zone([-0.6, -0.4]), true, 1.0 / 60.0);
        }
        assert!((last.span[1] + 0.4).abs() < 0.005 && focus.leaving.is_none(), "{last:?}");
    }

    #[test]
    fn the_focus_leaves_with_the_view() {
        let (wide, narrow) = (Zone { span: [-1.5, -0.2], heights: [0.0; 2], frame: [0.0; 4], open: CALM }, Zone { span: [-1.0, -0.8], heights: [0.0; 2], frame: [0.0; 4], open: FIGHT });
        // No faster than `SHARPENS`, so not all the way at once. How far it has gone after a third of a second in which the view goes so far and zooms out from `zoom`.
        let gone = |scrolls: f32, zoom: f32| {
            let mut focus = Focus::<u32>::default();
            focus.follow(narrow, true, 0.0);
            focus.leaving = Some(0.0);
            for frame in 0..=20 {
                let part = frame as f32 / 20.0;
                focus.passed([scrolls * part, 0.0], zoom.powf(1.0 - part), 320.0);
                focus.follow(wide, false, 1.0 / 60.0);
            }
            (focus.zone.unwrap().span[1] + 0.8) / 0.6
        };
        assert!(gone(0.0, 1.0) < 0.15 && gone(320.0, 1.0) > 0.7 && gone(0.0, 2.0) > 0.7, "{} {} {}", gone(0.0, 1.0), gone(320.0, 1.0), gone(0.0, 2.0));
    }

    #[test]
    fn the_zone_leans_to_the_mouse_and_keeps_everyone_readable() {
        let mut focus = Focus::<u32>::default();
        let (zone, gain) = (Zone { span: [-0.6, -0.4], heights: [0.0; 2], frame: [0.0; 4], open: CALM }, 20.0);
        let at = |distance: f32| Some(Pointed { distance, height: 0.0, at: [0.0; 2] });
        let alone = focus.lean(zone, 0.01, gain);
        assert!(alone.span[0] > zone.span[0] && alone.span[1] < zone.span[1]);
        for _ in 0..240 {
            focus.look(at(-0.55), 1.0 / 60.0);
        }
        // At the near end: the far one comes nearer, but blurs no one there by more than `LEANS`.
        let near = focus.lean(zone, 0.01, gain);
        assert!(near.span[1] < zone.span[1] - 0.02 && (zone.span[1] - near.span[1]) * gain <= LEANS + 1e-4, "{near:?}");
        // Past everyone: it is taken in whole.
        for _ in 0..240 {
            focus.look(at(-0.3), 1.0 / 60.0);
        }
        assert!(focus.lean(zone, 0.01, gain).span[1] > -0.3);
        // The mouse on the panel: back to the middle, not at once.
        focus.look(None, 1.0 / 60.0);
        assert!(focus.look.unwrap().1 > 0.9);
        for _ in 0..240 {
            focus.look(None, 1.0 / 60.0);
        }
        assert_eq!(focus.lean(zone, 0.01, gain), alone);
    }

    #[test]
    fn the_painted_ground_is_as_far_off_as_the_feet_on_it() {
        // `03__museum_corner`: the scenery's depths lie far behind the characters'.
        let way = Way::depth(Line { slope: 0.747, offset: 0.2443 });
        for (feet, ground) in [(0.5266, 0.6384), (0.5548, 0.6590), (0.6372, 0.7210)] {
            assert!((way.painted(ground) - feet).abs() < 0.002, "{} {feet}", way.painted(ground));
        }
    }

    #[test]
    fn pointing_at_a_character_finds_the_nearest_there() {
        let place = |near: f32, x: f32| Place { span: [near, near + 0.05], heights: [0.0; 2], frame: [x, 100.0, x + 40.0, 200.0] };
        let bodies = [(1u32, place(0.6, 100.0), true), (2, place(0.5, 120.0), true), (3, place(0.4, 100.0), false)];
        assert_eq!(body_at([130.0, 150.0], &bodies), Some(bodies[1].1));
        assert_eq!(body_at([110.0, 150.0], &bodies), Some(bodies[0].1));
        assert_eq!(body_at([110.0, 220.0], &bodies), None);
    }

    #[test]
    fn pointing_at_the_ground_leaves_the_heads_sharp() {
        let zone = Zone { span: [-0.6, -0.4], heights: [0.0, 0.04], frame: [0.0; 4], open: CALM };
        let pointed = |height: f32| Focus::<u32> { look: Some((Pointed { distance: -0.5, height, at: [0.0; 2] }, 1.0)), ..Focus::default() }.lean(zone, 0.01, 20.0).heights;
        assert_eq!(pointed(0.0), zone.heights);
        // At a tower's top: up to it, and the ground gets soft.
        let up = pointed(0.2);
        assert!((up[1] - 0.2).abs() < 1e-6 && up[0] > 0.04, "{up:?}");
    }

    #[test]
    fn whom_the_player_walks_with_stays_sharp() {
        let zone = Zone { span: [-0.5, -0.4], heights: [0.1, 0.2], frame: [100.0, 60.0, 500.0, 350.0], open: CALM };
        let place = Place { span: [0.5, 0.55], heights: [0.0, 0.04], frame: [40.0, 200.0, 70.0, 280.0] };
        let kept = Focus::<u32>::keep(zone, place);
        assert!(kept.span[0] <= 0.5f32.ln() + 1e-6 && (kept.span[1] + 0.4).abs() < 1e-6, "{kept:?}");
        assert_eq!((kept.heights, kept.frame), ([0.0, 0.2], [40.0, 60.0, 500.0, 350.0]));
    }

    #[test]
    fn the_lens_is_stronger_where_the_picture_is_shallow() {
        let picture = |far: f32| (0..100).map(|i| 0.5 * (far / 0.5f32).powf(i as f32 / 99.0)).collect::<Vec<_>>();
        let (high, low) = (reach(picture(0.6)), reach(picture(0.85)));
        assert!(high < low && gain(high) > 1.5 * gain(low), "{high} {low}");
        // Bounded both ways.
        assert_eq!((gain(0.0), gain(9.0)), (gain(REACH[0]), gain(REACH[1])));
    }

    #[test]
    fn on_a_walking_map_up_the_picture_is_further_and_heights_count_apart() {
        let ground = ground::Ground { z0: 0.5, rise: 400.0, pitch: std::f32::consts::FRAC_PI_6, ..Default::default() };
        let way = Way::walk(ground, View { camera: [100, 50], centre: [320.0, 240.0], zoom: 1.0 });
        assert!((way.of(240.0, 0.5) - FROM).abs() < 0.01, "{}", way.of(240.0, 0.5));
        assert!(way.of(100.0, 0.5) > FROM && way.high(0.45) > 0.0 && way.high(0.5).abs() < 1e-6);
    }

    #[test]
    fn what_is_sharp_goes_along_as_a_walking_map_scrolls() {
        let mut focus = Focus::<u32> { zone: Some(Zone { span: [2900f32.ln(), 3000f32.ln()], heights: [0.0; 2], frame: [0.0; 4], open: CALM }), ..Focus::default() };
        focus.moved(0.0);
        focus.moved(-200.0);
        let span = focus.zone.unwrap().span.map(f32::exp);
        assert!((span[0] - 2700.0).abs() < 0.1 && (span[1] - 2800.0).abs() < 0.1, "{span:?}");
        // In perspective nothing moves.
        focus.moved(-200.0);
        assert_eq!(focus.zone.unwrap().span.map(f32::exp), span);
    }
}

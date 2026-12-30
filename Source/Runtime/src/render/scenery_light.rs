//! scenery_light.rs: the characters and objects lit by the painted scenery around them (Direct3D
//! on Metal only). The original lights every body evenly, so a hero walking from a dark corner
//! into a bright one looked the same in both.
//!
//! **How** (`Runtime/Light.md`, "Light from the scenery"): once per location the whole map the game
//! holds (its colours and its depth picture), with the background sprites near the view drawn
//! over it (`Cells::show`: a hut's open door and its shadow, a fire), is shrunk into cells of `CELL` game pixels: their
//! mean colour in linear light and mean Z, over the pixels with a depth. A lit draw's light is
//! gathered from the cells around where its object stands, nearer ones counting more, each as
//! much as its Z is near the ground's under the feet (so a bright wall far behind a character,
//! or a pillar in front of it, doesn't light it), and set against the running mean colour of the
//! cells in view (eased over `ADAPT_SECONDS`, as eyes adapt), softened by `scenery-light-strength`
//! and limited: the picture's overall look stays as it was, a character in a dark corner gets
//! darker, one by a lamp brighter and tinted. The renderer multiplies the draw's colours by it.
//! Every part of an object (body, the weapon in its hands) takes the light at its feet, so the
//! parts agree. Over the legs the ground's own light right there counts most at the feet and less
//! the higher up (`LEG_ROWS`), so a hard painted shadow darkens the boots and fades up the shins.
//! An object much wider than a person (`WIDE`: the dinghy, large monsters) has its light gathered
//! over a wider place and no light of its own at the legs, and who stands in the dinghy takes the
//! dinghy's. All on the CPU: a few dozen cells a draw (a few hundred for a wide one), no GPU pass.
//!
//! **The rim light** (`--no-rim-light`; characters, the weapons in their hands, chests and
//! the large items the smooth models name): a stylised back-light along the outline, from the one side where the scenery is brightest (`Cells::surroundings`, `rim`),
//! in its colour, and brighter than the backdrop, to lift the figure off it. The shader finds the
//! outline in the bodies the pass draws (`Renderer::draw_outlines`) and fades the light
//! where the light above is dark: a leg in a hard shadow has none. It goes by the mean of the cells
//! in view at that moment, not the running one. With the light at each pixel it stands on the side
//! that light comes from (`toward_shading`), on bodies with a soft cool one opposite it by a strong light, and none on the legs
//! (model_light.metal, `body_rim`), on flat things by how the surface is turned (`back_light`).
//!
//! **What is lit:** on the location's screen, what `object_draw` draws for a character's body
//! (the dinghy and other actors too, and a dying one's fade-out), the weapon in its hands and an
//! item on the ground; not the effects' models (projectiles, beams, sparks, which glow), the
//! battle's tile marker (a square model) or the main menu's 3D; nor the inventory's hero, whose
//! parts are drawn without `object_draw` (`model_drawn` ends a lit model).
//!
//! **Where an object stands:** a character's feet as the shadows find them (`note_feet`, from
//! the shadow caster hook in render/shadows/penumbra.rs); an object with none (an item on the
//! ground, an actor casting no shadow) by its draw's lowest point on screen, taken back onto the
//! map through the zoom (zoom.rs, `View`).
//!
//! **Limits:** a painting mixes light with surface colour (a white wall
//! reads as lit, a dark floor as shadowed), which the softening and the limits keep from going far.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::time::Duration;

use bridge::camera::CAMERA;
use bridge::battle::{ACTION_TURN, ACTION_WALK};
use bridge::characters::{BODY_DRAW, Character, WEAPON_DRAW, body_owner};
use bridge::items::{ITEM_DRAW, ITEM_PULSE_DRAW};
use bridge::location::DRAWING_OBJECT;
use bridge::models::{MeshFaces, Model, is_mesh_index_list, is_mesh_part_draw};
use bridge::sprites::SpriteSet;
use bridge::program::{CURRENT_SCREEN, SCREEN_LOCATION};
use bridge::world::WorldObject;
use bridge::caller;

use crate::game::motion::walk_ease::steps_ahead;
use crate::render::shadows::map::SCREEN_DEPTH;
use crate::platform::mac::cursor::{Frame as SpriteFrame, guest_frame};
use crate::render::renderer::Vertex;

/// Game pixels a side of a cell the map is shrunk into.
const CELL: usize = 8;
/// How fast the running mean follows a change in view, in seconds (to about two thirds of it).
const ADAPT_SECONDS: f32 = 3.0;
/// The share of the scenery's colour kept in the tint (0 brightness only), and the tint's and
/// the brightness factor's limits.
const COLOUR: f32 = 0.5;
const TINT: (f32, f32) = (0.75, 1.3);
const BRIGHTNESS: (f32, f32) = (0.2, 1.6);
/// How much is kept of what lit ground and mist add to a body's own brightness: in full they made
/// it stand out of the dark pictures.
const LIT: f32 = 0.5;
/// How far below the mean (in the ratio's logarithm) the ground's darkness is held back by half:
/// a little darker than the mean is ordinary ground, not shadow (a few lamps pull the mean up),
/// and what is really dark still darkens a body nearly in full.
const KNEE: f32 = 0.6;
/// The ground mist's light on who stands in it: how much brighter a body is on ground as bright as
/// the mean where a location has 1 of mist (mist.rs), and how far from the mean that reaches (in
/// the ratio's logarithm). The mist is far paler than the ground it lies on, so beside it a body
/// with the light of the bare ground is too dark; in the dark the mist is dark too, and on lit
/// ground the body is bright already.
const MIST_LIGHT: f32 = 1.5;
const MIST_REACH: f32 = 0.7;
/// Where the light is gathered around the feet: taps `step` cells apart, `across` each way and
/// `rows` up (negative) and down, weighted by a Gaussian of `reach` taps around the tap row
/// `centre`; `prior` the weight of the picture's mean, as a share of the taps' weights.
struct Window {
    step: f32,
    across: i32,
    rows: (i32, i32),
    reach: f32,
    centre: f32,
    prior: f32,
}
/// The body's light: the ground it stands on and the scenery just behind it, 9 cells across.
const BODY_WINDOW: Window = Window { step: 1.0, across: 4, rows: (-5, 2), reach: 2.5, centre: -1.0, prior: 0.03 };
/// The legs' light: a grid of `LEG_COLUMNS` × `LEG_ROWS` samples on screen, `LEG_SPACING` game
/// pixels apart, the middle column through the feet, the first row at them and each next one
/// higher; each gathered from the map's own pixels there (`LEG_REACH` game pixels across and
/// down, a Gaussian's sigma, taps out to twice that; 8-pixel cells blurred a hard shadow's edge
/// into the lit ground beside it), gated by depth on the ground under the feet. A row's own
/// light counts the less the higher it is (`1 − row / LEG_ROWS`), the body's the rest, so a
/// shadow painted at the feet darkens the feet most, the shins less and the knees little; the
/// columns let a character standing half in it be darker on that side. Above the last row the
/// light gives way to the body's within one more row.
pub const LEG_COLUMNS: usize = 3;
pub const LEG_ROWS: usize = 4;
const LEG_SPACING: (f32, f32) = (6.0, 6.0);
const LEG_REACH: (f32, f32) = (2.0, 1.5);
const LEG_PRIOR: f32 = 0.02;
/// The legs' samples follow the ground's light this many times as strongly as the body (at most
/// fully): the ground painted at the feet is the most direct sign of the light there.
const LEG_CONTRAST: f32 = 2.0;
/// And they may get darker than the body: the least brightness factor at the feet.
const LEG_LOW: f32 = 0.1;

/// An object drawn wider than this (game pixels; a character with its weapon is about as wide) has
/// its light gathered over a wider place, as many times as it is wider (`Last::wide`), and less of
/// the legs' light, none from twice as wide on: their few pixels stand for the ground under a
/// person, and each glint on the water there flashed over half the dinghy.
const WIDE: f32 = 60.0;
/// The party arrives in this actor, a dinghy: who stands in it takes its light (`Dinghy::holds`),
/// not that of the water painted under their feet.
pub const DINGHY: &[u8] = b"ponton";

/// The scenery around a body, for the rim light: gathered in `RIM_WAYS` directions on screen (the
/// first right, then clockwise) around the body's outline, taken as an ellipse `RIM_ACROSS` of
/// its height wide each way, at `RIM_TAPS` game pixels outside it, each with its weight. Not
/// gated by depth: what is far behind shows beside the edge as well.
const RIM_WAYS: usize = 8;
const RIM_ACROSS: f32 = 0.22;
const RIM_TAPS: [(f32, f32); 3] = [(6.0, 1.0), (16.0, 0.7), (28.0, 0.4)];
/// The rim light's brightness (linear) at `rim-light-strength` 1: faint in a half-dark place, full
/// close to a strong light. A back-light as a film would set it, brighter than the backdrop, not
/// the light the scenery would give (which hardly shows in dark locations).
const RIM_FAINT: f32 = 0.5;
const RIM_FULL: f32 = 2.1;
/// And dimmer where the scenery close around the character is dark, whatever light reaches it: how
/// bright (linear, on average) that is where most of the rim is there. Beside a forklift with a few
/// bright orange bars and much black, only the hue told of it.
const RIM_BESIDE: f32 = 0.007;
/// The same for what a strong light adds to the faint rim, in brighter scenery: the picture's mean
/// says what is a light there, not how bright it is, and in a dark sewer a dim yellow floor gave
/// the brightest rim of all.
const RIM_BRIGHT: f32 = 0.028;
/// The brightness factors of the place a body stands in between which its rim goes from none to all.
const RIM_SHADE: (f32, f32) = (0.1, 0.55);
/// How far it reaches into the body (game pixels): faint, and a little wider close to the light.
const RIM_WIDTH: (f32, f32) = (3.0, 3.6);
/// How wide a held weapon's is, as a share of its character's: a gun is hardly wider than the
/// body's rim, which turned it into a white stick.
const WEAPON_RIM_WIDTH: f32 = 0.5;
/// The light reaching a character (`Surroundings::reach`) between which the rim goes from none to
/// faint, and from faint to full.
const RIM_DIM: (f32, f32) = (0.04, 0.12);
const RIM_NEAR: (f32, f32) = (0.25, 1.2);
/// It comes from one side only, where the scenery around the character is brightest: gathered in
/// `LIGHT_WAYS` directions on screen at `LIGHT_TAPS` game pixels from the body's middle, each with
/// its weight, far enough to find a lamp across the view. What is dimmer than the picture's mean
/// counts little: it is no light, and beside a character far from the lamp a paler patch of earth
/// outweighed the lamp.
const LIGHT_WAYS: usize = 16;
const LIGHT_TAPS: [(f32, f32); 10] = [(20.0, 1.0), (36.0, 0.8), (56.0, 0.65), (84.0, 0.5), (120.0, 0.35), (170.0, 0.25), (230.0, 0.18), (300.0, 0.14), (380.0, 0.11), (470.0, 0.09)];
/// Around a body in light this strongly coloured (`coloured`), more and more only the
/// scenery of that colour counts (`alike`, squared: orange leaves are not red light).
const LIGHT_COLOURED: (f32, f32) = (0.6, 0.75);
/// How much brighter (against all the light gathered) the other side must be before the rim goes
/// over to it: beside even scenery it would swap at every step.
const RIM_KEEP: f32 = 0.05;
/// The same where a walk ends, once that is in sight: the side it has there stays, so waiting for
/// more would only make it late.
const RIM_KEEP_AT_END: f32 = 0.01;
/// How far to a side the light that shades a body stands (of 1) between which the rim's goes from the scenery's side
/// to that light's (`toward_shading`).
const SHADED_ASIDE: (f32, f32) = (0.08, 0.25);
/// How long the rim's light takes to swing to another angle, in seconds (to about three quarters;
/// it starts and ends softly). To the other side it goes over the top, as bright all the way.
const SIDE_SECONDS: f32 = 0.5;
/// The least and the most of a colour in the place's (`place_colour`).
const PLACE: (f32, f32) = (0.4, 1.7);
/// How far ahead of a walking character its side is looked for, in seconds of its walk but never
/// past its end (`way_left`): going over takes a while, and shall be done when the character
/// arrives, not start there.
const SIDE_AHEAD: f32 = 0.7;
/// How fast the walk's speed is followed (seconds), and the most of it (map pixels a second; a
/// jump to another place is no walk).
const WALK_SECONDS: f32 = 0.1;
const WALK_MOST: f32 = 500.0;
/// How high it may stand over its side (radians): higher, it would light both shoulders; lower, the
/// light would come from the ground.
const RIM_HEIGHT: (f32, f32) = (0.25, 0.8);
/// It has the scenery's own colour, neither deepened nor weakened: deepened, brown earth gave an
/// orange rim and nearly black rust a red one. And the most of one colour in it (white is 1 of
/// each): red as bright to the eye as white glares.
const RIM_MOST: f32 = 2.5;
/// How fast it follows a character's surroundings, in seconds, so it glides as one walks.
const RIM_SECONDS: f32 = 0.5;
/// `Last::middle` until its first frame has shown it: a person's.
const MIDDLE: f32 = 0.6;
/// A body's height (game pixels) until its first frame has shown it.
const HEIGHT: f32 = 60.0;

/// The scenery as the location shows it, the map with its background sprites over it, shrunk
/// into cells: per cell the mean linear colour times `a`, `a` the share of its pixels with a
/// depth, and their mean Z (0..1) times `a`. The pixels themselves stay in the game's memory
/// (`Patch`): a copy of the largest maps is tens of megabytes.
struct Cells {
    key: u64,
    width: usize,
    height: usize,
    cells: Vec<[f32; 5]>,
    /// The map's size in pixels.
    map: (usize, usize),
    /// The sprites drawn over it.
    shown: Vec<Shown>,
    /// Where on the map each of `shown` lies (kept: a sprite that went may be freed).
    places: Vec<Option<[usize; 4]>>,
}

/// A part of the scenery at the game's resolution, the sprites drawn in: its place on the map
/// (the ends exclusive), 565 colours and Z-buffer depths.
struct Patch {
    rect: [usize; 4],
    colours: Vec<u16>,
    depths: Vec<u16>,
}

impl Patch {
    /// The part `rect` of the map, read from the game's memory, with the sprites `shown`.
    fn read(rect: [usize; 4], shown: &[Shown]) -> Patch {
        let (mut colours, mut depths) = crate::render::background_plane::map_part(rect);
        for &(colour_set, depth_set, frame, at) in shown {
            if let Some(f) = colour_set.and_then(|s| guest_frame(s, frame)) {
                draw_over(&mut colours, rect, &f, at);
            }
            if let Some(f) = depth_set.and_then(|s| crate::render::sprite_depths::depths(colour_set, s, frame, at)) {
                draw_over(&mut depths, rect, &f, at);
            }
        }
        Patch { rect, colours, depths }
    }

    /// The linear colour and Z (0..1) at map pixel (`x`, `y`), if the patch has it and it has a
    /// depth.
    fn at(&self, x: i32, y: i32) -> Option<([f32; 3], f32)> {
        let [left, top, right, bottom] = self.rect.map(|v| v as i32);
        if x < left || y < top || x >= right || y >= bottom {
            return None;
        }
        let i = ((y - top) * (right - left) + x - left) as usize;
        let d = self.depths[i];
        (d != u16::MAX).then(|| (rgb565(self.colours[i]).map(|v| LINEAR[v as usize]), d as f32 / 65535.0))
    }
}

/// A background sprite's frame in place: its colours' set (none while hidden), its depths' set,
/// the frame and its corner on the map.
type Shown = (Option<SpriteSet>, Option<SpriteSet>, u32, [i32; 2]);

/// How far outside the view a background sprite still counts (map pixels): the light is gathered
/// up to 40 pixels from an object's feet, which may stand past the view's edge.
const NEAR_VIEW: i32 = 96;

/// The background sprites (.ba, .aba) the location shows now in or near `view` (map pixels), in
/// the order it draws them. The others are left out: a large animation far away would be drawn
/// anew at each of its steps for nothing.
fn sprites_shown(view: [i32; 4]) -> Vec<Shown> {
    let near = |set: Option<SpriteSet>, frame: u32, at: [i32; 2]| {
        set.and_then(|s| s.frame(frame)).is_some_and(|(dims, _)| {
            let (w, h) = ((dims & 0x7fff) as i32, (dims >> 16) as i32);
            at[0] < view[2] + NEAR_VIEW && at[0] + w > view[0] - NEAR_VIEW && at[1] < view[3] + NEAR_VIEW && at[1] + h > view[1] - NEAR_VIEW
        })
    };
    bridge::world::objects(4096)
        .filter(|o| o.enabled().get() != 0)
        .filter_map(|o| o.as_background_sprite())
        .filter_map(|b| {
            let colours = b.sprites().get().filter(|_| b.hidden().get() == 0);
            Some((colours, b.depth_sprites().get(), b.frame().get()?.get(), [b.x().get()?.get(), b.y().get()?.get()]))
        })
        .filter(|&(colours, depths, frame, at): &Shown| near(colours.or(depths), frame, at))
        .collect()
}

/// A light worked out: for which frame and where on the map, the body's and the legs'.
#[derive(Clone, Copy)]
struct Last {
    frame: u64,
    place: [f32; 2],
    light: Gathered,
    /// How far above its feet the object's draws reached in the frame before, and reach so far
    /// in this one (game pixels).
    height: f32,
    reached: f32,
    /// How high above the ground the middle of its points is, in a person's heights (eased), and those of this frame so far:
    /// their sum and how many. Not its top: a crawling monster's raised arms would make its trunk a leg.
    middle: f32,
    rises: [f32; 2],
    /// The widest any of its draws has been (game pixels; kept, so a pose doesn't change its light).
    wide: f32,
    /// The side its rim light is for, 1 right, -1 left (`side_of`); where that light stands on its
    /// way there (`light_angle`), and how fast it swings (radians a second).
    side: f32,
    angle: f32,
    speed: f32,
    /// How it walks, map pixels a second (`walk`), and the way it has left (`way_left`) with how
    /// fast that shrinks.
    walk: [f32; 2],
    left: Option<f32>,
    pace: f32,
}

/// The dinghy as last drawn: for which frame, where on the map, its size (game pixels), its light and
/// how much of a rim light its place leaves (`rim_shade`).
struct Dinghy {
    frame: u64,
    place: [f32; 2],
    size: [f32; 2],
    light: [f32; 3],
    shade: f32,
}

impl Dinghy {
    /// How much of someone standing at map pixel `feet` is in it: 1 well inside, 0 at its edge and
    /// beyond, so its light gives way softly as they step out.
    fn holds(&self, feet: [f32; 2]) -> f32 {
        let [x, y]: [f32; 2] = std::array::from_fn(|k| (feet[k] - self.place[k]) / (self.size[k] / 2.0));
        1.0 - smoothstep((0.6, 1.0), x.hypot(y))
    }
}

/// A rim light: its colour (linear) and where it stands, right and down on screen (a unit vector).
#[derive(Clone, Copy, Debug, Default)]
pub struct Rim {
    pub colour: [f32; 3],
    pub from: [f32; 2],
    /// How far it reaches into the body, in game pixels.
    pub width: f32,
    /// How tall the body is, in game pixels.
    pub tall: f32,
    /// It falls on the weapon in the character's hands, which has an outline of its own.
    pub weapon: bool,
    /// How much of it the scenery's shadow leaves (`rim_shade`).
    pub shade: f32,
    /// The colour of the scenery around the body and under it, as bright as white; 0 where nothing is known.
    pub place: [f32; 3],
}

impl Rim {
    /// An object's rim light as it falls on this model of it; a small item has none.
    fn on(self, kind: Kind) -> Rim {
        let rim = Rim { colour: self.colour.map(|v| v * self.shade), ..self };
        match kind {
            Kind::Body | Kind::LargeItem => rim,
            Kind::Weapon => Rim { width: rim.width * WEAPON_RIM_WIDTH, weapon: true, ..rim },
            Kind::SmallItem => Rim { colour: [0.0; 3], ..rim },
        }
    }
}

/// A lit model.
#[derive(Clone, Copy)]
enum Kind {
    Body,
    Weapon,
    /// A chest, or an item the smooth models name (the oxygen cylinders, a barrel).
    LargeItem,
    SmallItem,
}

/// The body's light, the legs' and the rim's.
type Gathered = ([f32; 3], [[f32; 3]; LEG_COLUMNS * LEG_ROWS], Rim);

#[derive(Default)]
struct State {
    cells: Option<Cells>,
    /// The log of the running mean colour of the cells in view.
    mean: Option<[f32; 3]>,
    /// The mean brightness of the cells in view now, which the rim light goes by.
    in_view: f32,
    /// When the mean last moved (`Clock::now`).
    moved: Option<Duration>,
    /// A location was loaded: the mean starts over.
    reset: bool,
    /// The frame being drawn (`new_frame`), and the one the cells and the mean are of.
    frame: u64,
    updated: Option<u64>,
    /// How far the rim light moves toward its new value this frame (`RIM_SECONDS`).
    follow: f32,
    /// The seconds since the frame before.
    step: f32,
    /// Each object's last light: for the other parts of it drawn in the same frame.
    last: HashMap<WorldObject, Last>,
    dinghy: Option<Dinghy>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State { reset: true, ..State::default() });
    /// The model `object_draw` draws now is lit (a body, a weapon in hand, an item).
    static LIT_MODEL: Cell<bool> = const { Cell::new(false) };
    /// The character whose body it is.
    static CHARACTER: Cell<Option<Character>> = const { Cell::new(None) };
    /// What it is, which decides its rim light.
    static KIND: Cell<Kind> = const { Cell::new(Kind::SmallItem) };
    /// Its object: a character's own body its character, else the location's object drawing
    /// (the weapon in a character's hands: the character).
    static OBJECT: Cell<Option<WorldObject>> = const { Cell::new(None) };
    /// The last mesh faces call came from a lit model's part (`object_draw`'s parts).
    static PART: Cell<bool> = const { Cell::new(false) };
    /// Each shadow caster's feet on screen (game pixels) and their depth there, as last found.
    static FEET: RefCell<HashMap<WorldObject, [f32; 3]>> = RefCell::new(HashMap::new());
}

/// Whether anything needs the lit bodies: the light on the characters, the rim light or a flame
/// kept off the characters in front of it (flame.rs), a fire on them (fire.rs) or their edges
/// smoothed (renderer/smaa.rs), which need only their outlines.
fn on() -> bool {
    let s = crate::state();
    s.scenery_light || s.rim_light || crate::render::model_light::on() || s.flame_behind_characters || s.volumetric_fire || s.smaa
}

/// A location was loaded (depth_calibration.rs).
pub fn new_location() {
    STATE.with_borrow_mut(|s| {
        s.reset = true;
        s.last.clear();
        s.dinghy = None;
    });
    FEET.with_borrow_mut(|f| f.clear());
}

/// The window goes back from the original's look to the port's (original_look.rs, `switch`): the
/// mean starts over from what is in view. It stood still meanwhile, and eased from
/// what was in view before, the bodies' brightness would drift after the switch if the camera had moved.
pub fn look_returned() {
    STATE.with_borrow_mut(|s| s.reset = true);
}

/// A frame was shown (ddraw.rs, `Flip`): the next draws are another's.
pub fn new_frame() {
    STATE.with_borrow_mut(|s| s.frame += 1);
}

/// From the hook on `object_draw`, before it draws: whether the model that follows is lit, and
/// whose it is.
pub fn note_model(model: Model) {
    if on() {
        let from = caller();
        LIT_MODEL.set(in_location() && [BODY_DRAW, WEAPON_DRAW, ITEM_DRAW, ITEM_PULSE_DRAW].contains(&from));
        KIND.set(match from {
            BODY_DRAW => Kind::Body,
            WEAPON_DRAW => Kind::Weapon,
            _ if crate::state().rim_light && DRAWING_OBJECT.get().and_then(|o| o.as_item()).is_some_and(|i| i.is_chest() || crate::render::models::is_named(model)) => Kind::LargeItem,
            _ => Kind::SmallItem,
        });
        CHARACTER.set(if from == BODY_DRAW { body_owner() } else { None });
        // The weapon of a body fading out is drawn when the current object is another (whole_fade.rs).
        let holder = if from == BODY_DRAW { CHARACTER.get() } else { crate::render::flame::owner().filter(|_| from == WEAPON_DRAW) };
        OBJECT.set(holder.map(|c| c.object()).or(if from == BODY_DRAW { None } else { DRAWING_OBJECT.get() }));
    }
}

/// Whether a location is on screen, not the menu or the inventory.
pub fn in_location() -> bool {
    CURRENT_SCREEN.get() == SCREEN_LOCATION
}

/// After `object_draw`: what draws its meshes outside it (the inventory's hero, its parts drawn
/// without `object_draw`) is not lit.
pub fn model_drawn() {
    LIT_MODEL.set(false);
}

/// From the hook on the mesh faces routines (hooks.rs), before the original runs: whether the
/// draw that follows is a lit model's part (only `mesh_part_draw` draws an object's parts; the
/// enemy attack effects and the facing arrows call the same routines for their own meshes).
pub fn note_part(_faces: Option<MeshFaces>, _count: i32) {
    PART.set(on() && LIT_MODEL.get() && is_mesh_part_draw(caller()));
}

/// After `note_part`: the character whose body's part is drawn, for its fire (fire.rs).
pub fn body_part() -> Option<Character> {
    CHARACTER.get().filter(|_| PART.get())
}

/// A shadow caster's feet on screen and how far before the camera they are (render/shadows/penumbra.rs).
pub fn note_feet(object: Option<WorldObject>, [x, y]: [f32; 2], far: f32) {
    if let Some(o) = object.filter(|_| on()) {
        FEET.with_borrow_mut(|f| {
            if f.len() < 256 || f.contains_key(&o) {
                f.insert(o, [x, y, far * SCREEN_DEPTH]);
            }
        });
    }
}

/// The scenery's light on a draw: factors on its colours (in the game's colours' terms, not
/// linear) for its body and over its legs, and whether to show the light alone
/// (`--scenery-light-debug`).
#[derive(Clone, Copy, Debug)]
pub struct Light {
    pub body: [f32; 3],
    /// The legs' grid, row by row from the feet up, each row's columns left to right.
    pub legs: [[f32; 3]; LEG_COLUMNS * LEG_ROWS],
    /// The feet on screen (game pixels, before the world's shift) and the grid's spacing.
    pub feet: [f32; 2],
    pub spacing: [f32; 2],
    /// The feet's depth in the picture, and how high above them the middle of the body is (`Last::middle`).
    pub feet_depth: f32,
    pub middle: f32,
    /// The object whose outline the draw is part of (all it draws is one shape), and the light
    /// along it.
    pub outline: Option<WorldObject>,
    pub rim: Option<Rim>,
    /// A body fading out, which joins the outlines of those drawn before it.
    pub fading: bool,
    /// An effect pass over a body just drawn (`over_body`).
    pub over_body: bool,
    /// A weapon, an item, or scenery drawn as a body (crates): flat panels, unlike a hero's or an enemy's body.
    pub is_thing: bool,
    /// The colour of the place (`Rim::place`).
    pub place: [f32; 3],
    /// What to show: 0 the picture, 1 the light alone, 2 the rim light alone.
    pub debug: u32,
}

impl Light {
    /// The same for a see-through draw: a large item pulsing near a hero and a body fading out as a
    /// whole (whole_fade.rs) keep their outline and their rim light, which pulses or fades with them.
    /// Face by face (`--no-whole-fades`) a body has no rim light and takes no part in an outline, but a
    /// burning one for its own flame (flame.rs). Neither hides a flame.
    pub fn see_through(self) -> Light {
        if matches!(KIND.get(), Kind::LargeItem) {
            return self;
        }
        if crate::render::whole_fade::drawing_body() {
            return Light { fading: self.outline.is_some(), ..self };
        }
        let outline = self.outline.filter(|&o| crate::render::flame::fading(o));
        Light { outline, rim: None, fading: outline.is_some(), ..self }
    }

    /// The same for an effect pass over a body (frozen, electrified; Runtime/Models.md, "Effect passes
    /// over a model"): no rim light of its own, and no part in the outlines. Its shape is the body's,
    /// there already: drawn over it as another's, it made the body's inside count as outside, and the
    /// rim light covered whole limbs.
    pub fn over_body(self) -> Light {
        Light { outline: None, rim: None, over_body: true, ..self }
    }
}

/// The scenery's light on this Direct3D draw (`vertices` in game pixels), if it is lit. Lit: a
/// triangle list from the game's mesh index list after a lit model's part was noted, not in F1's
/// original look (whose 3D the original lit evenly).
pub fn light(kind: u32, index_at: u32, vertices: &[Vertex]) -> Option<Light> {
    let s = crate::state();
    if !on() || !PART.get() || kind != 4 || !is_mesh_index_list(index_at) {
        return None;
    }
    if crate::game::motion::facing_arrows::drawing() || crate::render::original_look::drawing() {
        return None;
    }
    let (strength, sigma, debug) = (s.scenery_light_strength, s.scenery_light_depth, s.scenery_light_debug);
    let now = s.clock.now();
    let object = OBJECT.get();
    let view = crate::render::zoom::View::now();
    let at = object.and_then(|o| FEET.with_borrow(|f| f.get(&o).copied())).or_else(|| {
        vertices.iter().max_by(|a, b| a.y.total_cmp(&b.y)).map(|v| [v.x, v.y, v.z])
    });
    let (at, feet_depth) = (at.map(|[x, y, _]| [x, y]), at.map_or(0.0, |a| a[2]));
    let rises = at.and_then(|[x, y]| crate::render::model_light::heights([x, y, feet_depth], vertices));
    let mut middle = MIDDLE;
    let light = if !s.scenery_light && !s.rim_light && !s.place_colour { None } else { STATE.with_borrow_mut(|st| {
        st.update(now);
        let mean = st.mean?.map(f32::exp);
        let at = at?;
        // The object's place and size on the map (map pixels).
        let place = view.map_point(at);
        let top = vertices.iter().fold(0.0f32, |t, v| t.max(at[1] - v.y)) / view.zoom;
        let before = object.and_then(|o| st.last.get_mut(&o));
        let (left_end, right_end) = vertices.iter().fold((f32::MAX, f32::MIN), |(a, b), v| (a.min(v.x), b.max(v.x)));
        let wide = before.as_ref().map_or(0.0, |l| l.wide).max((right_end - left_end) / view.zoom);
        let spread = spread_of(wide);
        let mut height = HEIGHT;
        if let Some(l) = before {
            middle = l.middle;
            if l.frame == st.frame {
                l.reached = l.reached.max(top);
                l.wide = wide;
                l.rises = rises.map_or(l.rises, |r| [l.rises[0] + r[0], l.rises[1] + r[1]]);
                if l.place == place {
                    return Some(l.light);
                }
            }
            height = if l.frame == st.frame { l.height } else { l.reached }.max(8.0);
            if l.frame != st.frame && l.rises[1] > 0.0 {
                let now = l.rises[0] / l.rises[1];
                middle = if l.middle == MIDDLE { now } else { l.middle + (now - l.middle) * st.follow };
            }
        }
        let cells = st.cells.as_ref()?;
        let mist = MIST_LIGHT * crate::render::mist::amount();
        let shown = |(local, share): ([f32; 3], f32)| if debug == 2 { [share; 3] } else { factor(local, mean, strength, BRIGHTNESS.0, mist) };
        let last = object.and_then(|o| st.last.get(&o)).filter(|l| l.frame + 1 >= st.frame);
        let (mut side, mut angle, mut speed, mut lit) = (1.0, 0.0, 0.0, Rim::default());
        let (mut walking, mut left, mut pace) = ([0.0; 2], None, 0.0);
        if s.rim_light {
            (walking, left, pace) = match last {
                Some(l) if l.frame == st.frame => (l.walk, l.left, l.pace),
                Some(l) => {
                    let left = CHARACTER.get().and_then(way_left);
                    // The first frame of a walk, its last or a new one's: the pace as it was.
                    let gone = l.left.zip(left).map(|(a, b)| (a - b) / st.step.max(1e-3)).filter(|&v| v > 0.0);
                    (walk(l.walk, l.place, place, st.step), left, gone.map_or(l.pace, |v| v + (l.pace - v) * (-st.step / WALK_SECONDS).exp()))
                }
                None => Default::default(),
            };
            let time = left.map_or(0.0, |left| (left / pace.max(1e-3)).min(SIDE_AHEAD));
            let ahead = std::array::from_fn(|k| place[k] + walking[k] * time);
            let Surroundings { brighter, reach } = cells.surroundings(ahead, height, st.in_view);
            let shaded = crate::render::model_light::shaded_from();
            let brighter = shaded.map_or(brighter, |s| toward_shading(brighter, s));
            let end = left.is_some() && time < SIDE_AHEAD;
            let wanted = side_of(brighter, last.map(|l| l.side), if end { RIM_KEEP_AT_END } else { RIM_KEEP });
            side = wanted;
            let stands = light_angle(brighter, side);
            (angle, speed) = last.map_or((stands, 0.0), |l| swing(l.angle, l.speed, stands, st.step));
            let mut now = rim(cells.around(place, height), reach, light_from(angle));
            now.colour = now.colour.map(|v| v * s.rim_light_strength);
            // Eased from the frame before's; where it stands is already.
            let from = last.map_or(now, |l| l.light.2);
            let ease = |a: f32, b: f32| a + (b - a) * st.follow;
            lit = Rim { colour: std::array::from_fn(|k| ease(from.colour[k], now.colour[k])), from: now.from, width: ease(from.width, now.width), tall: ease(from.tall, height), weapon: false, shade: 1.0, place: [0.0; 3] };
        }
        let gathered = cells.gather(place, sigma, mean, &BODY_WINDOW, spread);
        if s.place_colour {
            let now = place_colour(cells.around(place, height), gathered.0);
            let from = last.map(|l| l.light.2.place).filter(|p| *p != [0.0; 3]).unwrap_or(now);
            lit.place = std::array::from_fn(|k| from[k] + (now[k] - from[k]) * st.follow);
        }
        lit.shade = rim_shade(luminance(gathered.0) / luminance(mean).max(1e-4), strength, mist);
        let body = shown(gathered);
        let ground = cells.ground(place);
        let patch = Patch::read(cells.legs_part(place), &cells.shown);
        let legs: [[f32; 3]; LEG_COLUMNS * LEG_ROWS] = std::array::from_fn(|i| {
            let (row, column) = (i / LEG_COLUMNS, i % LEG_COLUMNS);
            let at = [place[0] + (column as f32 - (LEG_COLUMNS - 1) as f32 / 2.0) * LEG_SPACING.0, place[1] - row as f32 * LEG_SPACING.1];
            let (local, share) = pixels(&patch, at, ground, sigma, mean);
            let own = if debug == 2 { [share; 3] } else { factor(local, mean, (strength * LEG_CONTRAST).min(1.0), LEG_LOW, mist) };
            let strength = (2.0 - spread).max(0.0) * (1.0 - row as f32 / LEG_ROWS as f32);
            std::array::from_fn(|k| body[k] + (own[k] - body[k]) * strength)
        });
        let is_dinghy = object.is_some_and(|o| o.is_named(DINGHY));
        let aboard = st.dinghy.as_ref().filter(|d| !is_dinghy && d.frame + 1 >= st.frame).map(|d| (d.holds(place), d.light, d.shade));
        let (body, legs) = aboard.map_or((body, legs), |(share, light, shade)| {
            lit.shade += (shade - lit.shade) * share;
            let toward = |own: [f32; 3]| std::array::from_fn(|k| own[k] + (light[k] - own[k]) * share);
            (toward(body), legs.map(toward))
        });
        if is_dinghy {
            let (top, bottom) = vertices.iter().fold((f32::MAX, f32::MIN), |(a, b), v| (a.min(v.y), b.max(v.y)));
            st.dinghy = Some(Dinghy { frame: st.frame, place, size: [(right_end - left_end) / view.zoom, (bottom - top) / view.zoom], light: body, shade: lit.shade });
        }
        let (body, legs) = if s.scenery_light { (body, legs) } else { ([1.0; 3], [[1.0; 3]; LEG_COLUMNS * LEG_ROWS]) };
        if let Some(o) = object {
            if st.last.len() < 256 || st.last.contains_key(&o) {
                st.last.insert(o, Last { frame: st.frame, place, light: (body, legs, lit), height, reached: top, middle, rises: rises.unwrap_or_default(), wide, side, angle, speed, walk: walking, left, pace });
            }
        }
        Some((body, legs, lit))
    }) };
    let unlit = light.is_none();
    let light = light.unwrap_or(([1.0; 3], [[1.0; 3]; LEG_COLUMNS * LEG_ROWS], Rim::default()));
    Some(Light { body: light.0, legs: light.1, feet: at.unwrap_or([0.0, f32::MAX]), spacing: [LEG_SPACING.0 * view.zoom, LEG_SPACING.1 * view.zoom], feet_depth, middle, outline: object, rim: (s.rim_light && !unlit && object.is_some()).then_some(light.2.on(KIND.get())), fading: false, over_body: false, is_thing: !matches!(KIND.get(), Kind::Body) || object.is_some_and(|o| !o.is_fighter()), place: light.2.place, debug: match debug { _ if unlit => 0, 0 => 0, 3 => 2, _ => 1 } })
}

impl State {
    /// The cells for the location's map (made anew when the map changed) and the running mean
    /// eased toward the cells in view, once a frame.
    fn update(&mut self, now: Duration) {
        if self.updated == Some(self.frame) {
            return;
        }
        let Some((key, w, h)) = crate::render::background_plane::map_for_light() else { return };
        let new = self.cells.as_ref().is_none_or(|c| c.key != key);
        if new {
            self.cells = Some(Cells::new(key, w, h));
            self.reset = true;
        }
        let Some(cells) = &mut self.cells else { return };
        let camera = CAMERA;
        let at = [camera.x().get(), camera.y().get()];
        let view = [at[0] + camera.clip_left().get(), at[1] + camera.clip_top().get(), at[0] + camera.clip_right().get() + 1, at[1] + camera.clip_bottom().get() + 1];
        cells.show(sprites_shown(view), new);
        let Some(view) = cells.mean(view) else { return };
        // The rim light doesn't wait for the running mean: where the camera had just come from a bright
        // place, a character in a dark one counted as far from any light and had none for seconds.
        self.in_view = luminance(view);
        let view = view.map(|v| v.max(1e-4).ln());
        let rate = match (self.moved, self.mean) {
            (Some(t), Some(_)) if !self.reset => 1.0 - (-now.saturating_sub(t).as_secs_f32() / ADAPT_SECONDS).exp(),
            _ => 1.0,
        };
        self.step = self.moved.map_or(0.0, |t| now.saturating_sub(t).as_secs_f32());
        self.follow = self.moved.map_or(1.0, |t| 1.0 - (-now.saturating_sub(t).as_secs_f32() / RIM_SECONDS).exp());
        let old = self.mean.unwrap_or(view);
        self.mean = Some(std::array::from_fn(|i| old[i] + (view[i] - old[i]) * rate));
        self.moved = Some(now);
        self.updated = Some(self.frame);
        self.reset = false;
    }
}

/// The light around a body (`Cells::surroundings`).
struct Surroundings {
    /// Which way it is brighter: right and down on screen, against all the light gathered (0:
    /// alike all round, 1: all from one way).
    brighter: [f32; 2],
    /// How much of it reaches the body, against the picture's mean brightness.
    reach: f32,
}

impl Cells {
    /// No cells yet for a map of `w` × `h` game pixels.
    fn new(key: u64, w: usize, h: usize) -> Cells {
        let (width, height) = (w.div_ceil(CELL), h.div_ceil(CELL));
        Cells { key, width, height, cells: vec![[0.0; 5]; width * height], map: (w, h), shown: Vec::new(), places: Vec::new() }
    }

    /// The cells touching `rect` (map pixels, the end exclusive) made from the scenery, which
    /// `read` gives part by part, a few rows of cells at a time.
    fn fill(&mut self, rect: [usize; 4], read: impl Fn([usize; 4]) -> Patch) {
        const ROWS_AT_ONCE: usize = 8 * CELL;
        let (w, h) = self.map;
        let (left, right) = (rect[0] / CELL * CELL, rect[2].next_multiple_of(CELL).min(w));
        for top in (rect[1] / CELL * CELL..rect[3]).step_by(ROWS_AT_ONCE) {
            let patch = read([left, top, right, (top + ROWS_AT_ONCE).min(rect[3].next_multiple_of(CELL)).min(h)]);
            self.shrink(&patch);
        }
    }

    /// The cells `patch` covers (whole ones), made from it.
    fn shrink(&mut self, patch: &Patch) {
        let [left, top, right, bottom] = patch.rect;
        for cy in top / CELL..bottom.div_ceil(CELL) {
            for cx in left / CELL..right.div_ceil(CELL) {
                let (xs, ys) = (cx * CELL..((cx + 1) * CELL).min(right), cy * CELL..((cy + 1) * CELL).min(bottom));
                let pixels = (xs.len() * ys.len()) as f32;
                let mut c = [0.0f32; 5];
                for y in ys {
                    for x in xs.clone() {
                        if let Some((colour, z)) = patch.at(x as i32, y as i32) {
                            for k in 0..3 {
                                c[k] += colour[k];
                            }
                            c[3] += 1.0;
                            c[4] += z;
                        }
                    }
                }
                self.cells[cy * self.width + cx] = c.map(|v| v / pixels);
            }
        }
    }

    /// Shows the background sprites `now`: the cells made anew where one came, went, moved or
    /// changed its frame (`all`: everywhere, for a new map).
    fn show(&mut self, now: Vec<Shown>, all: bool) {
        if now == self.shown && !all {
            return;
        }
        let places: Vec<_> = now.iter().map(|s| self.place(s)).collect();
        let changed: Vec<[usize; 4]> = if all {
            vec![[0, 0, self.map.0, self.map.1]]
        } else {
            let went = self.shown.iter().zip(&self.places).filter(|(s, _)| !now.contains(s));
            let came = now.iter().zip(&places).filter(|(s, _)| !self.shown.contains(s));
            went.chain(came).filter_map(|(_, place)| *place).collect()
        };
        for rect in changed {
            self.fill(rect, |part| Patch::read(part, &now));
        }
        self.shown = now;
        self.places = places;
    }

    /// The part of the map a sprite's frame covers (map pixels, the end exclusive), if any.
    fn place(&self, &(colours, depths, frame, at): &Shown) -> Option<[usize; 4]> {
        let f = guest_frame(colours.or(depths)?, frame)?;
        let clamp = |v: i32, last: usize| v.clamp(0, last as i32) as usize;
        let r = [clamp(at[0], self.map.0), clamp(at[1], self.map.1), clamp(at[0] + f.width as i32, self.map.0), clamp(at[1] + f.height as i32, self.map.1)];
        (r[0] < r[2] && r[1] < r[3]).then_some(r)
    }

    /// The Z of the ground under map pixel `feet` (the cells'), if there is scenery there.
    fn ground(&self, feet: [f32; 2]) -> Option<f32> {
        let under = self.sample([feet[0] / CELL as f32, feet[1] / CELL as f32]);
        (under[3] > 0.001).then(|| under[4] / under[3])
    }

    /// The light around a body `height` pixels high standing at map pixel `feet`, per direction
    /// (`RIM_WAYS`), linear.
    fn around(&self, feet: [f32; 2], height: f32) -> [[f32; 3]; RIM_WAYS] {
        let middle = [feet[0], feet[1] - height / 2.0];
        std::array::from_fn(|i| {
            let (down, right) = (i as f32 * std::f32::consts::TAU / RIM_WAYS as f32).sin_cos();
            let (mut sum, mut weight) = ([0.0f32; 3], 0.0f32);
            for (out, w) in RIM_TAPS {
                let at = [middle[0] + right * (height * RIM_ACROSS + out), middle[1] + down * (height / 2.0 + out)];
                let c = self.sample([at[0] / CELL as f32, at[1] / CELL as f32]);
                for k in 0..3 {
                    sum[k] += w * c[k];
                }
                weight += w * c[3];
            }
            if weight > 0.01 { sum.map(|v| v / weight) } else { [0.0; 3] }
        })
    }

    /// Where the light around a body (as `around`) comes from, against the picture's mean
    /// brightness `mean` (`LIGHT_TAPS`). In strongly coloured light it comes from where the scenery
    /// has that colour: the white ground beyond a red glow is brighter, but does not light a body
    /// that stands in the red.
    fn surroundings(&self, feet: [f32; 2], height: f32, mean: f32) -> Surroundings {
        let middle = [feet[0], feet[1] - height / 2.0];
        let around = self.around(feet, height);
        let here: [f32; 3] = std::array::from_fn(|k| around.iter().map(|c| c[k]).sum());
        let own = smoothstep(LIGHT_COLOURED, coloured(here));
        let (mut toward, mut total, mut weight, mut reach) = ([0.0f32; 2], 0.0f32, 0.0f32, 0.0f32);
        for i in 0..LIGHT_WAYS {
            let (down, right) = (i as f32 * std::f32::consts::TAU / LIGHT_WAYS as f32).sin_cos();
            for (out, w) in LIGHT_TAPS {
                weight += w;
                let at = [middle[0] + right * out, middle[1] + down * out];
                // Beyond the map nothing shines (`sample` would repeat its edge).
                if at[0] < 0.0 || at[1] < 0.0 || at[0] >= self.map.0 as f32 || at[1] >= self.map.1 as f32 {
                    continue;
                }
                let c = self.sample(at.map(|v| v / CELL as f32));
                let c = [c[0], c[1], c[2]];
                let l = luminance(c);
                let l = w * l * l / (l + mean).max(1e-6);
                reach += l;
                let l = l * (1.0 + own * (alike(c, here).powi(2) - 1.0));
                toward = [toward[0] + right * l, toward[1] + down * l];
                total += l;
            }
        }
        Surroundings { brighter: toward.map(|v| v / total.max(1e-9)), reach: reach / weight / mean.max(1e-4) }
    }

    /// The scenery the legs' samples of an object standing at map pixel `feet` read.
    fn legs_part(&self, feet: [f32; 2]) -> [usize; 4] {
        let across = (LEG_COLUMNS - 1) as f32 / 2.0 * LEG_SPACING.0 + 2.0 * LEG_REACH.0 + 1.0;
        let (up, down) = ((LEG_ROWS - 1) as f32 * LEG_SPACING.1 + 2.0 * LEG_REACH.1 + 1.0, 2.0 * LEG_REACH.1 + 1.0);
        let x = |v: f32| v.clamp(0.0, self.map.0 as f32) as usize;
        let y = |v: f32| v.clamp(0.0, self.map.1 as f32) as usize;
        [x((feet[0] - across).floor()), y((feet[1] - up).floor()), x((feet[0] + across).ceil() + 1.0), y((feet[1] + down).ceil() + 1.0)]
    }

    /// The cells' values at `p` (in cells), between the four nearest (clamped at the edges).
    fn sample(&self, p: [f32; 2]) -> [f32; 5] {
        let x = (p[0] - 0.5).clamp(0.0, (self.width - 1) as f32);
        let y = (p[1] - 0.5).clamp(0.0, (self.height - 1) as f32);
        let (x0, y0) = (x as usize, y as usize);
        let (x1, y1) = ((x0 + 1).min(self.width - 1), (y0 + 1).min(self.height - 1));
        let (fx, fy) = (x - x0 as f32, y - y0 as f32);
        let at = |x: usize, y: usize| self.cells[y * self.width + x];
        let (a, b, c, d) = (at(x0, y0), at(x1, y0), at(x0, y1), at(x1, y1));
        std::array::from_fn(|i| (a[i] * (1.0 - fx) + b[i] * fx) * (1.0 - fy) + (c[i] * (1.0 - fx) + d[i] * fx) * fy)
    }

    /// The mean linear colour of the cells within `rect` (map pixels, the end exclusive),
    /// weighted by their share of pixels with a depth.
    fn mean(&self, rect: [i32; 4]) -> Option<[f32; 3]> {
        let cell = |v: i32, last: usize| (v.max(0) as usize / CELL).min(last);
        let (x0, x1) = (cell(rect[0], self.width - 1), cell(rect[2] - 1, self.width - 1));
        let (y0, y1) = (cell(rect[1], self.height - 1), cell(rect[3] - 1, self.height - 1));
        let mut sum = [0.0f32; 4];
        for y in y0..=y1 {
            for c in &self.cells[y * self.width + x0..=y * self.width + x1] {
                for i in 0..4 {
                    sum[i] += c[i];
                }
            }
        }
        (sum[3] > 0.0).then(|| [sum[0] / sum[3], sum[1] / sum[3], sum[2] / sum[3]])
    }

    /// The light where an object stands at map pixel `feet`, over `window`: its taps, nearer ones
    /// counting more, each as much as its Z is within `sigma` of the ground's under the feet;
    /// where little scenery is near in depth, `mean` makes up the rest. Also the share of the
    /// weight the scenery gave (for `--scenery-light-debug 2`).
    fn gather(&self, feet: [f32; 2], sigma: f32, mean: [f32; 3], window: &Window, spread: f32) -> ([f32; 3], f32) {
        let at = [feet[0] / CELL as f32, feet[1] / CELL as f32];
        let under = self.sample(at);
        let ground = (under[3] > 0.001).then(|| under[4] / under[3]);
        let (mut sum, mut weight, mut near_all) = ([0.0f32; 3], 0.0f32, 0.0f32);
        let wider = |taps: i32| (taps as f32 * spread).round() as i32;
        for j in wider(window.rows.0)..=wider(window.rows.1) {
            for i in -wider(window.across)..=wider(window.across) {
                let (x, y) = (i as f32 / spread, j as f32 / spread - window.centre);
                let near = (-0.5 * (x * x + y * y) / (window.reach * window.reach)).exp();
                near_all += near;
                let c = self.sample([at[0] + i as f32 * window.step, at[1] + j as f32 * window.step]);
                if c[3] <= 0.001 {
                    continue;
                }
                let gate = ground.map_or(0.0, |g| (c[4] / c[3] - g) / sigma);
                let w = near * (-gate * gate).exp();
                for k in 0..3 {
                    sum[k] += w * c[k];
                }
                weight += w * c[3];
            }
        }
        let prior = window.prior * near_all;
        (std::array::from_fn(|k| (sum[k] + prior * mean[k]) / (weight + prior)), weight / (weight + prior))
    }
}

/// Over how much more of the scenery the light of an object drawn `wide` game pixels wide is
/// gathered (`WIDE`).
fn spread_of(wide: f32) -> f32 {
    (wide / WIDE).max(1.0)
}

/// The game's 8-bit colour values in linear light.
static LINEAR: std::sync::LazyLock<[f32; 256]> = std::sync::LazyLock::new(|| std::array::from_fn(|v| (v as f32 / 255.0).powf(2.2)));

/// The light at map pixel `at` from the scenery's own pixels around it (`patch`), nearer ones
/// counting more (`LEG_REACH`), each as much as its Z is within `sigma` of `ground`; `mean` makes
/// up for few. Also the share the scenery gave.
fn pixels(patch: &Patch, at: [f32; 2], ground: Option<f32>, sigma: f32, mean: [f32; 3]) -> ([f32; 3], f32) {
    let (rx, ry) = ((2.0 * LEG_REACH.0) as i32, (2.0 * LEG_REACH.1) as i32);
    let (cx, cy) = (at[0].round() as i32, at[1].round() as i32);
    let (mut sum, mut weight, mut near_all) = ([0.0f32; 3], 0.0f32, 0.0f32);
    for y in cy - ry..=cy + ry {
        for x in cx - rx..=cx + rx {
            let (dx, dy) = ((x as f32 - at[0]) / LEG_REACH.0, (y as f32 - at[1]) / LEG_REACH.1);
            let near = (-0.5 * (dx * dx + dy * dy)).exp();
            near_all += near;
            let Some((colour, z)) = patch.at(x, y) else { continue };
            let gate = ground.map_or(0.0, |g| (z - g) / sigma);
            let w = near * (-gate * gate).exp();
            for k in 0..3 {
                sum[k] += w * colour[k];
            }
            weight += w;
        }
    }
    let prior = LEG_PRIOR * near_all;
    (std::array::from_fn(|k| (sum[k] + prior * mean[k]) / (weight + prior)), weight / (weight + prior))
}

fn rgb565(p: u16) -> [u8; 3] {
    let (r, g, b) = ((p >> 11) & 31, (p >> 5) & 63, p & 31);
    [((r << 3) | (r >> 2)) as u8, ((g << 2) | (g >> 4)) as u8, ((b << 3) | (b >> 2)) as u8]
}

/// The opaque pixels of `frame`, its corner at map point `at`, over `pixels`, the part `rect` of
/// the map.
fn draw_over(pixels: &mut [u16], rect: [usize; 4], frame: &SpriteFrame, at: [i32; 2]) {
    let [left, top, right, bottom] = rect.map(|v| v as i32);
    for y in at[1].max(top)..(at[1] + frame.height as i32).min(bottom) {
        for x in at[0].max(left)..(at[0] + frame.width as i32).min(right) {
            if let Some(p) = frame.pixels[(y - at[1]) as usize * frame.width + (x - at[0]) as usize] {
                pixels[((y - top) * (right - left) + x - left) as usize] = p;
            }
        }
    }
}

fn luminance(c: [f32; 3]) -> f32 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}

/// How far apart a colour's strongest and weakest part are: 0 grey, 1 pure.
fn coloured(c: [f32; 3]) -> f32 {
    let most = c.iter().fold(1e-6f32, |a, &v| a.max(v));
    1.0 - c.iter().fold(most, |a, &v| a.min(v)) / most
}

/// How much of the tint of `of` a colour has, whatever their brightness: 0 grey or another tint,
/// 1 as strong a one.
fn alike(c: [f32; 3], of: [f32; 3]) -> f32 {
    let tint = |c: [f32; 3]| { let l = luminance(c).max(1e-6); c.map(|v| v / l - 1.0) };
    let (a, b) = (tint(c), tint(of));
    let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    (dot(a, b) / dot(b, b).max(1e-6)).clamp(0.0, 1.0)
}

/// 0 up to `from`, 1 past `to`, smoothly between.
fn smoothstep((from, to): (f32, f32), v: f32) -> f32 {
    let t = ((v - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Where the rim's light comes from where the light at each pixel shades the body from `shaded` (right and down): from
/// there, as a bright edge on the dark side of a body is a glow of its own. Only as that light comes from
/// the front, with no side darker, from where the scenery is `brighter`.
fn toward_shading(brighter: [f32; 2], shaded: [f32; 2]) -> [f32; 2] {
    let share = smoothstep(SHADED_ASIDE, shaded[0].abs());
    std::array::from_fn(|k| brighter[k] + (shaded[k] - brighter[k]) * share)
}

/// The side of a body the scenery is `brighter` on (`Cells::surroundings`), 1 right, -1 left; the
/// side it `was` on unless the other is brighter by more than `keep`.
fn side_of([right, _]: [f32; 2], was: Option<f32>, keep: f32) -> f32 {
    match was {
        Some(side) if right * side > -keep => side,
        _ if right < 0.0 => -1.0,
        _ => 1.0,
    }
}

/// The angle of the rim's light (`Last::angle`) and its speed `step` seconds later: toward
/// `wanted` as a critically damped spring moves, so it starts and ends softly at any frame rate.
fn swing(now: f32, speed: f32, wanted: f32, step: f32) -> (f32, f32) {
    let pull = 2.7 / SIDE_SECONDS;
    let (off, fade) = (now - wanted, (-pull * step).exp());
    let push = speed + pull * off;
    (wanted + (off + push * step) * fade, (speed - pull * push * step) * fade)
}

/// How far `character` still has to walk (the world's units), if it walks: over the points of the
/// step it does and those queued behind it with the turns between them, up to what else it is to
/// do (an attack).
fn way_left(character: Character) -> Option<f32> {
    character.action().get()?;
    let steps = steps_ahead(character).map(|step| (step.kind().get(), step));
    let mut points = steps.take_while(|&(kind, _)| kind == ACTION_WALK || kind == ACTION_TURN).filter(|&(kind, _)| kind == ACTION_WALK).map(|(_, step)| step.walk_point()).peekable();
    points.peek()?;
    let mut at = [character.x().get_checked()?.get(), character.y().get_checked()?.get()];
    Some(points.fold(0.0, |way, [x, y, _]| {
        let more = (x - at[0]).hypot(y - at[1]);
        at = [x, y];
        way + more
    }))
}

/// How an object walks (map pixels a second), which `was` its walk, `step` seconds after it stood
/// at `from`.
fn walk(was: [f32; 2], from: [f32; 2], to: [f32; 2], step: f32) -> [f32; 2] {
    let now: [f32; 2] = std::array::from_fn(|k| (to[k] - from[k]) / step.max(1e-3));
    if now[0].hypot(now[1]) > WALK_MOST {
        return [0.0; 2];
    }
    std::array::from_fn(|k| now[k] + (was[k] - now[k]) * (-step / WALK_SECONDS).exp())
}

/// The angle at which the rim's light comes to rest on its `side`, for scenery `brighter` that way:
/// from straight above, right above 0, as high as that light is (`RIM_HEIGHT`).
fn light_angle([right, down]: [f32; 2], side: f32) -> f32 {
    side * (std::f32::consts::FRAC_PI_2 - (-down).atan2((right * side).max(1e-4)).clamp(RIM_HEIGHT.0, RIM_HEIGHT.1))
}

/// Where a light at `angle` stands: right and down on screen, a unit vector.
fn light_from(angle: f32) -> [f32; 2] {
    [angle.sin(), -angle.cos()]
}

/// The rim light of a body with the light `around` it (linear), `reach` of it reaching it: one
/// light standing at `from` (`light_from`), in the colour of the light the body stands in: of all the
/// scenery around it, that on the light's side counting up to 1.6 times. That side alone can be a
/// nearly black strip at the edge of a red glow, whose red a body on grey ground beside it then had.
fn rim(around: [[f32; 3]; RIM_WAYS], reach: f32, from: [f32; 2]) -> Rim {
    let toward: [f32; RIM_WAYS] = std::array::from_fn(|i| {
        let (down, right) = (i as f32 * std::f32::consts::TAU / RIM_WAYS as f32).sin_cos();
        1.0 + (right * from[0] + down * from[1] - 0.4).max(0.0)
    });
    let whole: f32 = toward.iter().sum();
    let beside: [f32; 3] = std::array::from_fn(|k| (0..RIM_WAYS).map(|i| around[i][k] * toward[i]).sum::<f32>() / whole.max(1e-4));
    let near_light = smoothstep(RIM_NEAR, reach);
    // Grey where all is black.
    let near = beside.map(|v| v + 0.0005);
    let l = luminance(near).max(1e-6);
    let tint = near.map(|v| v / l);
    let faint = RIM_FAINT * smoothstep(RIM_DIM, reach) * (1.0 - (-l / RIM_BESIDE).exp());
    let strength = faint + (RIM_FULL - RIM_FAINT) * near_light * (1.0 - (-(l / RIM_BRIGHT).powi(2)).exp());
    let over = (tint.iter().fold(0.0f32, |a, &v| a.max(v)) / RIM_MOST).max(1.0);
    Rim { colour: tint.map(|v| strength * v / over), from, width: RIM_WIDTH.0 + (RIM_WIDTH.1 - RIM_WIDTH.0) * near_light, tall: 0.0, weapon: false, shade: 1.0, place: [0.0; 3] }
}

/// The colour (as bright as white) of the scenery `around` a body and of the ground it stands on (`under`), both linear, each
/// counting half: around alone, water beside a grey floor would colour who stands on it. In the game's colours' terms, and
/// limited (`PLACE`): it is the light on the body, not paint.
fn place_colour(around: [[f32; 3]; RIM_WAYS], under: [f32; 3]) -> [f32; 3] {
    let beside: [f32; 3] = std::array::from_fn(|k| around.iter().map(|a| a[k]).sum::<f32>() / RIM_WAYS as f32);
    let even = |c: [f32; 3]| {
        // Grey where all is black.
        let c = c.map(|v| v + 0.0005);
        c.map(|v| v / luminance(c))
    };
    let (beside, under) = (even(beside), even(under));
    let colour: [f32; 3] = std::array::from_fn(|k| (0.5 * (beside[k] + under[k])).powf(1.0 / 2.2).clamp(PLACE.0, PLACE.1));
    colour.map(|v| v / luminance(colour))
}

/// How much of the rim light is left on a body on ground `ratio` times as bright as the mean: none deep in
/// a shadow, most of it in a merely dim place. By the plain darkness of the place, without the body's
/// light's mercy on middling ground (`bend`), which lit the rim nearly everywhere.
fn rim_shade(ratio: f32, strength: f32, mist: f32) -> f32 {
    let f = ratio.max(1e-4).powf(strength).clamp(BRIGHTNESS.0, BRIGHTNESS.1);
    let far = f.ln() / strength.max(1e-3) / MIST_REACH;
    smoothstep(RIM_SHADE, f * (1.0 + mist * (-0.5 * far * far).exp()))
}

/// A brightness factor with what is above 1 lessened (`LIT`).
fn lit(f: f32) -> f32 {
    if f > 1.0 { 1.0 + (f - 1.0) * LIT } else { f }
}

/// The logarithm of a brightness ratio with middling darkness held back (`KNEE`).
fn bend(ratio: f32) -> f32 {
    if ratio < 0.0 { -ratio * ratio / (KNEE - ratio) } else { ratio }
}

/// The factor on the game's colours for the light `local` against the mean `mean` (both linear):
/// the brightness ratio (`bend`) to the power `strength`, limited (`low` to the brightest), times the
/// local colour's tint, kept by `COLOUR` share and limited; in the game's colours' terms (gamma
/// 2.2). The tint is the local colour against grey or against the mean's, whichever is less, and
/// none where they disagree: brown ground in a brown location is nothing special, and grey floor
/// beside bright cyan water is not red.
fn factor(local: [f32; 3], mean: [f32; 3], strength: f32, low: f32, mist: f32) -> [f32; 3] {
    let (lr, lm) = (luminance(local).max(1e-4), luminance(mean).max(1e-4));
    let ratio = (lr / lm).ln();
    let f = (strength * bend(ratio)).exp().clamp(low, BRIGHTNESS.1);
    // The mist's light, by the ratio as limited: past the limits it stays as it is there, or a
    // body on brighter ground yet would be darker again.
    let far = ratio.min(BRIGHTNESS.1.ln() / strength.max(1e-3)) / MIST_REACH;
    let f = lit(f * (1.0 + mist * (-0.5 * far * far).exp()));
    let tint: [f32; 3] = std::array::from_fn(|k| {
        let own = local[k] / lr;
        let against = own / (mean[k] / lm).max(1e-3);
        let t = if (own > 1.0) == (against > 1.0) { if (own - 1.0).abs() < (against - 1.0).abs() { own } else { against } } else { 1.0 };
        1.0 + (t - 1.0) * COLOUR
    });
    let l = luminance(tint).max(1e-4);
    std::array::from_fn(|k| (f * (tint[k] / l).clamp(TINT.0, TINT.1)).powf(1.0 / 2.2))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn light_as_the_mean_changes_nothing() {
        let f = factor([0.2, 0.1, 0.05], [0.2, 0.1, 0.05], 0.5, BRIGHTNESS.0, 0.0);
        assert!(f.iter().all(|v| (v - 1.0).abs() < 1e-5), "{f:?}");
    }

    #[test]
    fn darker_and_brighter_places_stay_within_the_limits() {
        let mean = [0.1; 3];
        let (low, high) = (BRIGHTNESS.0.powf(1.0 / 2.2), lit(BRIGHTNESS.1).powf(1.0 / 2.2));
        assert!((factor([1e-4; 3], mean, 0.5, BRIGHTNESS.0, 0.0)[0] - low).abs() < 1e-5);
        assert!((factor([10.0; 3], mean, 0.5, BRIGHTNESS.0, 0.0)[0] - high).abs() < 1e-5);
        // Twice the mean's light, softened by the square root.
        assert!((factor([0.2; 3], mean, 0.5, BRIGHTNESS.0, 0.0)[0] - lit(2f32.sqrt()).powf(1.0 / 2.2)).abs() < 1e-5);
    }

    #[test]
    fn ground_a_little_darker_than_the_mean_hardly_darkens_a_body() {
        let mean = [0.1; 3];
        let body = |v: f32| luminance(factor([v; 3], mean, 0.5, BRIGHTNESS.0, 0.0).map(|f| f.powf(2.2)));
        // Half the mean's light: far less than its square root takes. Near black: nearly the darkest.
        assert!(body(0.05) > 0.8 && body(0.002) < 0.3, "{} {}", body(0.05), body(0.002));
        assert!((1..60).all(|i| body(1e-4 * 1.12f32.powi(i)) >= body(1e-4 * 1.12f32.powi(i - 1))));
    }

    #[test]
    fn the_rim_light_goes_by_the_darkness_itself() {
        let shade = |ratio: f32| rim_shade(ratio, 0.5, 0.0);
        assert!(shade(1.0) == 1.0 && shade(0.1) < 0.6 && shade(0.02) < 0.15, "{} {}", shade(0.1), shade(0.02));
    }

    #[test]
    fn mist_brightens_a_body_on_middling_ground_most() {
        let mean = [0.1; 3];
        let gain = |v: f32| factor([v; 3], mean, 0.5, BRIGHTNESS.0, 0.3)[0] / factor([v; 3], mean, 0.5, BRIGHTNESS.0, 0.0)[0];
        assert!((gain(0.1) - lit(1.3).powf(1.0 / 2.2)).abs() < 1e-5);
        assert!(gain(0.01) < 1.001 && gain(0.03) < gain(0.1) && gain(0.3) < gain(0.1));
        // Brighter ground still gives a brighter body.
        let body = |v: f32| factor([v; 3], mean, 0.5, BRIGHTNESS.0, 0.3)[0];
        assert!((1..40).all(|i| body(0.01 * 1.15f32.powi(i)) >= body(0.01 * 1.15f32.powi(i - 1))));
    }

    #[test]
    fn grey_ground_gives_no_tint_beside_coloured_scenery() {
        let f = factor([0.1; 3], [0.05, 0.1, 0.1], 0.5, BRIGHTNESS.0, 0.0);
        assert!((f[0] - f[1]).abs() < 1e-5 && (f[1] - f[2]).abs() < 1e-5, "{f:?}");
        let f = factor([0.2, 0.1, 0.05], [0.1; 3], 0.5, BRIGHTNESS.0, 0.0);
        assert!(f[0] > f[1] && f[1] > f[2], "{f:?}");
    }

    #[test]
    fn the_rim_light_comes_from_the_bright_side() {
        // Lit ground right of x = 64, black left of it.
        let (w, h) = (128, 128);
        let colours: Vec<u16> = (0..w * h).map(|i| if i % w < 64 { 0 } else { 0x8410 }).collect();
        let mut cells = Cells::new(1, w, h);
        cells.shrink(&Patch { rect: [0, 0, w, h], colours, depths: vec![30000; w * h] });
        let Surroundings { brighter, reach } = cells.surroundings([64.0, 90.0], 60.0, 0.1);
        let from = light_from(light_angle(brighter, side_of(brighter, None, RIM_KEEP)));
        assert!(from[0] > 0.65, "{from:?}");
        // Farther from the light it is dimmer, but from the same side.
        let far = cells.surroundings([20.0, 90.0], 60.0, 0.1);
        assert!(far.brighter[0] > 0.3 && far.reach < 0.7 * reach, "{} {:?} {}", far.reach, far.brighter, reach);
        let light = |reach| luminance(rim(cells.around([64.0, 90.0], 60.0), reach, from).colour);
        assert!(light(far.reach) < light(reach));
        // None in the dark, the same faint one across half-dark places, far more by the light.
        assert!(light(0.03) == 0.0 && light(0.13) == light(0.24) && light(1.2) > 3.0 * light(0.13));
    }

    #[test]
    fn a_far_lamp_outweighs_a_paler_patch_nearby() {
        // Dark earth, a little paler left of x = 200, a white wall right of x = 400.
        let (w, h) = (512, 256);
        let colours: Vec<u16> = (0..w * h).map(|i| if i % w < 200 { 0x3186 } else if i % w < 400 { 0x2104 } else { 0xffff }).collect();
        let mut cells = Cells::new(1, w, h);
        cells.shrink(&Patch { rect: [0, 0, w, h], colours, depths: vec![30000; w * h] });
        assert!(cells.surroundings([200.0, 150.0], 80.0, 0.05).brighter[0] > 0.2);
    }

    #[test]
    fn in_a_red_glow_the_light_comes_from_the_red_side() {
        // A red wall left of x = 120, dark red ground up to 260, white ground beyond.
        let (w, h) = (512, 256);
        let colours = |red: bool| -> Vec<u16> { (0..w * h).map(|i| if i % w < 120 { if red { 0x7000 } else { 0x2104 } } else if i % w < 260 { if red { 0x3000 } else { 0x2104 } } else { 0xffff }).collect() };
        let side = |red| {
            let mut cells = Cells::new(1, w, h);
            cells.shrink(&Patch { rect: [0, 0, w, h], colours: colours(red), depths: vec![30000; w * h] });
            cells.surroundings([190.0, 150.0], 80.0, 0.1).brighter[0]
        };
        assert!(side(true) < -0.2 && side(false) > 0.2, "{} {}", side(true), side(false));
    }

    #[test]
    fn the_rim_light_stays_on_its_side_until_the_other_is_clearly_brighter() {
        assert!(side_of([0.02, 0.0], Some(-1.0), RIM_KEEP) < 0.0);
        assert_eq!(side_of([0.2, 0.0], Some(-1.0), RIM_KEEP), 1.0);
        // It swings softly over the top, as far at any frame rate.
        let (left, right) = (light_angle([-1.0, 0.0], -1.0), light_angle([1.0, 0.0], 1.0));
        let walk = |step: f32| std::iter::successors(Some((left, 0.0)), move |&(v, speed)| Some(swing(v, speed, right, step)));
        let angles: Vec<f32> = walk(1.0 / 60.0).map(|(v, _)| v).take(120).collect();
        assert!(angles.windows(2).all(|w| w[1] >= w[0] && w[1] - w[0] < 0.15) && right - angles[119] < 0.01, "{angles:?}");
        assert!(angles.iter().all(|&v| light_from(v)[1] < 0.0));
        assert!((angles[30] - walk(1.0 / 30.0).nth(15).unwrap().0).abs() < 1e-3);
        // At rest never straight above or from below, wherever it is brighter.
        for brighter in [[0.0, -1.0], [0.0, 1.0], [-0.3, -0.9], [0.0; 2]] {
            let [right, down] = light_from(light_angle(brighter, side_of(brighter, None, RIM_KEEP)));
            assert!(right.abs() > 0.65 && down < 0.0, "{brighter:?}: {right} {down}");
        }
    }

    #[test]
    fn the_rim_light_is_on_the_side_the_body_is_lit_from() {
        let from = |shaded| light_from(light_angle(toward_shading([-0.2, 0.5], shaded), side_of(toward_shading([-0.2, 0.5], shaded), Some(-1.0), RIM_KEEP)));
        assert!(from([0.6, -0.7])[0] > 0.65 && from([-0.6, -0.7])[0] < -0.65);
        // Lit from the front, it is on the scenery's side.
        assert!(from([0.02, -0.7])[0] < -0.65);
    }

    #[test]
    fn a_walk_is_followed_and_a_jump_is_none() {
        let mut now = [0.0; 2];
        for i in 0..60 {
            let at = |i: i32| [2.0 * i as f32, 50.0];
            now = walk(now, at(i), at(i + 1), 1.0 / 60.0);
        }
        assert!((now[0] - 120.0).abs() < 1.0 && now[1] == 0.0, "{now:?}");
        assert_eq!(walk(now, [0.0; 2], [300.0, 0.0], 1.0 / 60.0), [0.0; 2]);
    }

    #[test]
    fn the_rim_light_has_the_colour_beside_it() {
        // Beside dark scenery it is dimmer.
        let light = |v| luminance(rim([[v; 3]; RIM_WAYS], 0.4, [0.8, -0.6]).colour);
        assert!(light(0.0035) < 0.5 * light(0.02) && light(0.2) < 1.1 * light(0.1));
        // As much light for its surroundings is less in a dark place.
        let by_lamp = |v| luminance(rim([[v; 3]; RIM_WAYS], 1.5, [0.8, -0.6]).colour);
        assert!(by_lamp(0.017) < 0.6 * by_lamp(0.04));
        // Red light, nearly black rust, brown earth and grey each give their own.
        for c in [[0.1, 0.005, 0.004], [0.009, 0.0022, 0.0009], [0.0388, 0.0252, 0.0167], [0.05; 3]] {
            let [r, g, b] = rim([c; RIM_WAYS], 1.0, [0.8, -0.6]).colour;
            assert!((r / g / (c[0] / c[1]) - 1.0).abs() < 0.25 && (g / b / (c[1] / c[2]) - 1.0).abs() < 0.25, "{r} {g} {b} of {c:?}");
        }
        // Grey ground at the edge of a red glow, black but for the glow's last red on the light's
        // side: no red rim. In the glow it is red.
        let edge = [[0.001, 0.0, 0.0], [0.008, 0.010, 0.009], [0.017, 0.022, 0.022], [0.008, 0.010, 0.009], [0.005, 0.003, 0.003], [0.003, 0.001, 0.001], [0.014, 0.011, 0.006], [0.011, 0.0, 0.0]];
        let glow = [[0.013, 0.002, 0.001], [0.026, 0.010, 0.009], [0.013, 0.001, 0.001], [0.030, 0.001, 0.0], [0.068, 0.027, 0.023], [0.036, 0.004, 0.002], [0.016, 0.004, 0.003], [0.029, 0.005, 0.003]];
        let red = |around, from| { let [r, g, _] = rim(around, 0.25, from).colour; r / g };
        assert!(red(edge, [0.88, -0.48]) < 1.4 && red(glow, [0.97, -0.25]) > 3.0, "{} {}", red(edge, [0.88, -0.48]), red(glow, [0.97, -0.25]));
    }

    #[test]
    fn a_frame_is_drawn_over_the_map_inside_the_rectangle_only() {
        let frame = SpriteFrame { width: 2, height: 2, pixels: vec![Some(7), None, Some(8), Some(9)] };
        // The part from (10, 20) to (12, 24) of a map, the frame's corner at (11, 21).
        let mut part = vec![0u16; 8];
        draw_over(&mut part, [10, 20, 12, 24], &frame, [11, 21]);
        assert_eq!(part, [0, 0, 0, 7, 0, 8, 0, 0]);
    }

    #[test]
    fn a_shadow_at_the_feet_reaches_the_legs_samples_not_past_its_edge() {
        // Lit ground, black from x = 32 on, all at one depth.
        let (w, h) = (64, 64);
        let colours: Vec<u16> = (0..w * h).map(|i| if i % w < 32 { 0x8410 } else { 0 }).collect();
        let map = Patch { rect: [0, 0, w, h], colours, depths: vec![30000; w * h] };
        let light = |x: f32| luminance(pixels(&map, [x, 32.0], Some(30000.0 / 65535.0), 0.05, [0.05; 3]).0);
        assert!(light(37.0) < 0.05 * light(26.0), "{} {}", light(37.0), light(26.0));
    }

    #[test]
    fn a_wide_object_hardly_changes_over_a_glint() {
        // Dark water with one bright 24-pixel patch, all at one depth.
        let (w, h) = (512, 512);
        let colours: Vec<u16> = (0..w * h).map(|i| if (244..268).contains(&(i % w)) && (236..260).contains(&(i / w)) { 0xffff } else { 0x4208 }).collect();
        let mut cells = Cells::new(1, w, h);
        cells.shrink(&Patch { rect: [0, 0, w, h], colours, depths: vec![30000; w * h] });
        let over = |spread: f32| luminance(cells.gather([256.0, 256.0], 0.05, [0.05; 3], &BODY_WINDOW, spread).0);
        let beside = |spread: f32| luminance(cells.gather([100.0, 256.0], 0.05, [0.05; 3], &BODY_WINDOW, spread).0);
        let (narrow, wide) = (over(1.0) / beside(1.0), over(spread_of(3.0 * WIDE)) / beside(spread_of(3.0 * WIDE)));
        assert!(wide - 1.0 < 0.25 * (narrow - 1.0), "{wide} {narrow}");
    }

    #[test]
    fn the_dinghy_holds_who_stands_in_it_and_lets_go_at_its_edge() {
        let dinghy = Dinghy { frame: 0, place: [100.0, 100.0], size: [160.0, 100.0], light: [1.0; 3], shade: 1.0 };
        assert_eq!([[124.0, 116.0], [180.0, 100.0], [100.0, 160.0]].map(|feet| dinghy.holds(feet)), [1.0, 0.0, 0.0]);
        assert!((0.1..0.9).contains(&dinghy.holds([164.0, 100.0])));
    }

    #[test]
    fn scenery_far_behind_the_feet_gives_no_light() {
        // A 32 × 32 map: dark ground at Z 0.5 below a bright wall at Z 0.9 (the top 8 rows).
        let (w, h) = (32, 32);
        let colours: Vec<u16> = (0..w * h).map(|i| if i / w < 8 { 0xffff } else { 0x2104 }).collect();
        let depths: Vec<u16> = (0..w * h).map(|i| if i / w < 8 { (0.9 * 65535.0) as u16 } else { (0.5 * 65535.0) as u16 }).collect();
        let mut cells = Cells::new(1, w, h);
        cells.shrink(&Patch { rect: [0, 0, w, h], colours, depths });
        let mean = [0.05; 3];
        let (gated, _) = cells.gather([16.0, 28.0], 0.05, mean, &BODY_WINDOW, 1.0);
        let (open, _) = cells.gather([16.0, 28.0], 100.0, mean, &BODY_WINDOW, 1.0);
        assert!(luminance(gated) < luminance(open) * 0.5, "{gated:?} {open:?}");
    }
}

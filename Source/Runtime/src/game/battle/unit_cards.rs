//! unit_cards.rs: in a battle, a unit's info (health, name, known armour and immunities) is shown
//! as a card on the unit, not beside the mouse, and while aiming every unit the hit would
//! cover gets one (a change from the original).
//!
//! **The original:** hovering a unit in the battle's normal mode or while aiming draws its info
//! beside the mouse (`cursor_text_draw`, f_00455d90, from the normal mode's draw f_004556b0 and
//! `aim_mode_draw`; only units whose `shows_info` is true): from the mouse's x + 40
//! (at least 70 wide, kept left of the screen's edge) its health "%d/%d" in font 3 at the mouse's
//! y, the health bar at +12 (frames 0 and 1 of the sprite set `HEALTH_BAR_SPRITES`, the fill
//! clipped to the health), the name (TOOLTIP_TEXT) in font 2 at +20 and from +35 the icons of the
//! known armour class and immunities, 17 apart, three to a row (the armour's in the first place,
//! the immunities from the second). The aiming mode's draw then draws TOOLTIP_TEXT at the mouse
//! too (`tooltip_draw`), the same name at the same place.
//!
//! **Cards:** the same drawing, with the mouse moved to the card's place around the call (and the
//! name put in TOOLTIP_TEXT), so it is the game's own. Left of it a column of rows the caller
//! gives (attack_preview.rs: damage, hit chance, weapon level), right-aligned against the info.
//! A hero's health bar is green: the drawn fill is repainted. With a damage given (the top of
//! the preview's range), the part of the fill that much damage would take pulses between its
//! colour and a dim one (`PULSE_*`, on the runtime's clock so it runs at any frame rate): all of
//! it when the hit could kill. After a hit, the part of the bar the hit took shows in the
//! preview's dim colour (the bar's own red or green at `PULSE_DIM`) until it has shrunk away
//! (attack_cards.rs, "The lost health").
//! **Layout:** each card hangs from a point on the board that stays put while the unit animates
//! and the mouse moves: under its body's place in the world (the middle of its tiles while it
//! stands), `FEET_DROP` of the way from there to its tiles' lowest corner on the screen (a large
//! monster's several tiles count as one). The tiles the grid gives an enemy are no anchor: it is
//! put on its last ones when its plan is made (enemy_moves.rs), before it attacks and walks.
//! The card is centred across the point, its top `FEET_GAP` below. The point is the tile
//! picking run backwards: the game's own `screen_to_world` gives the ground under a screen
//! point, its offset from the grid's origin divided onto the grid's axes gives the place in
//! tiles before `screen_to_ground` truncates it, and Newton's method finds the screen point of
//! the place, the widescreen zoom put back around it. It starts from the picture's middle,
//! never from the unit's screen rectangle: the picking takes whole pixels, so the search ends
//! within a pixel or so of where it began its last step, and a start that moves with the
//! animation frames (a large monster's rectangle changes with each) would move the card with them.
//! The rectangle's bottom middle stands in when the search fails. Cards stay within the screen and above the battle panel;
//! one that would overlap a card placed before it (they are placed top to bottom) is moved the
//! least it takes to clear it. While an attack plays, its targets' cards join the others
//! (attack_cards.rs).
//! **Unseen units** get no card: the Invisible is not drawn (its `opacity` is 0) except while it
//! fades in for a hit, its death or a walk and out again, so hovering it, aiming at it or an
//! attack that does it no harm shows nothing, and a hit shows its card while it can be seen.
//! `--no-unit-cards` turns the cards off (with the attack preview).

use crate::game::items::item_tooltip::color;
use bridge::battle::{
    BATTLE_RUNNING, BESTIARY, BESTIARY_ARMOUR, GRID, GRID_ORIGIN, GRID_X_AXIS, GRID_Y_AXIS, PANEL_SHOWN, Unit, bestiary_known, world_at,
};
use bridge::camera::CAMERA;
use bridge::canvas::{draw_text, get_string, text_width};
use bridge::characters::Character;
use bridge::input::{MOUSE_X, MOUSE_Y};
use bridge::interface::{HEALTH_BAR_SPRITES, TOOLTIP_TEXT, cursor_text_draw};
use bridge::renderer::{PROJECTION_HEIGHT, PROJECTION_WIDTH, SCREEN_FORMAT};
use crate::platform::mac::cursor::{Frame, guest_frame};
use bridge::sprites::{SPRITE_CLIP, SPRITE_TARGET, SpriteSet};
use bridge::with_game_str;
use bridge::Var;
use std::cell::Cell;
use std::sync::{Arc, Mutex};

/// The tooltip's font and the distance between rows.
const FONT: u32 = 2;
const ROW: i32 = 13;
/// The lowest a card may reach: the battle panel's top, or the screen's bottom while it is hidden.
const PANEL_TOP: i32 = 406;
const SCREEN_BOTTOM: i32 = 478;
/// The game's info: how far right of the mouse it starts, its least width, where the name, the
/// health bar and the icons start below the mouse, the icon rows' distance, how many immunity
/// icons it can show.
const INFO_FROM_MOUSE: i32 = 40;
const INFO_MIN_WIDTH: i32 = 70;
const INFO_NAME: i32 = 20;
const INFO_BAR: i32 = 12;
const INFO_ICONS: i32 = 35;
const INFO_ICON_ROW: i32 = 17;
const INFO_IMMUNITIES: u32 = 7;
/// The health bar's fill frame and how far right of the info's left it is drawn.
const BAR_FILL: u32 = 1;
const BAR_FILL_X: i32 = 1;
/// A hero's health bar's colour (red, green, blue) where the game's fill has its middle red.
const HERO_BAR: (u32, u32, u32) = (0x30, 0xb0, 0x28);
/// The damage a hit could do on the health bar: one pulse's length in seconds, and the darkest
/// share of its colour it fades to.
const PULSE_SECONDS: f64 = 0.8;
const PULSE_DIM: f64 = 0.3;
/// The space kept between a card and its unit or another card, and between a card's columns.
const CARD_GAP: i32 = 4;
const COLUMN_GAP: i32 = 6;
/// The space a card keeps from the screen's left, top and right edges (the game's info keeps 2
/// from the right).
const EDGE: i32 = 2;
/// How far apart the moves tried for a card are, and the farthest each way.
const STEP: i32 = 4;
const MAX_MOVE: i32 = 160;
/// How far below the point under a unit's feet its card's top is, and how far that point is from
/// the middle of the unit's tiles toward their lowest corner on the screen.
const FEET_GAP: i32 = 2;
const FEET_DROP: f64 = 0.5;
/// Finding a tile's middle on the screen: Newton's steps, the pixels apart the slope is measured
/// over, and the farthest from the screen's origin a point may go before the search gives up.
const NEWTON_STEPS: usize = 4;
const SLOPE_STEP: i32 = 8;
const FAR: f64 = 10_000.0;
/// How many tiles each way from a unit's tile its other tiles are looked for.
const FOOTPRINT_REACH: i32 = 2;

/// A row of a card's left column: its text and colour (the screen's pixel format).
pub struct Row {
    pub text: Vec<u8>,
    pub colour: u32,
}

impl Row {
    /// A row in a colour given as red, green and blue.
    pub fn new(text: Vec<u8>, (r, g, b): (u32, u32, u32)) -> Row {
        Row { text, colour: color(r, g, b) }
    }
}

/// A box on the screen: left, top, width, height.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Box {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

impl Box {
    fn overlaps(self, o: Box) -> bool {
        self.x < o.x + o.w + CARD_GAP && o.x < self.x + self.w + CARD_GAP && self.y < o.y + o.h + CARD_GAP && o.y < self.y + self.h + CARD_GAP
    }
}

/// One unit's card.
struct Card {
    unit: Unit,
    /// The name for the game's info, None for a unit that has none.
    name: Option<Vec<u8>>,
    hero: bool,
    /// The most damage the hit could do, shown on the health bar; None without a hit.
    damage: Option<i32>,
    rows: Vec<Row>,
    rows_width: i32,
    size: (i32, i32),
    /// The point the card hangs from (below the unit's feet).
    anchor: (i32, i32),
}

/// The width of a text in the tooltip's font.
fn width(text: &[u8]) -> i32 {
    with_game_str(text, |text| text_width(FONT, text))
}

/// How many rows of icons the game's info has for the unit: the armour class in the first place
/// once known, the known immunities 1-7 from the second place on, three to a row.
fn icon_rows(unit: Unit) -> i32 {
    let mut rows = i32::from(bestiary_known(BESTIARY, unit, BESTIARY_ARMOUR) >= 0);
    let (mut column, mut row) = (1, 0);
    for slot in 1..=INFO_IMMUNITIES {
        if bestiary_known(BESTIARY, unit, slot) != 0 {
            rows = rows.max(row + 1);
            column += 1;
            if column > 2 {
                column = 0;
                row += 1;
            }
        }
    }
    rows
}

/// The card of a unit with rows on its left and the most damage a hit could do.
fn card(unit: Unit, rows: Vec<Row>, damage: Option<i32>) -> Card {
    let rows_width = rows.iter().map(|r| width(&r.text)).max().unwrap_or(0);
    let rows_height = rows.len() as i32 * ROW;
    let anchor = feet(unit);
    let hero = unit.object().is_hero();
    if !unit.object().shows_info() {
        return Card { unit, name: None, hero, damage, rows, rows_width, size: (rows_width, rows_height), anchor };
    }
    let name = get_string(unit.id().get()).to_bytes();
    let icons = icon_rows(unit);
    let info_height = if icons > 0 { INFO_ICONS + icons * INFO_ICON_ROW } else { INFO_NAME + ROW };
    let info_width = width(&name).max(INFO_MIN_WIDTH);
    let gap = if rows.is_empty() { 0 } else { COLUMN_GAP };
    Card { unit, name: Some(name), hero, damage, rows, rows_width, size: (rows_width + gap + info_width, info_height.max(rows_height)), anchor }
}

/// A screen point (of the unzoomed picture, as the picking takes it: whole pixels) on the
/// battle grid, in tiles, before the picking truncates it to a tile (`screen_to_ground`).
fn screen_to_grid(x: i32, y: i32) -> (f64, f64) {
    world_to_grid(world_at((x + CAMERA.x().get()) as f32, (y + CAMERA.y().get()) as f32))
}

/// A world point's place on the battle grid, in tiles (tile x, y spans x to x + 1; off the grid
/// too).
pub fn world_to_grid(world: [f32; 3]) -> (f64, f64) {
    let world = world.map(f64::from);
    let origin = GRID_ORIGIN.coordinates().map(|v| v.get() as f64);
    let along = |axis: bridge::world::Point| {
        let a = axis.coordinates().map(|v| v.get() as f64);
        let length: f64 = a.iter().map(|v| v * v).sum();
        if length == 0.0 { 0.0 } else { (0..3).map(|k| (world[k] - origin[k]) * a[k]).sum::<f64>() / length }
    };
    (along(GRID_X_AXIS), along(GRID_Y_AXIS))
}

/// Where a character's body is on the battle grid, in tiles: the middle of the tiles it covers
/// when it stands still, between them while it walks.
pub fn body_place(character: Character) -> Option<(f64, f64)> {
    let [x, y, z, _] = character.placement()?;
    Some(world_to_grid([x.get(), y.get(), z.get()]))
}

/// Where on the screen (the unzoomed picture) a place on the grid is, and the grid's slope there
/// (tiles per pixel, as columns: per x, per y): the picking run backwards by Newton's method from
/// `guess`, the slope measured `SLOPE_STEP` pixels apart (the picking takes whole pixels). None
/// when the slope can't be inverted.
fn grid_to_screen(g: (f64, f64), guess: (f64, f64)) -> Option<((f64, f64), [f64; 4])> {
    let (mut x, mut y) = guess;
    let mut slope = [0.0; 4];
    for _ in 0..NEWTON_STEPS {
        let (px, py) = (x.round() as i32, y.round() as i32);
        let here = screen_to_grid(px, py);
        let (right, down) = (screen_to_grid(px + SLOPE_STEP, py), screen_to_grid(px, py + SLOPE_STEP));
        let step = SLOPE_STEP as f64;
        slope = [(right.0 - here.0) / step, (right.1 - here.1) / step, (down.0 - here.0) / step, (down.1 - here.1) / step];
        let det = slope[0] * slope[3] - slope[2] * slope[1];
        if !det.is_finite() || det.abs() < 1e-12 {
            return None;
        }
        let (dx, dy) = (g.0 - here.0, g.1 - here.1);
        x = px as f64 + (dx * slope[3] - dy * slope[2]) / det;
        y = py as f64 + (slope[0] * dy - slope[1] * dx) / det;
        if !x.is_finite() || !y.is_finite() || x.abs() > FAR || y.abs() > FAR {
            return None;
        }
    }
    Some(((x, y), slope))
}

/// The map point of a place on the battle's grid (in tiles: a tile's middle is half a tile in),
/// for what happens there on the ground (the ground mist's gusts). None when it can't be found.
pub fn grid_on_map(x: f64, y: f64) -> Option<[f32; 2]> {
    let ((sx, sy), _) = grid_to_screen((x, y), (320.0, 240.0))?;
    Some([sx as f32 + CAMERA.x().get() as f32, sy as f32 + CAMERA.y().get() as f32])
}

/// The first and last column and row of the tiles a unit stands on.
pub type Tiles = ((i32, i32), (i32, i32));

/// The tiles a unit stands on (larger monsters stand on several): those around its tile that
/// hold it, just its tile when none does or without the grid. None when it is off the grid: the
/// game takes a fighter off it when it dies (its tile -1,-1).
pub fn footprint(unit: Unit) -> Option<Tiles> {
    let (tx, ty) = (unit.grid_x().get(), unit.grid_y().get());
    let Some(grid) = GRID.get() else { return Some(((tx, ty), (tx, ty))) };
    if grid.cell(tx, ty).is_none() {
        return None;
    }
    let mut held = (-FOOTPRINT_REACH..=FOOTPRINT_REACH)
        .flat_map(|dy| (-FOOTPRINT_REACH..=FOOTPRINT_REACH).map(move |dx| (tx + dx, ty + dy)))
        .filter(|&(x, y)| grid.cell(x, y).and_then(|c| c.battle_unit()) == Some(unit));
    let Some(first) = held.next() else { return Some(((tx, ty), (tx, ty))) };
    Some(held.fold((first, first), |((x0, y0), (x1, y1)), (x, y)| ((x0.min(x), y0.min(y)), (x1.max(x), y1.max(y)))))
}

/// The point a unit's card hangs from: below its body's place, `FEET_DROP` of the way to the
/// lowest corner on the screen of the tiles it covers there (the corners from the slope at the
/// place), the widescreen zoom put back. The grid only tells how many tiles it covers, and the
/// place of what is no fighter (the museum terminal); a target killed by an attack under way is
/// off the grid: the tiles it last had (attack_cards.rs). Without the grid or the tiles (or
/// where the grid can't be inverted) its screen rectangle's bottom middle.
fn feet(unit: Unit) -> (i32, i32) {
    let c = unit.character();
    let fallback = ((c.screen_left().get() + c.screen_right().get()) / 2, c.screen_bottom().get());
    let Some(((x0, y0), (x1, y1))) = footprint(unit).or_else(|| super::attack_cards::last_tiles(unit)) else { return fallback };
    let tiles_middle = ((x0 + x1 + 1) as f64 / 2.0, (y0 + y1 + 1) as f64 / 2.0);
    let middle = Some(c).filter(|_| unit.object().is_fighter()).and_then(body_place).unwrap_or(tiles_middle);
    let half = ((x1 - x0 + 1) as f64 / 2.0, (y1 - y0 + 1) as f64 / 2.0);
    let guess = (PROJECTION_WIDTH.get() as f64 / 2.0, PROJECTION_HEIGHT.get() as f64 / 2.0);
    let Some(((x, y), slope)) = grid_to_screen(middle, guess) else { return fallback };
    // Screen y per tile across and down: the slope inverted.
    let det = slope[0] * slope[3] - slope[2] * slope[1];
    let per_tile_y = [-slope[1] / det, slope[0] / det];
    let lowest = [-half.0, half.0].iter().flat_map(|&a| [-half.1, half.1].map(|b| per_tile_y[0] * a + per_tile_y[1] * b)).fold(f64::MIN, f64::max);
    let (x, y) = crate::game::widescreen::zoom_point(x as f32, (y + lowest * FEET_DROP) as f32);
    (x.round() as i32, y.round() as i32)
}

/// Places the cards (sizes and the points they hang from), each centred across its point with
/// its top `FEET_GAP` below, kept within the screen, then moved as little as it takes to clear
/// the cards placed before it: the moves are tried by distance (downward first on a tie),
/// `STEP` apart, up to `MAX_MOVE`; a card that finds no free place stays where it hangs.
fn place_cards(cards: &[((i32, i32), (i32, i32))], max_x: i32, max_y: i32) -> Vec<Box> {
    let mut moves: Vec<(i32, i32)> =
        (-MAX_MOVE..=MAX_MOVE).step_by(STEP as usize).flat_map(|dx| (-MAX_MOVE..=MAX_MOVE).step_by(STEP as usize).map(move |dy| (dx, dy))).collect();
    moves.sort_by_key(|&(dx, dy)| (dx * dx + dy * dy, dy < 0, dx.abs()));
    let mut order: Vec<usize> = (0..cards.len()).collect();
    order.sort_by_key(|&i| (cards[i].1.1, cards[i].1.0));
    let mut placed: Vec<Option<Box>> = vec![None; cards.len()];
    for i in order {
        let ((w, h), (x, y)) = cards[i];
        let fit = |x: i32, y: i32| Box { x: x.clamp(EDGE, (max_x - EDGE - w).max(EDGE)), y: y.clamp(EDGE, (max_y - h).max(EDGE)), w, h };
        let hung = fit(x - w / 2, y + FEET_GAP);
        let free = |b: &Box| placed.iter().flatten().all(|p| !p.overlaps(*b));
        let chosen = moves.iter().map(|&(dx, dy)| fit(hung.x + dx, hung.y + dy)).find(free).unwrap_or(hung);
        placed[i] = Some(chosen);
    }
    placed.into_iter().flatten().collect()
}

/// The screen's pixel format's channels as (bits, shift): blue, green, red (red is the channel
/// shifted furthest left, blue the least).
fn channels() -> [(u32, u32); 3] {
    let mut channels: Vec<(u32, u32)> = (0..3)
        .map(|k| {
            let channel = SCREEN_FORMAT.channel(k);
            (8 - (channel.right().get() & 31).min(8), channel.left().get() & 31)
        })
        .collect();
    channels.sort_by_key(|c| c.1);
    [channels[0], channels[1], channels[2]]
}

/// A pixel's blue, green and red, each 0-255.
fn split(pixel: u16, format: [(u32, u32); 3]) -> [u32; 3] {
    format.map(|(bits, at)| ((pixel as u32 >> at) & ((1 << bits) - 1)) << (8 - bits))
}

/// A pixel from its blue, green and red, each 0-255.
fn join(colour: [u32; 3], format: [(u32, u32); 3]) -> u16 {
    colour.iter().zip(format).fold(0, |p, (&c, (bits, at))| p | (c.min(255) >> (8 - bits)) << at) as u16
}

/// A frame's middle pixel.
fn middle_pixel(set: Option<SpriteSet>, frame: u32) -> Option<u16> {
    let f = guest_frame(set?, frame)?;
    f.pixels[f.height / 2 * f.width + f.width / 2]
}

/// The health bar's fill the game's info just drew for a unit (the info's left at x, its top at
/// y): its left, top and height, the fill frame's width, the unit's health and maximum.
struct Fill {
    left: i32,
    top: i32,
    height: i32,
    full: i32,
    health: i32,
    max: i32,
}

fn fill(unit: Unit, x: i32, y: i32) -> Option<Fill> {
    let (dims, _) = HEALTH_BAR_SPRITES.get()?.frame(BAR_FILL)?;
    let c = unit.character();
    let (health, max) = (c.health().get()?.get(), c.max_health().get()?.get());
    (max > 0).then_some(Fill { left: x + BAR_FILL_X, top: y + INFO_BAR, height: (dims >> 16) as i32, full: (dims & 0x7fff) as i32, health, max })
}

/// How wide the game draws the fill for a health: the fill frame less one times the health's
/// share, truncated, at most the frame.
fn fill_width(health: i32, max: i32, full: i32) -> i32 {
    ((health.max(0) as f64 / max as f64 * (full - 1) as f64) as i32).min(full)
}

/// The part of the fill (from, to, in pixels from its left) that `damage` would take: from the
/// width after the damage to the width now, at least a pixel; None when nothing is drawn.
fn damage_span(health: i32, max: i32, full: i32, damage: i32) -> Option<(i32, i32)> {
    let now = fill_width(health, max, full);
    (damage > 0 && now > 0).then(|| (fill_width(health - damage, max, full).min(now - 1), now))
}

/// Calls `f` on each pixel of the fill's columns from..to that is on the sprites' target and
/// within their clip, with its row in the fill frame.
fn each_fill_pixel(fill: &Fill, (from, to): (i32, i32), mut f: impl FnMut(usize, Var<u16>)) {
    let (cl, ct, cr, cb) = (SPRITE_CLIP.left().get(), SPRITE_CLIP.top().get(), SPRITE_CLIP.right().get(), SPRITE_CLIP.bottom().get());
    for py in fill.top.max(ct)..(fill.top + fill.height).min(cb + 1) {
        for px in (fill.left + from).max(cl)..(fill.left + to).min(cr + 1) {
            if let Some(pixel) = SPRITE_TARGET.pixel(px, py) {
                f((py - fill.top) as usize, pixel);
            }
        }
    }
}

/// Paints the fill green (`HERO_BAR`). Each pixel takes that colour times its red against the
/// fill frame's middle pixel's, so the fill keeps its light top and dark bottom row.
fn green_bar(fill: &Fill) {
    let width = fill_width(fill.health, fill.max, fill.full);
    if crate::render::pictures::own_pictures() {
        if let Some(f) = bar_frames() {
            crate::render::pictures::draw_own(&f.green, Some((0, 0, width.max(0) as usize, f.green.height)), fill.left, fill.top, [1.0; 3]);
        }
        return;
    }
    let format = channels();
    let Some(middle) = middle_pixel(HEALTH_BAR_SPRITES.get(), BAR_FILL) else { return };
    let middle_red = split(middle, format)[2].max(1);
    let (r, g, b) = HERO_BAR;
    let green = [b, g, r];
    each_fill_pixel(fill, (0, width), |_, pixel| {
        let red = split(pixel.get(), format)[2];
        pixel.set(join(green.map(|c| c * red / middle_red), format));
    });
}

/// The fill frame and the frames made from it once, for the window to draw (`draw_own`): green
/// (`green_bar`'s colours) and the trail's for a hero and for others (`trail_bar`'s).
struct BarFrames {
    fill: Arc<Frame>,
    green: Arc<Frame>,
    trail_hero: Arc<Frame>,
    trail: Arc<Frame>,
}
static BAR_FRAMES: Mutex<Option<Arc<BarFrames>>> = Mutex::new(None);

/// `BarFrames` for the fill frame as loaded now, made the first time.
fn bar_frames() -> Option<Arc<BarFrames>> {
    let fill = HEALTH_BAR_SPRITES.get().and_then(|set| guest_frame(set, BAR_FILL))?;
    let mut kept = BAR_FRAMES.lock().unwrap();
    if let Some(k) = kept.as_ref().filter(|k| Arc::ptr_eq(&k.fill, &fill)) {
        return Some(k.clone());
    }
    let format = channels();
    let middle_red = fill.pixels[fill.height / 2 * fill.width + fill.width / 2].map_or(1, |p| split(p, format)[2]).max(1);
    let (r, g, b) = HERO_BAR;
    let green_of = |p: u16| join([b, g, r].map(|c| c * split(p, format)[2] / middle_red), format);
    let made = |f: &dyn Fn(usize, usize) -> Option<u16>| {
        let pixels = (0..fill.width * fill.height).map(|i| f(i % fill.width, i / fill.width)).collect();
        Arc::new(Frame { width: fill.width, height: fill.height, pixels })
    };
    let at = |x: usize, y: usize| fill.pixels[y * fill.width + x];
    let dim = |p: u16| join(split(p, format).map(|c| (c as f64 * PULSE_DIM) as u32), format);
    let green = made(&|x, y| at(x, y).map(green_of));
    let trail_hero = made(&|_, y| at(fill.width / 2, y).map(|p| dim(green_of(p))));
    let trail = made(&|_, y| at(fill.width / 2, y).map(dim));
    let frames = Arc::new(BarFrames { fill, green, trail_hero, trail });
    *kept = Some(frames.clone());
    Some(frames)
}

/// The share of its colour the pulsing part of the fill has at a time in seconds: 1 at the
/// pulse's start, `PULSE_DIM` halfway.
fn pulse(seconds: f64) -> f64 {
    let wave = 0.5 + 0.5 * (seconds / PULSE_SECONDS * std::f64::consts::TAU).cos();
    PULSE_DIM + (1.0 - PULSE_DIM) * wave
}

/// Pulses the part of the fill `damage` would take (`damage_span`).
fn pulse_damage(fill: &Fill, hero: bool, damage: i32) {
    let Some(span) = damage_span(fill.health, fill.max, fill.full, damage) else { return };
    let share = pulse(crate::state().clock.now().as_secs_f64());
    if crate::render::pictures::own_pictures() {
        if let Some(f) = bar_frames() {
            let frame = if hero { &f.green } else { &f.fill };
            let (from, to) = (span.0.max(0) as usize, span.1.max(0) as usize);
            crate::render::pictures::draw_own(frame, Some((from, 0, to.saturating_sub(from), frame.height)), fill.left + from as i32, fill.top, [share as f32; 3]);
        }
        return;
    }
    let format = channels();
    each_fill_pixel(fill, span, |_, pixel| {
        pixel.set(join(split(pixel.get(), format).map(|c| (c as f64 * share) as u32), format));
    });
}

/// The part of the bar right of the fill that the health a hit took covers (from, to, in pixels
/// from the fill's left): from the fill's width to the `share` of the way to `top`'s; None when
/// that is nothing.
fn trail_span(health: i32, max: i32, full: i32, top: i32, share: f64) -> Option<(i32, i32)> {
    let from = fill_width(health, max, full);
    let to = from + ((fill_width(top, max, full) - from) as f64 * share).round() as i32;
    (to > from).then_some((from, to))
}

/// Paints the health a hit took (attack_cards.rs, `trail`) right of the fill in the attack
/// preview's dim colour: each row the fill frame's (a hero's green as `green_bar` paints it) at
/// `PULSE_DIM`.
fn trail_bar(fill: &Fill, hero: bool, top: i32, share: f64) {
    let Some(span) = trail_span(fill.health, fill.max, fill.full, top, share) else { return };
    if crate::render::pictures::own_pictures() {
        if let Some(f) = bar_frames() {
            let frame = if hero { &f.trail_hero } else { &f.trail };
            let (from, to) = (span.0.max(0) as usize, span.1.max(0) as usize);
            crate::render::pictures::draw_own(frame, Some((from, 0, to.saturating_sub(from), frame.height)), fill.left + from as i32, fill.top, [1.0; 3]);
        }
        return;
    }
    let Some(frame) = HEALTH_BAR_SPRITES.get().and_then(|set| guest_frame(set, BAR_FILL)) else { return };
    let format = channels();
    let middle_red = frame.pixels[frame.height / 2 * frame.width + frame.width / 2].map_or(1, |p| split(p, format)[2]).max(1);
    let (r, g, b) = HERO_BAR;
    let rows: Vec<Option<[u32; 3]>> = (0..frame.height)
        .map(|row| {
            frame.pixels[row * frame.width + frame.width / 2].map(|p| {
                let colour = split(p, format);
                if hero { [b, g, r].map(|c| c * colour[2] / middle_red) } else { colour }
            })
        })
        .collect();
    each_fill_pixel(fill, span, |row, pixel| {
        if let Some(Some(colour)) = rows.get(row) {
            pixel.set(join(colour.map(|c| (c as f64 * PULSE_DIM) as u32), format));
        }
    });
}

/// Draws one card at its place: its rows right-aligned on the left, then the game's info drawn
/// with the mouse moved to it and the name in the text it draws.
fn draw_card(card: &Card, at: Box) {
    for (n, row) in card.rows.iter().enumerate() {
        let x = at.x + card.rows_width - width(&row.text);
        with_game_str(&row.text, |t| draw_text(FONT, x, at.y + n as i32 * ROW, t, row.colour, true));
    }
    if let Some(name) = &card.name {
        let x = at.x + if card.rows.is_empty() { 0 } else { card.rows_width + COLUMN_GAP };
        TOOLTIP_TEXT.set(name);
        MOUSE_X.set(x - INFO_FROM_MOUSE);
        MOUSE_Y.set(at.y);
        cursor_text_draw::original(Some(card.unit));
        if let Some(fill) = fill(card.unit, x, at.y) {
            if card.hero {
                green_bar(&fill);
            }
            if let Some((top, share)) = super::attack_cards::trail(card.unit) {
                trail_bar(&fill, card.hero, top, share);
            }
            if let Some(damage) = card.damage {
                pulse_damage(&fill, card.hero, damage);
            }
        }
    }
}

/// Draws cards for the units with their rows and the most damage a hit could do (shown on the
/// health bar), and plain ones for the targets of the attack under way (attack_cards.rs), each
/// below its unit, clear of each other; none for a unit the game does not draw (`opacity` 0).
/// The mouse and TOOLTIP_TEXT are as before afterwards.
pub fn draw_cards(mut units: Vec<(Unit, Vec<Row>, Option<i32>)>) {
    if super::bare_screen::hidden() {
        return;
    }
    super::attack_cards::add_targets(&mut units);
    // An unseen unit (the Invisible between its appearances) gets no card, so aiming at it, or
    // an attack that leaves it unseen, does not give it away.
    let unseen: Vec<Unit> = units.iter().map(|u| u.0).filter(|u| u.character().opacity().get() == 0).collect();
    units.retain(|u| !unseen.contains(&u.0));
    if crate::state().trace_game && UNSEEN.with(|s| s.replace(unseen.clone())) != unseen {
        let tiles: Vec<String> = unseen.iter().map(|u| format!(" {},{}", u.grid_x().get(), u.grid_y().get())).collect();
        eprintln!("gorky17: unit cards: left out unseen:{}", if tiles.is_empty() { " none".to_string() } else { tiles.concat() });
    }
    if units.is_empty() {
        return;
    }
    let cards: Vec<Card> = units.into_iter().map(|(unit, rows, damage)| card(unit, rows, damage)).collect();
    let max_x = 640 + crate::game::widescreen::frame_extra() as i32;
    let max_y = if PANEL_SHOWN.get() { PANEL_TOP } else { SCREEN_BOTTOM };
    let (mouse, text) = ((MOUSE_X.get(), MOUSE_Y.get()), TOOLTIP_TEXT.to_bytes());
    let sizes: Vec<_> = cards.iter().map(|c| (c.size, c.anchor)).collect();
    let places = place_cards(&sizes, max_x, max_y);
    let show = || cards.iter().zip(&places).for_each(|(c, at)| draw_card(c, *at));
    crate::game::widescreen::over_panel_with(show).unwrap_or_else(show);
    MOUSE_X.set(mouse.0);
    MOUSE_Y.set(mouse.1);
    TOOLTIP_TEXT.set(&text);
}

thread_local! {
    /// The unseen units the last cards left out (--trace-game prints each new set once).
    static UNSEEN: std::cell::RefCell<Vec<Unit>> = const { std::cell::RefCell::new(Vec::new()) };
    /// While a caller collects the hovered unit (`capture_hover_info`): Some, with the unit
    /// `cursor_text_draw` was asked to show once it is.
    static CAPTURED: Cell<Option<Option<Unit>>> = const { Cell::new(None) };
}

/// Runs `f` (a mode's draw) with the game's info beside the mouse and its name there left out,
/// and returns the unit the info was for (the caller draws its card).
pub fn capture_hover_info(f: impl FnOnce()) -> Option<Unit> {
    // The text waits in a plain array: a game exception may jump over this frame while `f` runs,
    // so it holds nothing to drop (Recompiler Design section 15).
    let mut text = [0u8; 0x100];
    let len = {
        let bytes = TOOLTIP_TEXT.to_bytes();
        let len = bytes.len().min(text.len());
        text[..len].copy_from_slice(&bytes[..len]);
        len
    };
    CAPTURED.with(|c| c.set(Some(None)));
    f();
    TOOLTIP_TEXT.set(&text[..len]);
    CAPTURED.with(|c| c.take()).flatten()
}

/// True when units' info is shown as cards (in a battle, not `--no-unit-cards`).
pub fn enabled() -> bool {
    !crate::state().original_unit_info && BATTLE_RUNNING.get() != 0
}

/// Hook on `cursor_text_draw`: in a battle the unit's info as a card beside the unit; true when
/// done (nothing drawn while a caller collects the unit, or when the card is already drawn under
/// an open popup: attack_cards.rs), false for the original.
pub fn hover_info(unit: Option<Unit>) -> bool {
    if CAPTURED.with(|c| c.get()).is_some() {
        // The name the aiming mode then draws at the mouse goes too (the card shows it).
        CAPTURED.with(|c| c.set(Some(unit)));
        TOOLTIP_TEXT.set(b"");
        return true;
    }
    match unit {
        Some(unit) if enabled() => {
            if !super::attack_cards::beneath() {
                draw_cards(vec![(unit, Vec::new(), None)]);
            }
            true
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cards_do_not_overlap() {
        // Three units side by side, each card wider than the space between them.
        let units = [((90, 60), (120, 180)), ((90, 60), (170, 185)), ((90, 60), (220, 180))];
        let places = place_cards(&units, 640, 406);
        assert_eq!(places.len(), 3);
        for (i, a) in places.iter().enumerate() {
            assert!(a.x >= EDGE && a.x + a.w <= 640 - EDGE && a.y >= EDGE && a.y + a.h <= 406);
            for b in &places[i + 1..] {
                assert!(!a.overlaps(*b), "{a:?} {b:?}");
            }
        }
    }

    #[test]
    fn damage_span_is_what_the_damage_takes() {
        // Fill frame 41 wide: 40 pixels for full health.
        assert_eq!(damage_span(100, 100, 41, 25), Some((30, 40)));
        // A hit that could kill takes all of it; a tiny one at least a pixel.
        assert_eq!(damage_span(20, 100, 41, 50), Some((0, 8)));
        assert_eq!(damage_span(100, 100, 41, 1), Some((39, 40)));
        assert_eq!(damage_span(100, 100, 41, 0), None);
        assert_eq!(damage_span(0, 100, 41, 10), None);
    }

    #[test]
    fn trail_span_is_what_the_hit_took() {
        // Fill frame 41 wide: 40 pixels for full health. 100 to 70 took pixels 28 to 40.
        assert_eq!(trail_span(70, 100, 41, 100, 1.0), Some((28, 40)));
        assert_eq!(trail_span(70, 100, 41, 100, 0.5), Some((28, 34)));
        // A kill takes it all; nothing left to show is none.
        assert_eq!(trail_span(-5, 100, 41, 20, 1.0), Some((0, 8)));
        assert_eq!(trail_span(70, 100, 41, 100, 0.0), None);
    }

    #[test]
    fn pulse_fades_and_returns() {
        assert!((pulse(0.0) - 1.0).abs() < 1e-9);
        assert!((pulse(PULSE_SECONDS / 2.0) - PULSE_DIM).abs() < 1e-9);
        assert!((pulse(PULSE_SECONDS) - 1.0).abs() < 1e-9);
    }

    #[test]
    fn cards_hang_below_their_unit() {
        // Centred across the point, its top just below; at the screen's edges kept on it.
        assert_eq!(place_cards(&[((70, 52), (161, 300))], 765, 406)[0], Box { x: 126, y: 300 + FEET_GAP, w: 70, h: 52 });
        assert_eq!(place_cards(&[((70, 52), (10, 390))], 765, 406)[0], Box { x: EDGE, y: 406 - 52, w: 70, h: 52 });
    }
}

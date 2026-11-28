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
//! A hero's health bar is green: the drawn fill is repainted.
//! **Layout:** each card hangs from a point on the board that stays put while the unit animates
//! and the mouse moves: under its tile, `FEET_DROP` of the way from the tile's middle (where
//! its feet stand) to its lowest corner on the screen (a large monster's several tiles count as
//! one), the card centred across it and its top `FEET_GAP` below. The point is the tile
//! picking run backwards: the game's own `screen_to_world` gives the ground under a screen
//! point, its offset from the grid's origin divided onto the grid's axes gives the place in
//! tiles before `screen_to_ground` truncates it, and Newton's method finds the screen point of
//! the tile's middle from the unit's screen rectangle's bottom middle (which also stands in when
//! that fails), the widescreen zoom undone and put back around it. Cards stay within the screen and above the battle panel;
//! one that would overlap a card placed before it (they are placed top to bottom) is moved the
//! least it takes to clear it. `--original-unit-info` turns the cards off (with the attack preview).

use crate::game::items::item_tooltip::color;
use bridge::battle::{
    BATTLE_RUNNING, BESTIARY, BESTIARY_ARMOUR, GRID, GRID_ORIGIN, GRID_X_AXIS, GRID_Y_AXIS, PANEL_SHOWN, Unit, bestiary_known, world_at,
};
use bridge::camera::CAMERA;
use bridge::canvas::{draw_text, get_string, text_width};
use bridge::input::{MOUSE_X, MOUSE_Y};
use bridge::interface::{HEALTH_BAR_SPRITES, TOOLTIP_TEXT, cursor_text_draw};
use bridge::renderer::SCREEN_FORMAT;
use crate::platform::mac::cursor::guest_frame;
use bridge::sprites::{SPRITE_CLIP, SPRITE_TARGET, SpriteSet};
use bridge::with_game_str;
use std::cell::Cell;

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
const NEWTON_STEPS: usize = 3;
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

/// The card of a unit with rows on its left.
fn card(unit: Unit, rows: Vec<Row>) -> Card {
    let rows_width = rows.iter().map(|r| width(&r.text)).max().unwrap_or(0);
    let rows_height = rows.len() as i32 * ROW;
    let anchor = feet(unit);
    let hero = unit.object().is_hero();
    if !unit.object().shows_info() {
        return Card { unit, name: None, hero, rows, rows_width, size: (rows_width, rows_height), anchor };
    }
    let name = get_string(unit.id().get()).to_bytes();
    let icons = icon_rows(unit);
    let info_height = if icons > 0 { INFO_ICONS + icons * INFO_ICON_ROW } else { INFO_NAME + ROW };
    let info_width = width(&name).max(INFO_MIN_WIDTH);
    let gap = if rows.is_empty() { 0 } else { COLUMN_GAP };
    Card { unit, name: Some(name), hero, rows, rows_width, size: (rows_width + gap + info_width, info_height.max(rows_height)), anchor }
}

/// A screen point (of the unzoomed picture, as the picking takes it: whole pixels) on the
/// battle grid, in tiles, before the picking truncates it to a tile (`screen_to_ground`).
fn screen_to_grid(x: i32, y: i32) -> (f64, f64) {
    let world = world_at((x + CAMERA.x().get()) as f32, (y + CAMERA.y().get()) as f32).map(f64::from);
    let origin = GRID_ORIGIN.coordinates().map(|v| v.get() as f64);
    let along = |axis: bridge::world::Point| {
        let a = axis.coordinates().map(|v| v.get() as f64);
        let length: f64 = a.iter().map(|v| v * v).sum();
        if length == 0.0 { 0.0 } else { (0..3).map(|k| (world[k] - origin[k]) * a[k]).sum::<f64>() / length }
    };
    (along(GRID_X_AXIS), along(GRID_Y_AXIS))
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

/// The tiles a unit stands on (larger monsters stand on several): the first and last column
/// and row of those around its tile that hold it, just its tile when none does.
fn footprint(unit: Unit) -> ((i32, i32), (i32, i32)) {
    let (tx, ty) = (unit.grid_x().get(), unit.grid_y().get());
    let Some(grid) = GRID.get() else { return ((tx, ty), (tx, ty)) };
    let mut held = (-FOOTPRINT_REACH..=FOOTPRINT_REACH)
        .flat_map(|dy| (-FOOTPRINT_REACH..=FOOTPRINT_REACH).map(move |dx| (tx + dx, ty + dy)))
        .filter(|&(x, y)| grid.cell(x, y).and_then(|c| c.battle_unit()) == Some(unit));
    let Some(first) = held.next() else { return ((tx, ty), (tx, ty)) };
    held.fold((first, first), |((x0, y0), (x1, y1)), (x, y)| ((x0.min(x), y0.min(y)), (x1.max(x), y1.max(y))))
}

/// The point a unit's card hangs from: below the middle of the tiles it stands on, `FEET_DROP`
/// of the way to their lowest corner on the screen (the corners from the slope at the middle),
/// the widescreen zoom put back. Without the grid (or where it can't be inverted) its screen rectangle's bottom
/// middle.
fn feet(unit: Unit) -> (i32, i32) {
    let c = unit.character();
    let fallback = ((c.screen_left().get() + c.screen_right().get()) / 2, c.screen_bottom().get());
    let ((x0, y0), (x1, y1)) = footprint(unit);
    let middle = ((x0 + x1 + 1) as f64 / 2.0, (y0 + y1 + 1) as f64 / 2.0);
    let half = ((x1 - x0 + 1) as f64 / 2.0, (y1 - y0 + 1) as f64 / 2.0);
    let guess = crate::game::widescreen::unzoom_point(fallback.0, fallback.1);
    let Some(((x, y), slope)) = grid_to_screen(middle, (guess.0 as f64, guess.1 as f64)) else { return fallback };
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

/// Paints the health bar's fill the game's info just drew for the unit (the info's left at x,
/// its top at y) green (`HERO_BAR`). Each pixel takes that colour times its red against the fill's
/// middle pixel's, so the fill keeps its light top and dark bottom row. The fill is as wide as the fill frame less one times the health's share,
/// truncated, as the game draws it.
fn green_bar(unit: Unit, x: i32, y: i32) {
    let format = channels();
    let Some(middle) = middle_pixel(HEALTH_BAR_SPRITES.get(), BAR_FILL) else { return };
    let middle_red = split(middle, format)[2].max(1);
    let (r, g, b) = HERO_BAR;
    let green = [b, g, r];
    let Some((dims, _)) = HEALTH_BAR_SPRITES.get().and_then(|s| s.frame(BAR_FILL)) else { return };
    let c = unit.character();
    let (Some(health), Some(max)) = (c.health().get(), c.max_health().get()) else { return };
    let (full, h) = ((dims & 0x7fff) as i32, (dims >> 16) as i32);
    let max = max.get();
    if max <= 0 {
        return;
    }
    let w = ((health.get() as f64 / max as f64 * (full - 1) as f64) as i32).min(full);
    let (left, top) = (x + BAR_FILL_X, y + INFO_BAR);
    let (cl, ct, cr, cb) = (SPRITE_CLIP.left().get(), SPRITE_CLIP.top().get(), SPRITE_CLIP.right().get(), SPRITE_CLIP.bottom().get());
    for py in top.max(ct)..(top + h).min(cb + 1) {
        for px in left.max(cl)..(left + w).min(cr + 1) {
            if let Some(pixel) = SPRITE_TARGET.pixel(px, py) {
                let red = split(pixel.get(), format)[2];
                pixel.set(join(green.map(|c| c * red / middle_red), format));
            }
        }
    }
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
        if card.hero {
            green_bar(card.unit, x, at.y);
        }
    }
}

/// Draws cards for the units with their rows, each below its unit, clear of each other. The mouse and TOOLTIP_TEXT are as before afterwards.
pub fn draw_cards(units: Vec<(Unit, Vec<Row>)>) {
    if units.is_empty() {
        return;
    }
    let cards: Vec<Card> = units.into_iter().map(|(unit, rows)| card(unit, rows)).collect();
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
    /// While a caller collects the hovered unit (`capture_hover_info`): Some, with the unit
    /// `cursor_text_draw` was asked to show once it is.
    static CAPTURED: Cell<Option<Option<Unit>>> = const { Cell::new(None) };
}

/// Runs `f` (a mode's draw) with the game's info beside the mouse and its name there left out,
/// and returns the unit the info was for (the caller draws its card).
pub fn capture_hover_info(f: impl FnOnce()) -> Option<Unit> {
    let text = TOOLTIP_TEXT.to_bytes();
    CAPTURED.with(|c| c.set(Some(None)));
    f();
    TOOLTIP_TEXT.set(&text);
    CAPTURED.with(|c| c.take()).flatten()
}

/// True when units' info is shown as cards (in a battle, not `--original-unit-info`).
pub fn enabled() -> bool {
    !crate::state().original_unit_info && BATTLE_RUNNING.get() != 0
}

/// Hook on `cursor_text_draw`: in a battle the unit's info as a card beside the unit; true when
/// done (nothing drawn while a caller collects the unit), false for the original.
pub fn hover_info(unit: Option<Unit>) -> bool {
    if CAPTURED.with(|c| c.get()).is_some() {
        // The name the aiming mode then draws at the mouse goes too (the card shows it).
        CAPTURED.with(|c| c.set(Some(unit)));
        TOOLTIP_TEXT.set(b"");
        return true;
    }
    match unit {
        Some(unit) if enabled() => {
            draw_cards(vec![(unit, Vec::new())]);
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
    fn cards_hang_below_their_unit() {
        // Centred across the point, its top just below; at the screen's edges kept on it.
        assert_eq!(place_cards(&[((70, 52), (161, 300))], 765, 406)[0], Box { x: 126, y: 300 + FEET_GAP, w: 70, h: 52 });
        assert_eq!(place_cards(&[((70, 52), (10, 390))], 765, 406)[0], Box { x: EDGE, y: 406 - 52, w: 70, h: 52 });
    }
}

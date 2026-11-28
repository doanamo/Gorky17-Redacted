//! attack_preview.rs: while aiming, every unit the hit at the mouse's tile would cover shows the
//! damage it would take and the chance to hit (an addition; the original shows only the
//! crosshair, whose frame gives the tile's range efficiency in tenths).
//!
//! **The game's attack** (`attack_start`, then the weapon's `weapon_attack_roll` and, at each
//! impact, `weapon_hit` and the target's `fighter_take_hit`):
//! - **Range efficiency:** each tile the weapon reaches has a share of the weapon's damage, 100%
//!   at its best range (`ReachTile`). The hit's base is efficiency × damage / 100.
//! - **Miss:** only weapons that can miss (`Item::can_miss`, 7 of the 72 weapon classes) roll:
//!   the chance c = accuracy + exposure × (100 − accuracy) / 10 (the attacker's accuracy and the
//!   target's exposure, truncated), halved when the attacker is enraged; the attack misses when
//!   a roll of 0-100 is above c, so it hits (c + 1) / 101 of the time. Every attack misses a unit
//!   of kind 0x12 unless the attacker stands on tile 10, 18.
//! - **Damage roll** (not for attack kinds 9 and 0x12, which do the base): with s the attacker's
//!   weapon skill (`fighter_weapon_skill`: 10 × its level with the weapon, an enemy 100) and r a
//!   roll of 0-100, y = s / 100 ± (r / 100)^8 (the sign another roll), kept within 0-1, and the
//!   damage is (1 + y) / 2 × base. The eighth power keeps most rolls next to s: half within 0.4%,
//!   rolls 0-80 (four in five) within ±0.168. A hero's hit of more than 3 can then be critical
//!   (1.2 times; two rolls below its critical chance) and an enraged attacker's hit is doubled.
//! - **The target** (`fighter_take_hit`): +2 when hit from the side (more than 0.2375 π off its
//!   facing) and +4 from behind (more than 0.7125 π), not for kind 5; nothing when immune to the
//!   weapon's damage type; a hero's armour subtracted (its own or its armour item's, the higher);
//!   an enemy's armour class (0-2) lets through 100 minus the weapon's light, medium or heavy
//!   share; half while defending, 1.5 times while frozen.
//! - **Several units:** one roll (miss and damage) for the whole attack, the miss with the first
//!   unit's exposure; every unit the hit covers (the weapon's area around the target tile:
//!   grenades, flame throwers) then takes that damage through its own `fighter_take_hit`.
//!   Some weapons deal no damage (only a state) or only when their state takes hold.
//! - Each further impact of the same attack varies by −17, −10, +10 or +17%.
//!
//! **The preview** works the same out for each unit the hit covers (the aiming mode's area
//! tiles) when the mouse's tile is in reach: the damage range is that of rolls 0-80 (four hits in
//! five land in it), without critical hits, the further impacts' variation and the weapons that
//! deal damage only with a state. Only what
//! the player knows of an enemy counts (the bestiary, `bestiary_known`: the icons under its
//! name): an immunity once a hit has shown it, the armour class once known; until then the range
//! is without armour and marked "?". A hero's armour and immunities always count.
//! **Cards:** each unit covered gets a card beside it: the game's own info as hovering shows it
//! beside the mouse (`cursor_text_draw`: health, name, known armour and immunities; units that
//! have it, not the heroes), drawn with the mouse moved to the card, then the damage in red and
//! the hit chance, in the tooltip's font. The cards are placed top to bottom, each right of its
//! unit, else left of, above or below it, else moved down or up until it overlaps neither the
//! crosshair nor a card placed before it (and, where it can, no other covered unit), within the
//! screen and above the battle panel. When the unit under the mouse is covered, the
//! game's own info beside the mouse is left out (its card shows it).
//! `--original-aim-cursor` turns all of it off.

use crate::game::items::item_tooltip::color;
use crate::game::texts;
use bridge::battle::{
    AimMode, BESTIARY, BESTIARY_ARMOUR, BattleMode, GRID, Unit, aim_mode_draw, bestiary_known,
    fighter_weapon_skill, tile_at,
};
use bridge::battle::{HOVERED_UNIT, PANEL_SHOWN};
use bridge::canvas::{draw_text, get_string, text_width};
use bridge::interface::{TOOLTIP_TEXT, cursor_text_draw};
use bridge::heroes::ACTIVE_HERO;
use bridge::input::{MOUSE_X, MOUSE_Y};
use bridge::items::{DAMAGE_TYPES, Item};
use bridge::world::objects;
use bridge::{Flow, GuestValue, Var, with_game_str};
use std::f64::consts::PI;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

/// The highest roll of 0-100 the damage range covers (rolls 0-80: four hits in five).
const RANGE_ROLL: f64 = 80.0;
/// The attack kinds whose damage is not rolled.
const UNROLLED_KINDS: [i32; 2] = [9, 0x12];
/// The fighting kind every attack misses, and the tile an attacker hits it from.
const UNHITTABLE_KIND: i32 = 0x12;
const UNHITTABLE_FROM: (i32, i32) = (10, 18);
/// The fighting kind that gets no side or back bonus.
const NO_SIDE_BONUS_KIND: i32 = 5;
/// How far off the target's facing (in π) a hit counts as from the side or from behind, and the
/// damage each adds.
const SIDE: (f64, i32) = (0.2375, 2);
const BEHIND: (f64, i32) = (0.7125, 4);

/// The tooltip's font and the distance between rows.
const FONT: u32 = 2;
const ROW: i32 = 13;
/// The lowest a card may reach: the battle panel's top, or the screen's bottom while it is hidden.
const PANEL_TOP: i32 = 406;
const SCREEN_BOTTOM: i32 = 478;
/// The game's info beside the mouse (`cursor_text_draw`): how far right of the mouse it starts,
/// its least width, where the name and the icons start below the mouse, the icon rows' distance,
/// how many immunity icons it can show.
const INFO_FROM_MOUSE: i32 = 40;
const INFO_MIN_WIDTH: i32 = 70;
const INFO_NAME: i32 = 20;
const INFO_ICONS: i32 = 35;
const INFO_ICON_ROW: i32 = 17;
const INFO_IMMUNITIES: u32 = 7;
/// The space kept between a card and its unit or another card; how far a card is moved at a
/// time to find a free place, and how many times each way.
const CARD_GAP: i32 = 4;
/// The most objects looked at in the location's list (a guard against a broken list).
const OBJECT_LIMIT: usize = 4096;
/// The crosshair's size (its frames are 45 pixels, centred on the mouse): no card covers it.
const CROSSHAIR: i32 = 45;
const SLIDE: i32 = 8;
const SLIDE_STEPS: i32 = 30;

/// How the target's armour counts.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Armour {
    /// Not known to the player: left out.
    Unknown,
    /// A hero's: subtracted from each hit.
    Subtracted(i32),
    /// An enemy's class: the share of the damage it stops, in percent (0 for class 3 and up).
    Stops(i32),
}

/// What the target does to a hit.
#[derive(Clone, Copy, Debug)]
struct Target {
    /// The side or back bonus.
    bonus: i32,
    immune: bool,
    armour: Armour,
    defending: bool,
    frozen: bool,
}

/// The attack's numbers before the target.
#[derive(Clone, Copy, Debug)]
struct Attack {
    /// Range efficiency × damage / 100.
    base: i32,
    /// The attacker's weapon skill in percent; None when the damage is not rolled.
    skill: Option<i32>,
    enraged: bool,
}

/// The damage of a roll that puts y off the skill by `off` (`weapon_attack_roll`).
fn rolled(base: i32, skill: i32, off: f64) -> i32 {
    let y = (off + skill.clamp(0, 100) as f64 * 0.01).clamp(0.0, 1.0);
    ((y + 1.0) * base as f64 * 0.5) as i32
}

/// The damage before the target, lowest and highest over the rolls the range covers.
fn attack_range(attack: Attack) -> (i32, i32) {
    let (low, high) = match attack.skill {
        Some(skill) => {
            let off = (RANGE_ROLL / 100.0).powi(8);
            (rolled(attack.base, skill, -off), rolled(attack.base, skill, off))
        }
        None => (attack.base, attack.base),
    };
    let rage = |d: i32| if attack.enraged { d + d } else { d };
    (rage(low), rage(high))
}

/// What a hit of `damage` does to the target (`fighter_take_hit`).
fn take_hit(damage: i32, target: Target) -> i32 {
    let mut d = damage.max(0);
    if d > 0 {
        d += target.bonus;
    }
    if target.immune {
        return 0;
    }
    d = match target.armour {
        Armour::Unknown => d,
        Armour::Subtracted(a) => (d - a).max(0),
        Armour::Stops(stops) => (100 - stops) * d / 100,
    };
    if target.defending {
        d = (d as f64 * 0.5) as i32;
    }
    if target.frozen {
        d = (d as f64 * 1.5) as i32;
    }
    d
}

/// The chance to hit in percent, from the roll's limit c (a hit when a roll of 0-100 is at most c).
fn hit_percent(limit: i32) -> i32 {
    ((limit.clamp(-1, 100) + 1) as f64 * 100.0 / 101.0).round() as i32
}

/// The roll's limit of an attack that can miss: accuracy and exposure, halved when enraged.
fn miss_limit(accuracy: f32, exposure: i32, enraged: bool) -> i32 {
    let accuracy = accuracy as f64;
    let c = (exposure as f64 * (100.0 - accuracy) * 0.1 + accuracy) as i32;
    if enraged { (c as f64 * 0.5) as i32 } else { c }
}

/// The side or back bonus of a hit from `from` at a target at `at` facing `facing` (radians).
fn side_bonus(from: (f32, f32), at: (f32, f32), facing: f32) -> i32 {
    let (dx, dy) = ((from.0 - at.0) as f64, (from.1 - at.1) as f64);
    let angle = dy.atan2(dx);
    let r = (angle - facing as f64).abs() % (2.0 * PI);
    let off = r.min(2.0 * PI - r);
    if off >= PI * BEHIND.0 {
        BEHIND.1
    } else if off >= PI * SIDE.0 {
        SIDE.1
    } else {
        0
    }
}

/// A value behind one of the game's pointers (0 when the pointer is not set).
fn value<T: GuestValue + Default>(field: Var<Option<Var<T>>>) -> T {
    field.get_checked().map_or_else(T::default, Var::get)
}

/// What the preview shows for one unit: the damage range, whether the armour is left out, the
/// hit chance.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Preview {
    low: i32,
    high: i32,
    armour_unknown: bool,
    hit: i32,
}

/// The tile's range efficiency from the mode's reach, None when the weapon doesn't reach it.
fn efficiency(mode: AimMode, x: i32, y: i32) -> Option<i32> {
    (0..mode.reach_count().get().clamp(0, 1000) as u32)
        .map(|i| mode.reach(i))
        .find(|t| t.x().get() as i32 == x && t.y().get() as i32 == y)
        .map(|t| t.efficiency().get() as i32)
}

/// The units the hit covers, in the order the game lists them (`weapon_targets`: the mode's area
/// tiles, each unit once), without units away.
fn covered(mode: AimMode) -> Vec<Unit> {
    let Some(grid) = GRID.get() else { return Vec::new() };
    let mut units: Vec<Unit> = Vec::new();
    for i in 0..mode.area_count().get().clamp(0, 1000) as u32 {
        let tile = mode.area(i);
        if let Some(unit) = grid.cell(tile.x().get() as i32, tile.y().get() as i32).and_then(|c| c.battle_unit())
            && !units.contains(&unit)
        {
            units.push(unit);
        }
    }
    units.retain(|u| u.away().get() == 0);
    units
}

/// How the target's armour and immunity count for this weapon, as far as the player knows.
fn known_defence(target: Unit, weapon: Item) -> (bool, Armour) {
    let armour_item = target.armour().get();
    let item_value = armour_item.map_or(0, |a| value(a.armour_value()));
    let bonus = value(target.armour_bonus());
    let slot = DAMAGE_TYPES.iter().position(|&t| t == value(weapon.kind()));
    if target.object().is_hero() {
        let immune = slot.zip(armour_item).is_some_and(|(s, a)| value(a.immune(s as u32)) != 0);
        return (immune, Armour::Subtracted(bonus.max(item_value)));
    }
    let immune = slot.is_some_and(|s| bestiary_known(BESTIARY, target, s as u32 + 1) != 0);
    let class = bestiary_known(BESTIARY, target, BESTIARY_ARMOUR);
    if class < 0 {
        return (immune, Armour::Unknown);
    }
    let stops = match class.max(bonus).max(item_value) {
        0 => value(weapon.light_armour_stops()),
        1 => value(weapon.medium_armour_stops()),
        2 => value(weapon.heavy_armour_stops()),
        _ => 0,
    };
    (immune, Armour::Stops(stops))
}

/// A unit's place on the battle ground (None while its pointers are not set).
fn place(unit: Unit) -> Option<(f32, f32)> {
    let c = unit.character();
    c.x().get_checked().zip(c.y().get_checked()).map(|(x, y)| (x.get(), y.get()))
}

/// The previews for the units the hit at the mouse's tile covers (none off the weapon's reach).
fn previews(mode: AimMode) -> Vec<(Unit, Preview)> {
    let (Some(attacker), Some(weapon)) = (ACTIVE_HERO.get().map(|h| h.as_unit()), mode.weapon().get()) else { return Vec::new() };
    let (x, y) = tile_at(MOUSE_X.get(), MOUSE_Y.get());
    let Some(efficiency) = efficiency(mode, x, y) else { return Vec::new() };
    let units = covered(mode);
    let Some(&first) = units.first() else { return Vec::new() };
    let enraged = attacker.enraged().get() > 0;
    let skill = (!UNROLLED_KINDS.contains(&value(weapon.attack_kind()))).then(|| fighter_weapon_skill(attacker, weapon.id().get()));
    let (low, high) = attack_range(Attack { base: efficiency * value(weapon.damage()) / 100, skill, enraged });
    // One roll decides a miss for every unit hit, with the first one's exposure.
    let unhittable = units.iter().any(|&u| value(u.kind()) == UNHITTABLE_KIND);
    let limit = if unhittable && (attacker.grid_x().get(), attacker.grid_y().get()) != UNHITTABLE_FROM {
        -1
    } else if weapon.can_miss() != 0 {
        miss_limit(value(attacker.accuracy()), value(first.exposed()), enraged)
    } else {
        100
    };
    let from = place(attacker);
    units
        .into_iter()
        .map(|target| {
            let bonus = match (from, place(target), target.character().angle().get_checked()) {
                (Some(from), Some(at), Some(facing)) if value(target.kind()) != NO_SIDE_BONUS_KIND => side_bonus(from, at, facing.get()),
                _ => 0,
            };
            let (immune, armour) = known_defence(target, weapon);
            let defence = Target { bonus, immune, armour, defending: target.defending().get() != 0, frozen: target.frozen().get() != 0 };
            let preview =
                Preview { low: take_hit(low, defence), high: take_hit(high, defence), armour_unknown: armour == Armour::Unknown, hit: hit_percent(limit) };
            (target, preview)
        })
        .collect()
}

/// The width of a text in the tooltip's font.
fn width(text: &[u8]) -> i32 {
    with_game_str(text, |text| text_width(FONT, text))
}

/// The preview's rows: the damage, then the hit chance.
fn rows(preview: &Preview) -> [Vec<u8>; 2] {
    let texts = &crate::state().texts;
    let mut damage = if preview.low == preview.high { preview.low.to_string() } else { format!("{}-{}", preview.low, preview.high) }.into_bytes();
    if preview.armour_unknown {
        damage.push(b'?');
    }
    damage.push(b' ');
    damage.extend(texts.get(texts::ATTACK_DAMAGE));
    let mut hit = format!("{}% ", preview.hit).into_bytes();
    hit.extend(texts.get(texts::ATTACK_HIT));
    [damage, hit]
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

/// One unit's card: the game's info (when the unit has it) and the preview's rows under it.
struct Card {
    unit: Unit,
    name: Option<Vec<u8>>,
    rows: [Vec<u8>; 2],
    /// Where the rows start below the card's top.
    rows_at: i32,
    size: (i32, i32),
    /// The unit's screen rectangle: left, top, right, bottom.
    rect: (i32, i32, i32, i32),
}

/// How many rows of icons `cursor_text_draw` draws for the unit: the armour class in the first
/// place once known, the known immunities 1-7 from the second place on, three to a row.
fn icon_rows(unit: Unit) -> i32 {
    let mut rows = i32::from(bestiary_known(BESTIARY, unit, BESTIARY_ARMOUR) >= 0);
    let mut column = 1;
    let mut row = 0;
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

/// The card of a unit with its preview.
fn card(unit: Unit, preview: &Preview) -> Card {
    let rows = rows(preview);
    let rows_width = rows.iter().map(|r| width(r)).max().unwrap_or(0);
    let c = unit.character();
    let rect = (c.screen_left().get(), c.screen_top().get(), c.screen_right().get(), c.screen_bottom().get());
    if !unit.object().shows_info() {
        return Card { unit, name: None, rows, rows_at: 0, size: (rows_width, 2 * ROW), rect };
    }
    let name = get_string(unit.id().get()).to_bytes();
    let icons = icon_rows(unit);
    let info_height = if icons > 0 { INFO_ICONS + icons * INFO_ICON_ROW } else { INFO_NAME + ROW };
    let w = width(&name).max(INFO_MIN_WIDTH).max(rows_width);
    Card { unit, name: Some(name), rows, rows_at: info_height + 2, size: (w, info_height + 2 + 2 * ROW), rect }
}

/// Places the cards (sizes and their units' screen rectangles) beside their units, each clear
/// of the crosshair (`keep_clear`) and of the cards placed before it, and where it can be, of the
/// fighters (`bodies`): right of the unit, else left of it, above it, below it, else moved down
/// or up from the right, all within the screen.
fn place_cards(cards: &[((i32, i32), (i32, i32, i32, i32))], keep_clear: Box, bodies: &[Box], max_x: i32, max_y: i32) -> Vec<Box> {
    let mut order: Vec<usize> = (0..cards.len()).collect();
    order.sort_by_key(|&i| (cards[i].1.1, cards[i].1.0));
    let mut placed: Vec<Option<Box>> = vec![None; cards.len()];
    for i in order {
        let ((w, h), (left, top, right, bottom)) = cards[i];
        let fit = |x: i32, y: i32| Box { x: x.clamp(0, (max_x - w).max(0)), y: y.clamp(0, (max_y - h).max(0)), w, h };
        let (x, y) = ((left + right - w) / 2, top + (bottom - top - h) / 2);
        let mut candidates =
            vec![fit(right + CARD_GAP, y), fit(left - CARD_GAP - w, y), fit(x, top - CARD_GAP - h), fit(x, bottom + CARD_GAP)];
        for step in 1..=SLIDE_STEPS {
            candidates.push(fit(right + CARD_GAP, y + step * SLIDE));
            candidates.push(fit(right + CARD_GAP, y - step * SLIDE));
        }
        let free = |b: &Box| !b.overlaps(keep_clear) && placed.iter().flatten().all(|p| !p.overlaps(*b));
        let clear_of_bodies = |b: &Box| bodies.iter().all(|body| !b.overlaps(*body));
        let chosen = candidates
            .iter()
            .copied()
            .find(|b| free(b) && clear_of_bodies(b))
            .or_else(|| candidates.iter().copied().find(free))
            .unwrap_or(candidates[0]);
        placed[i] = Some(chosen);
    }
    placed.into_iter().flatten().collect()
}

/// The screen rectangles of the location's fighters, heroes and enemies (not away).
fn fighter_bodies() -> Vec<Box> {
    objects(OBJECT_LIMIT)
        .filter(|o| o.is_fighter())
        .filter_map(|o| o.as_character())
        .filter(|c| c.away().get() == 0)
        .map(|c| {
            let (l, t) = (c.screen_left().get(), c.screen_top().get());
            Box { x: l, y: t, w: c.screen_right().get() - l, h: c.screen_bottom().get() - t }
        })
        .filter(|b| b.w > 0 && b.h > 0)
        .collect()
}

/// Draws one card at its place: the game's info drawn with the mouse moved to the card (and the
/// name in the text it draws), then the preview's rows.
fn draw_card(card: &Card, at: Box) {
    if let Some(name) = &card.name {
        TOOLTIP_TEXT.set(name);
        MOUSE_X.set(at.x - INFO_FROM_MOUSE);
        MOUSE_Y.set(at.y);
        cursor_text_draw::original(Some(card.unit));
    }
    let mut y = at.y + card.rows_at;
    for (text, shade) in card.rows.iter().zip([color(0xf0, 0x30, 0x30), color(0xff, 0xff, 0xff)]) {
        with_game_str(text, |t| draw_text(FONT, at.x, y, t, shade, true));
        y += ROW;
    }
}

/// True while the cards stand in for the game's info beside the mouse (`cursor_text_draw`'s hook
/// then draws nothing).
static HIDE_HOVER_INFO: AtomicBool = AtomicBool::new(false);

/// For `cursor_text_draw`'s hook: the game's info beside the mouse is not drawn now.
pub fn hides_hover_info() -> bool {
    HIDE_HOVER_INFO.load(Ordering::Relaxed)
}

/// The last previews --trace printed (each new set is printed once).
static TRACED: Mutex<Vec<Preview>> = Mutex::new(Vec::new());

/// Hook on `aim_mode_draw`: the original, then a card on each unit the hit covers. When the
/// unit under the mouse is one of them, the game's own info beside the mouse and its name there
/// are left out (its card shows them).
pub fn aim_draw(mode: BattleMode) -> Flow {
    if crate::state().original_aim_cursor {
        return Flow::RunOriginal;
    }
    let previews = previews(mode.as_aim_mode());
    let shown: Vec<Preview> = previews.iter().map(|p| p.1).collect();
    if crate::state().trace && !shown.is_empty() && *TRACED.lock().unwrap() != shown {
        let line: Vec<String> = shown
            .iter()
            .map(|p| format!("{}-{}{} damage, {}% hit", p.low, p.high, if p.armour_unknown { "?" } else { "" }, p.hit))
            .collect();
        eprintln!("gorky17: attack preview: {}", line.join(" | "));
        *TRACED.lock().unwrap() = shown;
    }
    let text = TOOLTIP_TEXT.to_bytes();
    let hovered_covered = HOVERED_UNIT.get().is_some_and(|h| previews.iter().any(|p| p.0 == h));
    if hovered_covered {
        HIDE_HOVER_INFO.store(true, Ordering::Relaxed);
        TOOLTIP_TEXT.set(b"");
    }
    aim_mode_draw::original(mode);
    HIDE_HOVER_INFO.store(false, Ordering::Relaxed);
    if !previews.is_empty() {
        let cards: Vec<Card> = previews.iter().map(|(unit, p)| card(*unit, p)).collect();
        let max_x = 640 + crate::game::widescreen::frame_extra() as i32;
        let max_y = if PANEL_SHOWN.get() { PANEL_TOP } else { SCREEN_BOTTOM };
        let mouse = (MOUSE_X.get(), MOUSE_Y.get());
        let crosshair = Box { x: mouse.0 - CROSSHAIR / 2, y: mouse.1 - CROSSHAIR / 2, w: CROSSHAIR, h: CROSSHAIR };
        let sizes: Vec<_> = cards.iter().map(|c| (c.size, c.rect)).collect();
        let places = place_cards(&sizes, crosshair, &fighter_bodies(), max_x, max_y);
        let show = || cards.iter().zip(&places).for_each(|(c, at)| draw_card(c, *at));
        crate::game::widescreen::over_panel_with(show).unwrap_or_else(show);
        MOUSE_X.set(mouse.0);
        MOUSE_Y.set(mouse.1);
    }
    TOOLTIP_TEXT.set(&text);
    Flow::Done(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLAIN: Target = Target { bonus: 0, immune: false, armour: Armour::Unknown, defending: false, frozen: false };

    #[test]
    fn damage_clusters_at_the_skill() {
        // A 20-damage weapon at full range: Lv.1, Lv.5 and Lv.10.
        assert_eq!(attack_range(Attack { base: 20, skill: Some(10), enraged: false }), (10, 12));
        assert_eq!(attack_range(Attack { base: 20, skill: Some(50), enraged: false }), (13, 16));
        assert_eq!(attack_range(Attack { base: 20, skill: Some(100), enraged: false }), (18, 20));
        assert_eq!(attack_range(Attack { base: 20, skill: None, enraged: true }), (40, 40));
    }

    #[test]
    fn the_target_changes_the_hit() {
        assert_eq!(take_hit(20, Target { bonus: 4, ..PLAIN }), 24);
        assert_eq!(take_hit(20, Target { armour: Armour::Stops(30), ..PLAIN }), 14);
        assert_eq!(take_hit(5, Target { armour: Armour::Subtracted(8), ..PLAIN }), 0);
        assert_eq!(take_hit(21, Target { defending: true, frozen: true, ..PLAIN }), 15);
        assert_eq!(take_hit(0, Target { bonus: 4, ..PLAIN }), 0);
        assert_eq!(take_hit(20, Target { immune: true, ..PLAIN }), 0);
    }

    #[test]
    fn hit_chance() {
        assert_eq!(hit_percent(100), 100);
        assert_eq!(hit_percent(-1), 0);
        assert_eq!(hit_percent(miss_limit(60.0, 0, false)), 60);
        assert_eq!(miss_limit(60.0, 5, false), 80);
        assert_eq!(miss_limit(60.0, 5, true), 40);
    }

    #[test]
    fn cards_do_not_overlap() {
        // Three units side by side, each card wider than the gap between them.
        let units = [((90, 60), (100, 100, 140, 180)), ((90, 60), (150, 105, 190, 185)), ((90, 60), (200, 100, 240, 180))];
        let clear = Box { x: 300, y: 300, w: 45, h: 45 };
        let places = place_cards(&units, clear, &[], 640, 406);
        assert_eq!(places.len(), 3);
        for (i, a) in places.iter().enumerate() {
            assert!(!a.overlaps(clear) && a.x >= 0 && a.x + a.w <= 640 && a.y >= 0 && a.y + a.h <= 406);
            for b in &places[i + 1..] {
                assert!(!a.overlaps(*b), "{a:?} {b:?}");
            }
        }
    }

    #[test]
    fn side_and_back() {
        // The target at the origin faces +x (angle 0).
        assert_eq!(side_bonus((1.0, 0.0), (0.0, 0.0), 0.0), 0);
        assert_eq!(side_bonus((0.0, 1.0), (0.0, 0.0), 0.0), 2);
        assert_eq!(side_bonus((-1.0, 0.0), (0.0, 0.0), 0.0), 4);
        assert_eq!(side_bonus((-1.0, 0.1), (0.0, 0.0), 2.0 * PI as f32), 4);
    }
}

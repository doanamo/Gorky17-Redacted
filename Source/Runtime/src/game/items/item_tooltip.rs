//! item_tooltip.rs: the tooltip of an item (the item list, the inventory screen) gets a second row
//! (a deliberate change from the original).
//!
//! **The original:** `item_tooltip_set` (`f_0045c6b0`: item, hero) writes the tooltip's one line
//! into the tooltip's text buffer: a healing item (kind 0x14) "Name<cyan> +25 HP"; a weapon with
//! a level (`item_level_for_hero` > 0 and the item's "is a weapon" method non-zero)
//! "Name<yellow> Lv.1"; anything else just the name. `tooltip_draw` (`f_0045bef0`) draws the
//! buffer at the mouse (+40, +20) in white, font 2, moved left or up where it would leave the
//! screen (right edge 638, bottom limit 470).
//!
//! **Here** both are replaced. The first row is "Name", then what the item does, then the level
//! last: a weapon (what the inventory's item box, `f_0042e790`, shows stats for: not ammo, the
//! "is a weapon" method non-zero) "Pistol 15 DMG Lv.1" with the damage in red, a healing item
//! "Adhesive Tape +30 HP" with the amount in cyan. A weapon also gets a second row: the game's
//! shield icons (fighterinfo.spr frames 9-11, the ones the enemy info panel uses: L, M, H) each
//! with the percentage of the damage that light, medium and heavy armor let through. The numbers
//! are the item box's own: the damage, and 100 minus the percentage each armour stops. What the
//! rows say is kept with the
//! text written in the buffer; the draw shows it only while the buffer still holds that text.

use bridge::Flow;
use bridge::canvas::{draw_text, get_string, text_width};
use bridge::heroes::{Hero, item_level_for_hero};
use bridge::input::{MOUSE_X, MOUSE_Y};
use bridge::interface::TOOLTIP_TEXT;
use bridge::items::{Item, KIND_AMMO, KIND_PLAIN};
use bridge::program::game_file_path;
use bridge::renderer::SCREEN_FORMAT;
use bridge::sprites::{SPRITE_LIBRARY, SpriteSet, draw_sprite_frame, load_sprite_set};
use bridge::with_game_str;
use std::sync::Mutex;
use std::sync::atomic::Ordering;

/// The string id of the level's unit ("Lv.").
pub(crate) const LEVEL_TEXT: u32 = 0x241;

/// The font of the tooltip, the distance between its rows, the screen limits it keeps to.
const FONT: u32 = 2;
const ROW: i32 = 13;
const MAX_X: i32 = 638;
const MAX_Y: i32 = 470;
/// Where the tooltip starts relative to the mouse.
const FROM_MOUSE_X: i32 = 40;
const FROM_MOUSE_Y: i32 = 20;

/// The armor icons row: size, row height, space between the three, the first shield's frame.
const ICON: i32 = 16;
const ICON_ROW: i32 = 17;
const ICON_GAP: i32 = 8;
const FIRST_SHIELD: u32 = 9;
/// The icons' sprite set and the kind `game_file_path` takes for it.
const ICONS_FILE: &[u8] = b"fighterinfo.spr";
const SPRITE_FILE_KIND: u32 = 1;
/// Our own reference to fighterinfo.spr (None until first needed).
static ICONS: Mutex<Option<SpriteSet>> = Mutex::new(None);

/// `--no-tooltip-left-at-edge`: a tooltip that would run past the right edge moves back to end at
/// it, over the cursor, as in the original; without it the tooltip goes left of the cursor.
pub static ORIGINAL_TOOLTIP_EDGE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The pixels between a tooltip put left of the cursor and the mouse's point.
const CURSOR_GAP: i32 = 8;

/// `--no-tooltip-shadow`: the tooltip's text straight over the picture, as in the original;
/// without it a dark see-through box lies under it (`pictures::darken`), so it reads over any scenery.
pub static ORIGINAL_TOOLTIP_BACK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The box's margin around the text, and the height of a row of the font's letters with their
/// shadow.
const BOX_MARGIN: i32 = 3;
const TEXT_HEIGHT: i32 = 11;

enum Extra {
    /// Damage and the percentages of the damage that light, medium and heavy armor let through.
    Weapon { damage: i32, light: i32, medium: i32, heavy: i32 },
    Heal(i32),
}

struct Tip {
    /// The first row, as written in the buffer.
    first: Vec<u8>,
    name: Vec<u8>,
    /// " Lv.1", or empty.
    level: Vec<u8>,
    extra: Extra,
}

static TIP: Mutex<Option<Tip>> = Mutex::new(None);

/// A colour in the screen's pixel format, as the game works it out: each channel is
/// `(value >> right) << left`. Which channel is which depends on the screen format, so it is
/// read from the shifts: the one with the highest left shift is red, the lowest blue.
pub(crate) fn color(r: u32, g: u32, b: u32) -> u32 {
    let mut channels: Vec<(u32, u32)> = (0..3)
        .map(|k| {
            let channel = SCREEN_FORMAT.channel(k);
            (channel.right().get() & 31, channel.left().get() & 31)
        })
        .collect();
    channels.sort_by_key(|p| p.1);
    [b, g, r].iter().zip(channels).map(|(&v, (right, left))| ((v as i32 >> right) << left) as u32).fold(0, |a, v| a | v)
}

/// The numbers the inventory's item box shows for a weapon, if the item has them.
fn weapon_stats(item: Item) -> Option<Extra> {
    let value = |field: bridge::Var<Option<bridge::Var<i32>>>| field.get().map(|v| v.get());
    Some(Extra::Weapon {
        damage: value(item.damage())?,
        light: 100 - value(item.light_armour_stops())?,
        medium: 100 - value(item.medium_armour_stops())?,
        heavy: 100 - value(item.heavy_armour_stops())?,
    })
}

/// The red of a weapon's damage.
pub(crate) fn damage_colour() -> u32 {
    color(0xf0, 0x30, 0x30)
}

/// A weapon's damage, when the item box would show its stats (not ammo, the "is a weapon"
/// method non-zero).
pub(crate) fn weapon_damage(item: Item) -> Option<i32> {
    let kind = item.kind().get().map_or(0, |k| k.get());
    if item.weapon() == 0 || kind == KIND_AMMO || kind == KIND_PLAIN {
        return None;
    }
    match weapon_stats(item)? {
        Extra::Weapon { damage, .. } => Some(damage),
        Extra::Heal(_) => None,
    }
}

/// The level text the tooltip shows for a weapon with a level ("Lv.1"), as the original's
/// tooltip: a weapon (not a healing item) with `item_level_for_hero` above 0.
pub(crate) fn level_text(item: Item, hero: Hero) -> Option<Vec<u8>> {
    let kind = item.kind().get().map_or(0, |k| k.get());
    if kind == KIND_PLAIN || item.weapon() == 0 {
        return None;
    }
    let level = item_level_for_hero(hero, item.id().get());
    (level > 0).then(|| [get_string(LEVEL_TEXT).to_bytes().as_slice(), level.to_string().as_bytes()].concat())
}

/// Hook on `item_tooltip_set`.
pub fn show(item: Option<Item>, hero: Option<Hero>) -> Flow {
    *TIP.lock().unwrap() = None;
    // `--no-item-stats`: the original's one line, which `draw` shows as it is.
    if !crate::state().item_stats {
        return Flow::RunOriginal;
    }
    let (Some(item), Some(hero)) = (item, hero) else {
        return Flow::Done(());
    };
    let kind = item.kind().get().map_or(0, |k| k.get());
    let id = item.id().get();
    let name = get_string(id).to_bytes();
    if kind == KIND_PLAIN {
        TOOLTIP_TEXT.set(&name);
        let extra = Extra::Heal(item.healing().get().map_or(0, |h| h.get()));
        *TIP.lock().unwrap() = Some(Tip { first: name.clone(), name, level: Vec::new(), extra });
        return Flow::Done(());
    }
    let level = item_level_for_hero(hero, id);
    let weapon = item.weapon() != 0;
    let mut level_text = Vec::new();
    if weapon && level > 0 {
        // As the original's "%s<yellow> %s%d".
        let unit = get_string(LEVEL_TEXT).to_bytes();
        level_text = [b" ".as_slice(), &unit, level.to_string().as_bytes()].concat();
        TOOLTIP_TEXT.set(&[name.as_slice(), b"<yellow>", &level_text].concat());
    } else {
        TOOLTIP_TEXT.set(&name);
    }
    if weapon
        && kind != KIND_AMMO
        && let Some(extra) = weapon_stats(item)
    {
        *TIP.lock().unwrap() = Some(Tip { first: TOOLTIP_TEXT.to_bytes(), name, level: level_text, extra });
    }
    Flow::Done(())
}

/// A piece of the first row: the text drawn (may hold a colour tag), the text measured, its colour.
type Piece = (Vec<u8>, Vec<u8>, u32);

/// The width of a text in the tooltip's font.
fn width(text: &[u8]) -> i32 {
    with_game_str(text, |text| text_width(FONT, text))
}

/// Our own reference to the armour icons, loaded the first time.
fn icons() -> Option<SpriteSet> {
    let loaded = *ICONS.lock().unwrap();
    loaded.or_else(|| {
        let icons = with_game_str(ICONS_FILE, |file| load_sprite_set(SPRITE_LIBRARY, game_file_path(SPRITE_FILE_KIND, file)));
        *ICONS.lock().unwrap() = icons;
        icons
    })
}

/// The tooltip as the game draws it, for a drawing in the original's look: the text the
/// original's `item_tooltip_set` writes (a healing item's amount in the line, no stats row), or
/// what the heal button's tooltip took the place of. The buffer is put back afterwards.
fn draw_original() {
    let shown = TOOLTIP_TEXT.to_bytes();
    let heal = TIP.lock().unwrap().as_ref().filter(|t| t.first == shown).and_then(|t| match t.extra {
        Extra::Heal(n) => Some([t.name.as_slice(), format!("<cyan> +{n} HP").as_bytes()].concat()),
        Extra::Weapon { .. } => None,
    });
    let original = heal.or_else(|| crate::game::items::walk_heal::original_tooltip(&shown));
    if let Some(text) = &original {
        TOOLTIP_TEXT.set(text);
    }
    bridge::interface::tooltip_draw::original();
    if original.is_some() {
        TOOLTIP_TEXT.set(&shown);
    }
}

/// Hook on `tooltip_draw`.
pub fn draw() -> Flow {
    if crate::render::original_look::drawing() {
        draw_original();
        return Flow::Done(());
    }
    if TOOLTIP_TEXT.is_empty() {
        return Flow::Done(());
    }
    let first = TOOLTIP_TEXT.to_bytes();
    let plain = color(0xff, 0xff, 0xff);
    let mut armor: Option<[i32; 3]> = None;
    // The first row: without our text the buffer as it is (the game's tags colour it).
    let pieces: Vec<Piece> = {
        let guard = TIP.lock().unwrap();
        match guard.as_ref().filter(|t| t.first == first) {
            Some(Tip { name, level, extra: Extra::Weapon { damage, light, medium, heavy }, .. }) => {
                armor = Some([*light, *medium, *heavy]);
                let damage = format!(" {damage} DMG").into_bytes();
                let mut v = vec![(name.clone(), name.clone(), plain), (damage.clone(), damage, damage_colour())];
                if !level.is_empty() {
                    v.push(([b"<yellow>".as_slice(), level].concat(), level.clone(), plain));
                }
                v
            }
            Some(Tip { name, extra: Extra::Heal(n), .. }) => {
                vec![(name.clone(), name.clone(), plain), (format!("<cyan> +{n} HP").into_bytes(), format!(" +{n} HP").into_bytes(), plain)]
            }
            _ => vec![(first.clone(), first.clone(), plain)],
        }
    };
    let (mut x, mut y) = (MOUSE_X.get() + FROM_MOUSE_X, MOUSE_Y.get() + FROM_MOUSE_Y);
    let widths: Vec<i32> = pieces.iter().map(|(_, measured, _)| width(measured)).collect();
    // The icons row: each shield, 2 pixels, its percentage.
    let sheet = if armor.is_some() { icons() } else { None };
    let mut armor_texts = Vec::new();
    let mut armor_width = 0;
    if let (Some(values), Some(_)) = (armor, sheet) {
        for v in values {
            let t = format!("{v}%").into_bytes();
            let w = width(&t);
            armor_width += ICON + 2 + w + if armor_texts.is_empty() { 0 } else { ICON_GAP };
            armor_texts.push((t, w));
        }
    }
    let total = widths.iter().sum::<i32>().max(armor_width);
    let below = if armor_texts.is_empty() { 0 } else { ROW + (ICON_ROW - ROW).max(0) };
    y = y.min(MAX_Y - below);
    // The game keeps the tooltip left of x 638 (the 640 screen's edge); a wide frame moves that edge
    // with it, as for `cursor_text_draw` (0 extra in a 640 frame or with `--no-wide-mouse`).
    let max_x = MAX_X + crate::game::widescreen::frame_extra() as i32;
    if x + total > max_x {
        // The game moves it back to the edge, over the cursor; we put it left of the cursor.
        x = if ORIGINAL_TOOLTIP_EDGE.load(Ordering::Relaxed) { max_x - total } else { (MOUSE_X.get() - CURSOR_GAP - total).max(0) };
    }
    if !ORIGINAL_TOOLTIP_BACK.load(Ordering::Relaxed) {
        let height = if armor_texts.is_empty() { TEXT_HEIGHT } else { ROW + ICON_ROW };
        crate::render::pictures::darken(x - BOX_MARGIN, y - BOX_MARGIN, total + 1 + 2 * BOX_MARGIN, height + 2 * BOX_MARGIN);
    }
    let mut left = x;
    for ((drawn, _, shade), w) in pieces.iter().zip(&widths) {
        with_game_str(drawn, |text| draw_text(FONT, left, y, text, *shade, true));
        left += w;
    }
    let row_y = y + ROW;
    let mut left = x;
    if let Some(sheet) = sheet {
        for (n, (t, w)) in armor_texts.iter().enumerate() {
            draw_sprite_frame(sheet, left, row_y, FIRST_SHIELD + n as u32, None);
            with_game_str(t, |text| draw_text(FONT, left + ICON + 2, row_y + 2, text, plain, true));
            left += ICON + 2 + w + ICON_GAP;
        }
    }
    Flow::Done(())
}

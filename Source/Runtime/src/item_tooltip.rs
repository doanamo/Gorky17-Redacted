//! item_tooltip.rs: the tooltip of an item (the item list, the inventory screen) gets a second row
//! (a deliberate change from the original, Phase 4; the user asked for it).
//!
//! **The original:** `item_tooltip_set` (`f_0045c6b0`, cdecl: item, hero) writes the tooltip's one
//! line into the text buffer at 0x651b50: a healing item (kind 0x14, `[item+0x368]`'s first word)
//! "Name<cyan> +25 HP"; a weapon with a level (`f_0048fdb0(name id)` > 0 and the item's vtable
//! entry 0x6c nonzero) "Name<yellow> Lv.1"; anything else just the name. `tooltip_draw`
//! (`f_0045bef0`) draws the buffer at the mouse (+40, +20) in white, font 2, moved left or up
//! where it would leave the screen (right edge 0x27e, top 0x1d6).
//!
//! **Here** both are replaced. The first row is "Name", then what the item does, then the level
//! last: a weapon (what the inventory's item box, `f_0042e790`, shows stats for: not kind 0x0a,
//! vtable entry 0x6c nonzero) "Pistol 15 DMG Lv.1" with the damage in red, a healing item
//! "Adhesive Tape +30 HP" with the amount in cyan. A weapon also gets a second row: the game's
//! shield icons (fighterinfo.spr frames 9-11, the ones the enemy info panel uses: L, M, H) each
//! with the percentage of the damage that light, medium and heavy armor let through. The numbers
//! are the item box's own: the damage is `[[item+0x1a70]]`, the percentages are 100 minus
//! `[[item+0x1a84]]`, `[[item+0x1a88]]` and `[[item+0x1a8c]]`. What the rows say is kept with the
//! text written in the buffer; the draw shows it only while the buffer still holds that text.

use crate::call_guest;
use crate::cpu::{Cpu, rd8, rd32, wr8};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};

const BUFFER: u32 = 0x0065_1b50;
const MOUSE_X: u32 = 0x0053_58b4;
const MOUSE_Y: u32 = 0x0053_58b8;

const GET_STRING: u32 = 0x0045_ba60;
const ITEM_LEVEL: u32 = 0x0048_fdb0;
const SPRINTF: u32 = 0x004f_7355;
const DRAW_TEXT: u32 = 0x0047_b4e0;
const TEXT_WIDTH: u32 = 0x0047_b5e0;
const FMT_LEVEL: u32 = 0x0052_4ea8; // "%s<yellow> %s%d"

/// The font of the tooltip, the distance between its rows, the screen limits it keeps to.
const FONT: u32 = 2;
const ROW: i32 = 13;
const MAX_X: i32 = 0x27e;
const MAX_Y: i32 = 0x1d6;

/// The armor icons row: size, row height, space between the three, the first shield's frame.
const ICON: i32 = 16;
const ICON_ROW: i32 = 17;
const ICON_GAP: i32 = 8;
const FIRST_SHIELD: u32 = 9;
const DRAW_SPRITE_FRAME: u32 = 0x0041_b920;
const FIND_SPRITE_FILE: u32 = 0x0044_a910;
const LOAD_SPRITES: u32 = 0x0041_69e0;
const LOADER: u32 = 0x0057_1708;
/// Our own copy of fighterinfo.spr (0 until first needed).
static ICONS: AtomicU32 = AtomicU32::new(0);

/// `--original-tooltip-edge`: a tooltip that would run past the right edge moves back to end at
/// it, over the cursor, as in the original; without it the tooltip goes left of the cursor.
pub static ORIGINAL_TOOLTIP_EDGE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The pixels between a tooltip put left of the cursor and the mouse's point.
const CURSOR_GAP: i32 = 8;

enum Extra {
    /// Damage and the percentages of the damage that light, medium and heavy armor let through.
    Weapon { damage: i32, light: i32, medium: i32, heavy: i32 },
    Heal(i32),
}

struct Tip {
    /// The first row, as written in the buffer.
    first: String,
    name: String,
    /// " Lv.1", or empty.
    level: String,
    extra: Extra,
}

static TIP: Mutex<Option<Tip>> = Mutex::new(None);

fn i(a: u32) -> i32 {
    rd32(a) as i32
}

fn read_string(a: u32) -> String {
    (0..200).map(|k| rd8(a + k)).take_while(|&b| b != 0).map(|b| b as char).collect()
}

fn write_string(a: u32, s: &str) {
    // read_string turns each byte into the char of that number, so each char goes back as one byte
    // (not UTF-8: the game's texts hold accented letters as single bytes).
    let mut n = 0;
    for ch in s.chars() {
        wr8(a + n, ch as u32 as u8);
        n += 1;
    }
    wr8(a + n, 0);
}

/// What the original's `ret` does for a cdecl function: the caller removes the arguments.
fn done(c: &mut Cpu) -> bool {
    c.esp += 4;
    true
}

/// A colour in the screen's pixel format, as the game works it out: each channel is
/// `(value >> right) << left` with the shifts at 0x53d66c.. (three pairs). Which pair is which
/// channel depends on the screen format, so it is read from the shifts: the pair with the
/// highest left shift is red, the lowest blue.
fn color(r: u32, g: u32, b: u32) -> u32 {
    let mut pairs: Vec<(u32, u32)> = (0..3).map(|k| (rd32(0x0053_d66c + 8 * k) & 31, rd32(0x0053_d670 + 8 * k) & 31)).collect();
    pairs.sort_by_key(|p| p.1);
    [b, g, r].iter().zip(pairs).map(|(&v, (right, left))| ((v as i32 >> right) << left) as u32).fold(0, |a, v| a | v)
}

/// The numbers the inventory's item box shows for a weapon, if the item has them.
fn weapon_stats(item: u32) -> Option<Extra> {
    let value = |offset: u32| {
        let p = rd32(item + offset);
        (p != 0).then(|| i(p))
    };
    Some(Extra::Weapon {
        damage: value(0x1a70)?,
        light: 100 - value(0x1a84)?,
        medium: 100 - value(0x1a88)?,
        heavy: 100 - value(0x1a8c)?,
    })
}

/// `item_tooltip_set` (f_0045c6b0; cdecl: item, hero).
pub fn show(c: &mut Cpu) -> bool {
    let (item, hero) = (rd32(c.esp + 4), rd32(c.esp + 8));
    *TIP.lock().unwrap() = None;
    if item == 0 || hero == 0 {
        return done(c);
    }
    let kind = rd32(rd32(item + 0x368));
    let name_id = rd32(item + 0x58);
    let name = read_string(call_guest(c, GET_STRING, &[name_id]));
    if kind == 0x14 {
        write_string(BUFFER, &name);
        let extra = Extra::Heal(i(rd32(item + 0x370)));
        *TIP.lock().unwrap() = Some(Tip { first: name.clone(), name, level: String::new(), extra });
        return done(c);
    }
    c.ecx = hero; // the original leaves the hero in ecx; the level is the hero's
    let level = call_guest(c, ITEM_LEVEL, &[name_id]) as i32;
    c.ecx = item;
    let entry = rd32(rd32(item) + 0x6c);
    let weapon = call_guest(c, entry, &[]) != 0;
    let mut level_text = String::new();
    if weapon && level > 0 {
        let unit = call_guest(c, GET_STRING, &[0x241]);
        level_text = format!(" {}{level}", read_string(unit));
        let name_ptr = call_guest(c, GET_STRING, &[name_id]);
        call_guest(c, SPRINTF, &[BUFFER, FMT_LEVEL, name_ptr, unit, level as u32]);
    } else {
        write_string(BUFFER, &name);
    }
    if weapon && kind != 0x0a {
        if let Some(extra) = weapon_stats(item) {
            *TIP.lock().unwrap() = Some(Tip { first: read_string(BUFFER), name, level: level_text, extra });
        }
    }
    done(c)
}

/// A piece of the first row: the text drawn (may hold a colour tag), the text measured, its colour.
type Piece = (String, String, u32);

/// `tooltip_draw` (f_0045bef0; cdecl, no arguments).
pub fn draw(c: &mut Cpu) -> bool {
    if rd8(BUFFER) == 0 {
        return done(c);
    }
    let first = read_string(BUFFER);
    let guard = TIP.lock().unwrap();
    let tip = guard.as_ref().filter(|t| t.first == first);
    let plain = color(0xff, 0xff, 0xff);
    let mut armor: Option<[i32; 3]> = None;
    // The first row: without our text the buffer as it is (the game's tags colour it).
    let pieces: Vec<Piece> = match tip {
        Some(Tip { name, level, extra: Extra::Weapon { damage, light, medium, heavy }, .. }) => {
            armor = Some([*light, *medium, *heavy]);
            let mut v = vec![(name.clone(), name.clone(), plain), (format!(" {damage} DMG"), format!(" {damage} DMG"), color(0xf0, 0x30, 0x30))];
            if !level.is_empty() {
                v.push((format!("<yellow>{level}"), level.clone(), plain));
            }
            v
        }
        Some(Tip { name, extra: Extra::Heal(n), .. }) => {
            vec![(name.clone(), name.clone(), plain), (format!("<cyan> +{n} HP"), format!(" +{n} HP"), plain)]
        }
        _ => vec![(first.clone(), first.clone(), plain)],
    };
    drop(guard);
    let saved_esp = c.esp;
    c.esp -= 0x200; // room for the strings, below the stack in use
    let (mut x, mut y) = (i(MOUSE_X) + 0x28, i(MOUSE_Y) + 0x14);
    let text = c.esp + 0x40;
    let mut widths = Vec::new();
    for (_, measured, _) in &pieces {
        write_string(text, measured);
        widths.push(call_guest(c, TEXT_WIDTH, &[FONT, text]) as i32);
    }
    // The icons row: each shield, 2 pixels, its percentage.
    let mut sheet = ICONS.load(Ordering::Relaxed);
    if armor.is_some() && sheet == 0 {
        write_string(text, "fighterinfo.spr");
        let file = call_guest(c, FIND_SPRITE_FILE, &[1, text]);
        c.ecx = LOADER;
        sheet = call_guest(c, LOAD_SPRITES, &[file]);
        ICONS.store(sheet, Ordering::Relaxed);
    }
    let mut armor_texts = Vec::new();
    let mut armor_width = 0;
    if let (Some(values), true) = (armor, sheet != 0) {
        for v in values {
            let t = format!("{v}%");
            write_string(text, &t);
            let w = call_guest(c, TEXT_WIDTH, &[FONT, text]) as i32;
            armor_width += ICON + 2 + w + if armor_texts.is_empty() { 0 } else { ICON_GAP };
            armor_texts.push((t, w));
        }
    }
    let width = widths.iter().sum::<i32>().max(armor_width);
    let below = if armor_texts.is_empty() { 0 } else { ROW + (ICON_ROW - ROW).max(0) };
    y = y.min(MAX_Y - below);
    // The game keeps the tooltip left of x 638 (the 640 screen's edge); a wide frame moves that edge
    // with it, as for `cursor_text_draw` (0 extra in a 640 frame or with `--original-mouse-bounds`).
    let max_x = MAX_X + crate::widescreen::frame_extra() as i32;
    if x + width > max_x {
        // The game moves it back to the edge, over the cursor; we put it left of the cursor.
        x = if ORIGINAL_TOOLTIP_EDGE.load(Ordering::Relaxed) { max_x - width } else { (i(MOUSE_X) - CURSOR_GAP - width).max(0) };
    }
    let mut left = x;
    for ((drawn, _, shade), w) in pieces.iter().zip(&widths) {
        write_string(text, drawn);
        call_guest(c, DRAW_TEXT, &[FONT, left as u32, y as u32, text, *shade, 1]);
        left += w;
    }
    let row_y = y + ROW;
    let mut left = x;
    for (n, (t, w)) in armor_texts.iter().enumerate() {
        c.ecx = sheet;
        call_guest(c, DRAW_SPRITE_FRAME, &[left as u32, row_y as u32, FIRST_SHIELD + n as u32, 0]);
        write_string(text, t);
        call_guest(c, DRAW_TEXT, &[FONT, (left + ICON + 2) as u32, (row_y + 2) as u32, text, plain, 1]);
        left += ICON + 2 + w + ICON_GAP;
    }
    c.esp = saved_esp;
    done(c)
}

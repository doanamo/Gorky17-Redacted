//! item_list.rs: the item list panel (the backpack button, in and out of battle) shows its items in
//! as many columns as it needs, side by side, instead of four rows and a scroll bar.
//!
//! **The original** (`item_list_open` `f_004b0ed0`, `item_list_update` `f_004b0f90`,
//! `item_list_draw` `f_004b12f0`, the three entries of the panel's vtable at 0x50b698): the panel
//! is the sprite set `item_list.spr` (frame 0: 101x227 pixels, a border, a dark area 75 wide for
//! the items at x 6-80, a scroll bar track at x 81-100; frame 1: the scroll handle) drawn at the
//! panel's position (floats at this+0x18/0x1c, (83, 185)). Four item cells, a table of four
//! rectangles in the data (0x52b338 + 16 per row: left, top, right, bottom, relative to the
//! panel: 74x52 pixels, 53 apart). `this+4` is the number of entries, `this+0xc` the list (each
//! entry: number owned, the item, a "used" flag); the list is sorted when it opens
//! (`f_004b1510`: weapons the hero can use first, ...). The scroll bar is a widget in the panel
//! (this+0x28; `f_004aea50` handles the mouse, wheel and keys, `f_004ae970` returns its position:
//! the first item shown; range 0 to count - 4, kept per hero at hero+0x32c4). The update shows
//! the tooltip of the item under the mouse, lets a click use the item (or, in a target mode,
//! pick it), closes the panel on a right click and answers whether the mouse is over the panel.
//!
//! **Here** both functions are replaced (hooks.txt), doing what the original does with the cells
//! laid out in a grid that grows with the entries: up to 4 entries the original's four rows and
//! one column; more, five rows, and one column for every five entries, at most `MAX_COLS`. A
//! column fills from top to bottom and the next one continues to the right, so the game's
//! sorting reads in the same order, column by column. The panel grows to the right, and, with
//! five rows, upwards (its bottom stays where it was). Its background is made from the game's own
//! frame 0, decoded (`cursor::guest_frame`) and drawn by our code: the border, the scroll bar's
//! track and the dark area keep their pixels; the dark area is extended with every other tile
//! **mirrored** (the middle of the panel for the fifth row runs down, back up and down again, so it starts and ends in matching pixels), so the tiles meet in
//! matching pixels and show no seam. The scroll bar moves to the right end and down to the
//! panel's new bottom (its track grows by a row). With more entries than the grid holds it
//! scrolls a whole column at a time (step = rows, range = the entries that do not fit, rounded up
//! to whole columns). With four entries or fewer the panel is the original's, pixel for pixel.
//!
//! **Charges** (the user asked for them, 2026-11-17): a weapon with charges (Shocker, Flame
//! Thrower, ...) shows them in its cell the way the battle panel shows them for the weapon in hand
//! (`draw_charges`), which the original list never did.

use crate::cpu::{Cpu, rd32, wr32};
use crate::{call_guest, state};
use std::sync::atomic::{AtomicI32, Ordering};

/// The entries and columns last printed (--trace).
static LAST: AtomicI32 = AtomicI32::new(0);

/// The original's rows, and the most rows with many entries.
const BASE_ROWS: i32 = 4;
const MAX_ROWS: i32 = 5;
/// The distance between rows of cells (the table's rows are 53 apart).
const ROW_PITCH: i32 = 53;
/// The most columns (the panel then ends at x 560 of the 640 pixels).
const MAX_COLS: i32 = 6;
/// The distance between columns: the dark area of frame 0 (x 6-80) is 75 wide.
const PITCH: i32 = 75;
/// Frame 0 (101x227): where the left border ends and the scroll bar starts; the rows at the top
/// and bottom kept as they are (the rest of the height is the part that grows).
const AREA_LEFT: i32 = 6;
const AREA_RIGHT: i32 = 81;
/// The dark area's first columns (x 6-10) hold the corners of the borders above and below it
/// (rows 0-7 and from row 219: the bottom's gold strip starts at x 11 after a black and brown
/// bevel; a brown dot at the top). Mirroring put them at the end of every second tile: a notch
/// in the bottom strip (next to the scroll bar with two columns). Away from the left edge those
/// rows take column 11 instead, where the strips run on unchanged (they are horizontal, so a
/// repeated column doesn't show).
const CORNER_END: i32 = 11;
const AREA_TOP: i32 = 8;
const AREA_BOTTOM: i32 = 219;
const FRAME_H: i32 = 227;
const KEEP_TOP: i32 = 40;
const KEEP_BOTTOM: i32 = 40;
/// Where the game draws (the cursor.rs pair): the picture and its bytes per row.
const TARGET_PIXELS: u32 = 0x0054_c150;
const TARGET_PITCH: u32 = 0x0054_c14c;

const CELLS: u32 = 0x0052_b338;
const HERO: u32 = 0x0065_1cb0;
const MOUSE_X: u32 = 0x0053_58b4;
const MOUSE_Y: u32 = 0x0053_58b8;
/// The draw clip rectangle: left, top, right, bottom (inclusive).
const CLIP: u32 = 0x0054_c170;
/// A sprite set drawn over an item that is in use (equipped), frame 0x2b.
const MARK_SPRITES: u32 = 0x006c_61dc;
/// The "item list is open" flag, and the one set while an item is being chosen for use.
const OPEN_FLAG: u32 = 0x006c_6248;
const PICKING: u32 = 0x006c_624b;
const USE_MODE: u32 = 0x0069_6ea0;

// The game's functions this one calls (names: Tools/Analysis/FunctionNames.txt).
const SCROLL_UPDATE: u32 = 0x004a_ea50;
const SCROLL_SET: u32 = 0x004a_e8f0;
const IS_RIGHT_OR_LEFT_DOWN: u32 = 0x0040_4810;
const CLOSE_PANEL: u32 = 0x004b_1240;
const SHOW_TOOLTIP: u32 = 0x0045_c6b0;
const PLAY_SOUND: u32 = 0x0043_27f0;
const SAME_OWNER: u32 = 0x0048_1f50;
const DRAW_ITEM: u32 = 0x0047_d6e0;
const DRAW_ITEM_2: u32 = 0x0047_d7b0;
const DRAW_TEXT: u32 = 0x0047_b4e0;
/// The battle panel's text routine (font, x, y, text, colour, 0), used for its charges number.
const DRAW_TEXT_PANEL: u32 = 0x0047_b640;
const DRAW_SPRITE_FRAME: u32 = 0x0041_b920;
/// The item's vtable: 0x6c nonzero for a weapon, 0xd0 nonzero when it has charges, 0xd8 the
/// charges left (all thiscall, no arguments; as `battle_panel_draw` `f_004b1d50` uses them).
const VT_WEAPON: u32 = 0x6c;
const VT_HAS_CHARGES: u32 = 0xd0;
const VT_CHARGES: u32 = 0xd8;
/// Frames of the mark sprite set (game_box.spr, 21x20): a red battery (drawn with the number when
/// the count is above 0) and a green one (drawn alone at 0).
const FRAME_COUNT: u32 = 0x2d;
const FRAME_ZERO: u32 = 0x2e;
const SPRINTF: u32 = 0x004f_7355;

fn i(a: u32) -> i32 {
    rd32(a) as i32
}

fn float(a: u32) -> f32 {
    f32::from_bits(rd32(a))
}

fn rows(count: i32) -> i32 {
    if count > BASE_ROWS { MAX_ROWS } else { BASE_ROWS }
}

fn columns(count: i32) -> i32 {
    let r = rows(count);
    ((count + r - 1) / r).clamp(1, MAX_COLS)
}

/// The panel's grid and place for the entries it has now.
struct Layout {
    rows: i32,
    cols: i32,
    /// The panel's top left corner: the original's, moved up by the rows added.
    x: i32,
    y: i32,
}

impl Layout {
    fn height(&self) -> i32 {
        FRAME_H + ROW_PITCH * (self.rows - BASE_ROWS)
    }
    fn width(&self) -> i32 {
        AREA_LEFT + PITCH * self.cols + (101 - AREA_RIGHT)
    }
    fn slots(&self) -> i32 {
        self.rows * self.cols
    }
}

/// Works the layout out and fits the scroll bar to it: at the right end and the new bottom, its
/// range and step; the panel is `this`.
fn layout(c: &mut Cpu, this: u32) -> Layout {
    let count = i(this + 4);
    let (rows, cols) = (rows(count), columns(count));
    let l = Layout {
        rows,
        cols,
        x: float(this + 0x18) as i32,
        y: float(this + 0x1c) as i32 - ROW_PITCH * (rows - BASE_ROWS),
    };
    let widget = this + 0x28;
    wr32(widget + 8, (l.x + 0x51 + PITCH * (cols - 1)) as u32);
    wr32(widget + 0xc, (l.y + 0x1a) as u32);
    wr32(widget + 0x24, rows as u32);
    let track = 0xaf + ROW_PITCH * (rows - BASE_ROWS);
    let max = if count > l.slots() { (count - l.slots() + rows - 1) / rows * rows } else { 0 };
    if i(widget + 0x30) != max || i(widget + 0x14) != track {
        wr32(widget + 0x30, max as u32);
        wr32(widget + 0x14, track as u32);
        c.ecx = widget;
        let cur = rd32(widget + 0x34);
        call_guest(c, SCROLL_SET, &[cur]); // clamps the position and moves the handle
    }
    l
}

/// The first item shown: the scroll position down to a whole column.
fn first_shown(this: u32, rows: i32) -> i32 {
    let max = i(this + 0x28 + 0x30);
    (i(this + 0x28 + 0x34).max(0) / rows * rows).min(max)
}

/// The screen rectangle (left, top, right, bottom) of item number `n` (counted from the first
/// shown): the first row's cell from the table, moved by the column and row and the panel's
/// place, whole numbers.
fn cell(l: &Layout, n: i32) -> (i32, i32, i32, i32) {
    let (col, row) = (n / l.rows, n % l.rows);
    (
        i(CELLS) + l.x + PITCH * col,
        i(CELLS + 4) + l.y + ROW_PITCH * row,
        i(CELLS + 8) + l.x + PITCH * col,
        i(CELLS + 12) + l.y + ROW_PITCH * row,
    )
}

fn inside(r: (i32, i32, i32, i32), x: i32, y: i32) -> bool {
    x >= r.0 && x <= r.2 && y >= r.1 && y <= r.3
}

/// Index `t` of a run of `n` source pixels repeated back and forth (0..n, n-1..0, 0..n, ...).
fn mirror(t: i32, n: i32) -> i32 {
    let p = t.rem_euclid(2 * n);
    if p < n { p } else { 2 * n - 1 - p }
}

/// The source pixel (x, y) of frame 0 for the panel's pixel (dx, dy).
#[cfg(test)]
fn source(l: &Layout, dx: i32, dy: i32) -> (i32, i32) {
    let sy = source_y(l, dy);
    (corner(dx, source_x(l, dx), sy), sy)
}

/// The source column for the panel's column `dx`, before `corner`.
fn source_x(l: &Layout, dx: i32) -> i32 {
    if dx < AREA_LEFT {
        dx
    } else if dx < AREA_LEFT + PITCH * l.cols {
        AREA_LEFT + mirror(dx - AREA_LEFT, AREA_RIGHT - AREA_LEFT)
    } else {
        AREA_RIGHT + dx - (AREA_LEFT + PITCH * l.cols)
    }
}

/// The source row for the panel's row `dy`.
fn source_y(l: &Layout, dy: i32) -> i32 {
    let h = l.height();
    if dy < KEEP_TOP {
        dy
    } else if dy >= h - KEEP_BOTTOM {
        FRAME_H - (h - dy)
    } else {
        // The middle, `extra` rows taller than the frame's: it must start where the top ends and
        // end where the bottom starts, so the source runs down, back up half the extra rows
        // and down again (mirrored where it turns; never a jump).
        let (t, mid) = (dy - KEEP_TOP, FRAME_H - KEEP_TOP - KEEP_BOTTOM);
        let extra = h - FRAME_H;
        let back = extra / 2;
        let s = if t < extra {
            t
        } else if t < extra + back {
            extra - 1 - (t - extra)
        } else {
            t - 2 * back
        };
        KEEP_TOP + s.min(mid - 1)
    }
}

/// Source column `sx` for the panel's column `dx` in source row `sy`, with the border corner's
/// columns (see `CORNER_END`) replaced by column 11 away from the panel's left edge.
fn corner(dx: i32, sx: i32, sy: i32) -> i32 {
    let border_row = sy < AREA_TOP || sy >= AREA_BOTTOM;
    if border_row && dx >= CORNER_END && (AREA_LEFT..CORNER_END).contains(&sx) { CORNER_END } else { sx }
}

/// Draws the panel's background (frame 0 of the item list's sprite set) into the game's picture,
/// inside the game's clip rectangle.
fn draw_background(l: &Layout, set: u32) {
    let Some(f) = crate::cursor::guest_frame(set, 0) else {
        return;
    };
    let (pixels, pitch) = (rd32(TARGET_PIXELS), rd32(TARGET_PITCH));
    let (cl, ct, cr, cb) = (i(CLIP), i(CLIP + 4), i(CLIP + 8), i(CLIP + 12));
    let sx: Vec<i32> = (0..l.width()).map(|dx| source_x(l, dx)).collect();
    for dy in 0..l.height() {
        let py = l.y + dy;
        if py < ct || py > cb {
            continue;
        }
        let sy = source_y(l, dy);
        let row = sy as usize * f.width;
        for (dx, &x) in sx.iter().enumerate() {
            let px = l.x + dx as i32;
            if px < cl || px > cr {
                continue;
            }
            if let Some(v) = f.pixels[row + corner(dx as i32, x, sy) as usize] {
                crate::cpu::wr16(pixels.wrapping_add(py as u32 * pitch + 2 * px as u32), v);
            }
        }
    }
}

/// What the original's `ret` does for a fastcall function without stack arguments.
fn done(c: &mut Cpu, value: u32) -> bool {
    c.eax = value;
    c.esp += 4;
    true
}

/// `item_list_update` (f_004b0f90; fastcall: ecx = the panel; returns true when the mouse is
/// over it). Returns true if our code did the work.
pub fn update(c: &mut Cpu) -> bool {
    let this = c.ecx;
    let l = layout(c, this);
    let widget = this + 0x28;
    c.ecx = widget;
    call_guest(c, SCROLL_UPDATE, &[]);
    let hero = rd32(HERO);
    if hero != 0 {
        wr32(hero + 0x32c4, rd32(widget + 0x34));
    }
    if call_guest(c, IS_RIGHT_OR_LEFT_DOWN, &[2]) != 0 {
        crate::cpu::wr8(PICKING, 0);
        c.ecx = this;
        call_guest(c, CLOSE_PANEL, &[]);
        return done(c, 1);
    }
    let count = i(this + 4);
    let first = first_shown(this, l.rows);
    let (mx, my) = (i(MOUSE_X), i(MOUSE_Y));
    for n in 0..l.slots() {
        if !inside(cell(&l, n), mx, my) {
            continue;
        }
        let index = first + n;
        if index >= count {
            break;
        }
        let item = rd32(rd32(rd32(this + 0xc) + 4 * index as u32) + 4);
        call_guest(c, SHOW_TOOLTIP, &[item, hero]);
        if call_guest(c, IS_RIGHT_OR_LEFT_DOWN, &[1]) == 0 {
            break;
        }
        call_guest(c, PLAY_SOUND, &[0x0051_f5f4, 0x0069_71f8, 0x3f80_0000]);
        if crate::cpu::rd8(PICKING) != 0 {
            crate::cpu::wr8(PICKING, 0);
            crate::cpu::wr8(OPEN_FLAG, 0);
            call_guest(c, if rd32(USE_MODE) == 0 { 0x0045_b380 } else { 0x0045_b3a0 }, &[item]);
            return done(c, 1);
        }
        if call_guest(c, SAME_OWNER, &[rd32(rd32(HERO) + 0x58), rd32(item + 0x58)]) & 0xff == 0 {
            if rd32(USE_MODE) == 0 {
                call_guest(c, 0x0045_b390, &[item]);
            } else {
                c.ecx = item;
                let f = rd32(rd32(item) + 0x6c);
                let flag = call_guest(c, f, &[]);
                call_guest(c, if flag == 0 { 0x0045_b3d0 } else { 0x0045_b3e0 }, &[item]);
            }
        }
        let held = rd32(HERO) + 0x3250;
        let before = rd32(held);
        if before != 0 {
            c.ecx = before;
            call_guest(c, 0x004a_dd00, &[1]);
        }
        wr32(held, item);
        c.ecx = item;
        call_guest(c, 0x004a_dd00, &[0xb]);
        c.ecx = rd32(HERO);
        call_guest(c, 0x0042_b300, &[]);
        crate::cpu::wr8(OPEN_FLAG, 0);
        call_guest(c, 0x004b_2ca0, &[1]);
        break;
    }
    // Is the mouse over the panel?
    let set = rd32(this + 0x24);
    if set == 0 {
        return done(c, 0);
    }
    let (mut w, mut h) = (0, 0);
    if i(set + 8) > 0 {
        let dims = rd32(rd32(set + 0xc) + 4);
        (w, h) = ((dims & 0x7fff) as i32, (dims >> 16) as i32);
    }
    let _ = (w, h);
    let over = inside((l.x, l.y, l.x + l.width() - 1, l.y + l.height() - 1), mx, my);
    done(c, over as u32)
}

/// Calls entry `offset` of the item's vtable (thiscall, no arguments).
fn virtual_call(c: &mut Cpu, item: u32, offset: u32) -> i32 {
    c.ecx = item;
    let f = rd32(rd32(item) + offset);
    call_guest(c, f, &[]) as i32
}

/// The charges of a weapon that has them, drawn in its cell the way the battle panel draws them
/// for the hero's weapon slot (`battle_panel_draw` `f_004b1d50`, 0x4b21f0): the red battery and the
/// number when the count is above 0, else the green battery alone; the battery at the cell's
/// left + 3, top + 0x22, the number at left + 0x18, top + 0x2b in font 2. The six item classes
/// with charges all return `max([item+0x1ab4], 0)` (Shocker, Flame Thrower, ...). The original list
/// shows them nowhere; the panel only for the weapon in hand. `text` is room for the number on
/// the guest stack.
fn draw_charges(c: &mut Cpu, item: u32, r: (i32, i32, i32, i32), text: u32) {
    if virtual_call(c, item, VT_WEAPON) == 0 || virtual_call(c, item, VT_HAS_CHARGES) == 0 {
        return;
    }
    let charges = virtual_call(c, item, VT_CHARGES);
    let frame = if charges < 1 { FRAME_ZERO } else { FRAME_COUNT };
    c.ecx = rd32(MARK_SPRITES);
    call_guest(c, DRAW_SPRITE_FRAME, &[(r.0 + 3) as u32, (r.1 + 0x22) as u32, frame, 0]);
    if charges < 1 {
        return;
    }
    call_guest(c, SPRINTF, &[text, 0x0051_c948, charges as u32]);
    let shade = |value: u32, right: u32, left: u32| ((value as i32 >> (rd32(right) & 31)) << (rd32(left) & 31)) as u32;
    let color = shade(0xd2, 0x0053_d66c, 0x0053_d670) | shade(0xd2, 0x0053_d674, 0x0053_d678) | shade(0xc0, 0x0053_d67c, 0x0053_d680);
    call_guest(c, DRAW_TEXT_PANEL, &[2, (r.0 + 0x18) as u32, (r.1 + 0x2b) as u32, text, color, 0]);
}

/// `item_list_draw` (f_004b12f0; fastcall: ecx = the panel, nothing returned).
pub fn draw(c: &mut Cpu) -> bool {
    let this = c.ecx;
    let set = rd32(this + 0x24);
    if set == 0 {
        return done(c, c.eax);
    }
    if state().trace {
        let shape = (i(this + 4), rows(i(this + 4)), columns(i(this + 4)));
        if LAST.swap(shape.0 * 256 + shape.1 * 16 + shape.2, Ordering::Relaxed) != shape.0 * 256 + shape.1 * 16 + shape.2 {
            eprintln!("gorky17: item list: {} entries, {} rows, {} columns", shape.0, shape.1, shape.2);
        }
    }
    let l = layout(c, this);
    let saved_esp = c.esp;
    c.esp -= 0x200; // room for a rectangle and a string, below the stack in use
    let (rect, text) = (c.esp + 0x40, c.esp + 0x80);
    draw_background(&l, set);
    // The scroll bar (arrows and handle).
    let widget = this + 0x28;
    c.ecx = widget;
    call_guest(c, rd32(rd32(widget)), &[]);
    // The items.
    let (first, count) = (first_shown(this, l.rows), i(this + 4));
    let list = rd32(this + 0xc);
    for n in 0..l.slots() {
        let index = first + n;
        if index >= count {
            break;
        }
        let entry = rd32(list + 4 * index as u32);
        let item = rd32(entry + 4);
        let sprite = rd32(item + 0x3a4);
        if sprite == 0 {
            continue;
        }
        let r = cell(&l, n);
        for (k, v) in [r.0, r.1, r.2, r.3].iter().enumerate() {
            wr32(rect + 4 * k as u32, *v as u32);
        }
        call_guest(c, DRAW_ITEM, &[rect, sprite, 1]);
        call_guest(c, DRAW_ITEM_2, &[rect, sprite, 1]);
        if rd32(rd32(item + 0x368)) == 10 || i(entry) > 1 {
            call_guest(c, SPRINTF, &[text, 0x0051_c948, rd32(entry)]);
            let shade = |value: u32, right: u32, left: u32| ((value as i32 >> (rd32(right) & 31)) << (rd32(left) & 31)) as u32;
            let color = shade(0xd2, 0x0053_d66c, 0x0053_d670) | shade(0xd2, 0x0053_d674, 0x0053_d678) | shade(0xc0, 0x0053_d67c, 0x0053_d680);
            call_guest(c, DRAW_TEXT, &[3, (r.2 - 14) as u32, (r.1 + 7) as u32, text, color, 1]);
        }
        draw_charges(c, item, r, text);
        if crate::cpu::rd8(entry + 8) != 0 {
            wr32(rect, (r.0 - 1) as u32);
            call_guest(c, DRAW_ITEM, &[rect, rd32(MARK_SPRITES), 0x2b]);
        }
    }
    c.esp = saved_esp;
    done(c, c.eax)
}

#[cfg(test)]
mod tests {
    use super::{AREA_LEFT, CORNER_END, Layout, MAX_COLS, PITCH, columns, rows, source};

    #[test]
    fn columns_follow_the_entries() {
        // Four rows up to four entries, then five; one column at least, six at most.
        let got: Vec<i32> = [0, 1, 4, 5, 6, 10, 11, 30, 31, 99].iter().map(|&n| columns(n)).collect();
        assert_eq!(got, [1, 1, 1, 1, 2, 2, 3, 6, 6, 6]);
        assert_eq!([4, 5].map(rows), [4, 5]);
    }

    #[test]
    fn corner_columns_stay_left() {
        // One column: frame 0's own columns in every row. More: in the border rows the corner's
        // columns (x 6-10) only at the left edge; the dark area's rows keep the mirrored tiles.
        let one = Layout { rows: 4, cols: 1, x: 0, y: 0 };
        assert!((0..one.width()).all(|dx| [0, 100, 220].iter().all(|&dy| source(&one, dx, dy).0 == dx)));
        for cols in 2..=MAX_COLS {
            let l = Layout { rows: 5, cols, x: 0, y: 0 };
            let bottom = l.height() - 3;
            for dx in CORNER_END..l.width() {
                assert!(!(AREA_LEFT..CORNER_END).contains(&source(&l, dx, bottom).0), "{cols} {dx}");
                assert!(!(AREA_LEFT..CORNER_END).contains(&source(&l, dx, 2).0), "{cols} {dx}");
            }
            assert_eq!(source(&l, AREA_LEFT + PITCH * 2 - 1, 100).0, AREA_LEFT);
        }
    }
}

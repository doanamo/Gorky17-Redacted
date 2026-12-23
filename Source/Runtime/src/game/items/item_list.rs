//! item_list.rs: the item list panel (the backpack button, in and out of battle) shows its items in
//! a grid of up to three columns, instead of four rows and a scroll bar.
//!
//! **The original** (`item_list_open` `f_004b0ed0`, `item_list_update` `f_004b0f90`,
//! `item_list_draw` `f_004b12f0`, the three entries of the panel's vtable): the panel is the
//! sprite set `item_list.spr` (frame 0: 101x227 pixels, a border, a dark area 75 wide for the
//! items at x 6-80, a scroll bar track at x 81-100; frame 1: the scroll handle) drawn at the
//! panel's position (83, 185). Four item cells, a table of four rectangles in the data (left,
//! top, right, bottom, relative to the panel: 74x52 pixels, 53 apart). The list object holds the
//! number of entries and the entries (each: number owned, the item, a "can't use" flag); the list
//! is filled and sorted when it opens (`item_list_fill_and_sort` `f_004b1510`: the bag's healing
//! items, armour, ammo above 0 and weapons; reordered by item_order.rs). The scroll bar is a
//! widget in the panel (`scroll_widget_update` `f_004aea50` handles the mouse and keys,
//! `scroll_widget_position` `f_004ae970` returns its position: the first item shown; range 0 to
//! count - 4, kept per hero). The update shows
//! the tooltip of the item under the mouse, lets a click use the item (or, in a target mode,
//! pick it), closes the panel on a right click and answers whether the mouse is over the panel.
//!
//! **Here** both functions are replaced (hooks.rs), doing what the original does with the cells
//! laid out in a grid that grows with the entries and always ends in an empty cell, so the player
//! sees that nothing follows: as many columns as the entries and the empty cell need with
//! five rows, at most `MAX_COLS`, then only the rows they need in those columns, at least the
//! original's four (6 entries: two columns of four rows, the last empty). A
//! row fills from left to right and the next one continues below, so the game's sorting reads in
//! the same order, row by row, and the items keep their places as the grid scrolls. The panel
//! grows to the right, and, with
//! five rows, upwards (its bottom stays where it was). Its background is made from the game's own
//! frame 0, decoded (`cursor::guest_frame`) and drawn by our code: the border, the scroll bar's
//! track and the dark area keep their pixels; the dark area is extended with every other tile
//! **mirrored** (the middle of the panel for the fifth row runs down, back up and down again, so it starts and ends in matching pixels), so the tiles meet in
//! matching pixels and show no seam. The scroll bar moves to the right end and down to the
//! panel's new bottom (its track grows by a row). With more entries than the grid holds it
//! scrolls a whole row at a time (step = columns, range = the entries and the empty cell that do
//! not fit, rounded up to whole rows). With three entries or fewer the panel is the original's, pixel for pixel.
//!
//! **Charges and ammo**: a weapon with charges (Shocker, Flame Thrower, ...) or one that fires
//! ammo shows them in its cell the way the battle panel shows them for the weapon in hand
//! (`draw_charges`, `draw_ammo`), which the original list never did.
//!
//! **Ammo and armour entries are left out** (`shown`): each weapon shows its own ammo, and armour
//! is worn only from the inventory screen's armour slot (both use modes apply healing items
//! alone). The weapons the hero can't use stay, with the game's "can't use" mark, so the player
//! sees they are there. Ammo and armour stay while a give picks its item (`ITEM_PICKING`: the
//! panel's give button opens the list for that), so they can still be handed to another hero,
//! and with `--no-usable-items-only`. The list is filled and sorted as before (item_order.rs);
//! only what is drawn and clicked skips them, so the order is kept.

use crate::platform::mac::cursor::Frame;
use crate::state;
use std::sync::{Arc, Mutex};
use bridge::battle::{BATTLE_RUNNING, enter_aim_mode, enter_battle_give_item_mode, enter_battle_use_item_mode, enter_give_item_mode, enter_use_item_mode};
use bridge::canvas::draw_text_centred;
use bridge::heroes::{ACTIVE_HERO, Hero, draw_portrait, hero_update_held, hero_weapon_listed};
use bridge::input::{LEFT_BUTTON, MOUSE_X, MOUSE_Y, RIGHT_BUTTON, mouse_button_pressed};
use bridge::interface::item_tooltip_set;
use bridge::items::{Item, KIND_AMMO, KIND_ARMOUR, PLACE_BAG, PLACE_HAND, find_owner_item_stack, item_set_place};
use bridge::panel::{
    ITEM_LIST_CELL, ITEM_LIST_OPEN, ITEM_PICKING, ItemList, ItemListEntry, PANEL_SPRITES, item_list_close, item_list_draw, item_list_update, panel_ammo_refresh,
    scroll_widget_set, scroll_widget_update,
};
use bridge::renderer::SCREEN_FORMAT;
use bridge::sound::{INTERFACE_SOUND_PLACE, ITEM_CHOOSE_SOUND, sound_slot_play};
use bridge::sprites::{SPRITE_CLIP, SPRITE_TARGET, SpriteSet, draw_sprite_frame, fit_sprite_in_rect, with_rect};
use bridge::{Flow, with_game_str};
use std::sync::atomic::{AtomicI32, Ordering};

/// The entries and columns last printed (--trace-game).
static LAST: AtomicI32 = AtomicI32::new(0);

/// The original's rows (the fewest here), and the most.
const BASE_ROWS: i32 = 4;
const MAX_ROWS: i32 = 5;
/// The distance between rows of cells (the table's rows are 53 apart).
pub const ROW_PITCH: i32 = 53;
/// The most columns (the panel then ends at x 334 of the 640 pixels, short of the screen's
/// middle).
const MAX_COLS: i32 = 3;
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
/// The scroll bar's place relative to the panel's top left corner (the right column's), and its
/// track's length with four rows as the widget keeps it: less the handle's height (the game opens
/// it with 175 and a 29 pixels high handle; more would take the handle past the track's end).
const SCROLL_DX: i32 = 81;
const SCROLL_DY: i32 = 26;
const SCROLL_TRACK: i32 = 175 - 29;
/// The font of the charges and ammo (the counts': item_badges.rs, `draw_count`).
const CHARGES_FONT: u32 = 2;
/// Where a cell's count is (from its right and its top), its battery or ammo frame and the
/// charges' or ammo's number (from its left and its top: the panel's places in its weapon slot).
const COUNT_DX: i32 = 14;
const COUNT_DY: i32 = 7;
const BATTERY_DX: i32 = 3;
const BATTERY_DY: i32 = 34;
const CHARGES_DX: i32 = 24;
const CHARGES_DY: i32 = 43;
/// The frame of an item's sprite set the list draws, and the panel's frame marking an item the
/// hero can't use.
const ITEM_FRAME: u32 = 1;
const UNUSABLE_MARK: u32 = 0x2b;
/// The frame of the panel's sprite set (game_box.spr) for ammo, drawn where the battery is.
const FRAME_AMMO: u32 = 0x2c;
/// The frames of the panel's sprite set (game_box.spr, 21x20) for charges: a red battery (drawn
/// with the number when the count is above 0) and a green one (drawn alone at 0).
const FRAME_COUNT: u32 = 0x2d;
const FRAME_ZERO: u32 = 0x2e;

/// The cells `count` entries need: one each, and an empty one that shows where the list ends.
fn cells(count: i32) -> i32 {
    count + 1
}

/// The columns those cells need with the most rows.
fn columns(count: i32) -> i32 {
    ((cells(count) + MAX_ROWS - 1) / MAX_ROWS).clamp(1, MAX_COLS)
}

/// The rows they need in those columns.
fn rows(count: i32) -> i32 {
    let c = columns(count);
    ((cells(count) + c - 1) / c).clamp(BASE_ROWS, MAX_ROWS)
}

/// The first entry shown with the list scrolled to its end (0 when all its cells fit).
fn last_first(count: i32, slots: i32, cols: i32) -> i32 {
    ((cells(count) - slots).max(0) + cols - 1) / cols * cols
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

/// Works the layout out for `count` entries shown and fits the scroll bar to it: at the right
/// end and the new bottom, its range and step.
fn layout(this: ItemList, count: i32) -> Layout {
    let (rows, cols) = (rows(count), columns(count));
    let l = Layout { rows, cols, x: this.x().get() as i32, y: this.y().get() as i32 - ROW_PITCH * (rows - BASE_ROWS) };
    let scroll = this.scroll();
    scroll.x().set(l.x + SCROLL_DX + PITCH * (cols - 1));
    scroll.y().set(l.y + SCROLL_DY);
    scroll.step().set(cols);
    let track = SCROLL_TRACK + ROW_PITCH * (rows - BASE_ROWS);
    let max = last_first(count, l.slots(), cols);
    if scroll.max().get() != max || scroll.track().get() != track {
        scroll.max().set(max);
        scroll.track().set(track);
        scroll_widget_set(scroll, scroll.position().get()); // clamps the position and moves the handle
    }
    l
}

/// Where the panel is now (left, top, right, bottom), from its scroll bar, which `layout` puts at
/// its right end and grows with its rows (scroll_pan.rs).
pub fn area(this: ItemList) -> (i32, i32, i32, i32) {
    let scroll = this.scroll();
    let top = scroll.y().get() - SCROLL_DY;
    let right = scroll.x().get() + (101 - AREA_RIGHT);
    (this.x().get() as i32, top, right, top + FRAME_H + scroll.track().get() - SCROLL_TRACK)
}

/// The first item shown: the scroll position down to a whole row.
fn first_shown(this: ItemList, cols: i32) -> i32 {
    let scroll = this.scroll();
    (scroll.position().get().max(0) / cols * cols).min(scroll.max().get())
}

/// Entry `index` of the list.
fn entry(this: ItemList, index: i32) -> Option<ItemListEntry> {
    this.entries().get()?.entry(index as u32).get()
}

/// The entries the list shows, as indices of the game's list: all but ammo and armour, or all of
/// them while a give picks its item or with `--no-usable-items-only`.
fn shown(this: ItemList) -> Vec<i32> {
    let all = ITEM_PICKING.get() || state().original_item_list_entries;
    let hidden = |i: i32| {
        entry(this, i).and_then(|e| e.item().get()).is_some_and(|item| matches!(item.kind_number(), KIND_AMMO | KIND_ARMOUR))
    };
    (0..this.count().get()).filter(|&i| all || !hidden(i)).collect()
}

/// The screen rectangle (left, top, right, bottom) of item number `n` (counted from the first
/// shown, row by row): the first row's cell from the table, moved by the column and row and the
/// panel's place, whole numbers.
fn cell(l: &Layout, n: i32) -> (i32, i32, i32, i32) {
    let (col, row) = (n % l.cols, n / l.cols);
    let c = ITEM_LIST_CELL;
    (
        c.left().get() + l.x + PITCH * col,
        c.top().get() + l.y + ROW_PITCH * row,
        c.right().get() + l.x + PITCH * col,
        c.bottom().get() + l.y + ROW_PITCH * row,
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

/// The panel's background for a layout's rows and columns, made from frame 0 of the item list's
/// sprite set once (kept with that frame): stretched by `source_x` and `source_y`.
static BACKGROUNDS: Mutex<Vec<(Arc<Frame>, (i32, i32), Arc<Frame>)>> = Mutex::new(Vec::new());

fn background(l: &Layout, f: Arc<Frame>) -> Arc<Frame> {
    let mut made = BACKGROUNDS.lock().unwrap();
    if let Some((.., b)) = made.iter().find(|(from, size, _)| Arc::ptr_eq(from, &f) && *size == (l.rows, l.cols)) {
        return b.clone();
    }
    let (width, height) = (l.width().max(0) as usize, l.height().max(0) as usize);
    let sx: Vec<i32> = (0..width as i32).map(|dx| source_x(l, dx)).collect();
    let mut pixels = Vec::with_capacity(width * height);
    for dy in 0..height as i32 {
        let sy = source_y(l, dy);
        let row = sy as usize * f.width;
        pixels.extend(sx.iter().enumerate().map(|(dx, &x)| f.pixels.get(row + corner(dx as i32, x, sy) as usize).copied().flatten()));
    }
    let b = Arc::new(Frame { width, height, pixels });
    made.retain(|(from, ..)| Arc::ptr_eq(from, &f));
    made.push((f, (l.rows, l.cols), b.clone()));
    b
}

/// Draws the panel's background (frame 0 of the item list's sprite set, `background`) into the
/// game's picture, inside the game's clip rectangle; over the 3D picture on the GPU the window
/// draws it (`pictures::draw_own`).
fn draw_background(l: &Layout, set: SpriteSet) {
    let Some(f) = crate::platform::mac::cursor::guest_frame(set, 0) else {
        return;
    };
    let b = background(l, f);
    if crate::render::pictures::own_pictures() {
        crate::render::pictures::draw_own(&b, None, l.x, l.y, [1.0; 3]);
        return;
    }
    let clip = SPRITE_CLIP;
    let (cl, ct, cr, cb) = (clip.left().get(), clip.top().get(), clip.right().get(), clip.bottom().get());
    for (i, p) in b.pixels.iter().enumerate() {
        let (px, py) = (l.x + (i % b.width) as i32, l.y + (i / b.width) as i32);
        if let Some(v) = *p
            && (cl..=cr).contains(&px)
            && (ct..=cb).contains(&py)
            && let Some(pixel) = SPRITE_TARGET.pixel(px, py)
        {
            pixel.set(v);
        }
    }
}

/// The colour of the list's numbers, as the original works it out from the screen's pixel
/// format: 0xd2, 0xd2 and 0xc0 in its three channels, in the format's order.
pub(crate) fn number_colour() -> u32 {
    [0xd2, 0xd2, 0xc0]
        .iter()
        .enumerate()
        .map(|(k, &value): (usize, &i32)| {
            let channel = SCREEN_FORMAT.channel(k as u32);
            ((value >> (channel.right().get() & 31)) << (channel.left().get() & 31)) as u32
        })
        .fold(0, |a, v| a | v)
}

/// Hook on `item_list_update` (true when the mouse is over the list).
pub fn update(this: ItemList) -> Flow<u32> {
    if crate::render::original_look::live() {
        let mut over = 0;
        as_original(this, || over = item_list_update::original(this));
        return Flow::Done(over);
    }
    let shown = shown(this);
    let count = shown.len() as i32;
    let l = layout(this, count);
    let scroll = this.scroll();
    scroll_widget_update(scroll);
    let hero = ACTIVE_HERO.get();
    if let Some(hero) = hero {
        hero.item_list_scroll().set(scroll.position().get());
    }
    if mouse_button_pressed(RIGHT_BUTTON) != 0 {
        ITEM_PICKING.set(false);
        item_list_close(this);
        return Flow::Done(1);
    }
    let first = first_shown(this, l.cols);
    let (mx, my) = (MOUSE_X.get(), MOUSE_Y.get());
    for n in 0..l.slots() {
        if !inside(cell(&l, n), mx, my) {
            continue;
        }
        let index = first + n;
        if index >= count {
            break;
        }
        let item = entry(this, shown[index as usize]).and_then(|e| e.item().get());
        item_tooltip_set(item, hero);
        if mouse_button_pressed(LEFT_BUTTON) == 0 {
            break;
        }
        sound_slot_play(ITEM_CHOOSE_SOUND, INTERFACE_SOUND_PLACE, 1.0);
        let (Some(item), Some(hero)) = (item, ACTIVE_HERO.get()) else {
            break;
        };
        if ITEM_PICKING.get() {
            ITEM_PICKING.set(false);
            ITEM_LIST_OPEN.set(false);
            if BATTLE_RUNNING.get() == 0 { enter_give_item_mode(item) } else { enter_battle_give_item_mode(item) }
            return Flow::Done(1);
        }
        if !hero_weapon_listed(hero.id().get(), item.id().get()) {
            if BATTLE_RUNNING.get() == 0 {
                enter_use_item_mode(item);
            } else if item.weapon() == 0 {
                enter_battle_use_item_mode(item);
            } else {
                enter_aim_mode(item);
            }
        }
        take_in_hand(item);
        ITEM_LIST_OPEN.set(false);
        panel_ammo_refresh(true);
        break;
    }
    // Is the mouse over the panel?
    if this.sprites().get().is_none() {
        return Flow::Done(0);
    }
    let over = inside((l.x, l.y, l.x + l.width() - 1, l.y + l.height() - 1), mx, my);
    Flow::Done(over as u32)
}

/// The active hero takes the item in hand; the one held before goes back to the bag.
fn take_in_hand(item: Item) {
    let Some(hero) = ACTIVE_HERO.get() else { return };
    if let Some(before) = hero.hand().get() {
        item_set_place(before, PLACE_BAG);
    }
    hero.hand().set(Some(item));
    item_set_place(item, PLACE_HAND);
    hero_update_held(hero);
}

/// The charges of a weapon that has them, drawn in its cell the way the battle panel draws them
/// for the hero's weapon slot (`battle_panel_draw` `f_004b1d50`): the red battery and the number
/// when the count is above 0, else the green battery alone. The six item classes with charges
/// all give the charges left, at least 0 (Shocker, Flame Thrower, ...). The original list shows
/// them nowhere; the panel only for the weapon in hand.
fn draw_charges(item: Item, r: (i32, i32, i32, i32)) {
    if item.weapon() == 0 || item.has_charges() == 0 {
        return;
    }
    let charges = item.charges();
    let frame = if charges < 1 { FRAME_ZERO } else { FRAME_COUNT };
    if let Some(marks) = PANEL_SPRITES.get() {
        draw_sprite_frame(marks, r.0 + BATTERY_DX, r.1 + BATTERY_DY, frame, None);
    }
    if charges < 1 {
        return;
    }
    let colour = number_colour();
    with_game_str(charges.to_string().as_bytes(), |text| draw_text_centred(CHARGES_FONT, r.0 + CHARGES_DX, r.1 + CHARGES_DY, text, colour, false));
}

/// The ammo of a weapon that fires it, drawn in its cell the way the battle panel draws it for
/// the hero's weapon slot (`battle_panel_draw`): the ammo frame where the battery goes and the
/// number of the hero's own stack of the weapon's ammo id (as `panel_ammo_refresh` counts it; 0
/// without a stack), also at 0. The panel draws it only for an ammo id above 0.
fn draw_ammo(item: Item, hero: Hero, r: (i32, i32, i32, i32)) {
    if item.weapon() == 0 {
        return;
    }
    let Some(id) = item.ammo_id().filter(|&id| id as i32 > 0) else { return };
    let Some(owner) = hero.name() else { return };
    let ammo = find_owner_item_stack(id, owner).and_then(|stack| stack.count().get()).map_or(0, |c| c.get() as i32);
    if let Some(marks) = PANEL_SPRITES.get() {
        draw_sprite_frame(marks, r.0 + BATTERY_DX, r.1 + BATTERY_DY, FRAME_AMMO, None);
    }
    let colour = number_colour();
    with_game_str(ammo.to_string().as_bytes(), |text| draw_text_centred(CHARGES_FONT, r.0 + CHARGES_DX, r.1 + CHARGES_DY, text, colour, false));
}

/// Runs `f` (the game's own draw or update of the list) with the scroll bar where the game keeps
/// it, counting entries a step at a time, then puts the bar's fields back (a scroll `f` made
/// kept): for the original's look, whose list is the game's (four rows, the ammo and armour
/// entries, no charges, ammo or badges in the cells).
fn as_original(this: ItemList, f: impl FnOnce()) {
    let scroll = this.scroll();
    let fields = [scroll.x(), scroll.y(), scroll.step(), scroll.max(), scroll.track(), scroll.position(), scroll.handle()];
    let kept = fields.map(|f| f.get());
    scroll.x().set(this.x().get() as i32 + SCROLL_DX);
    scroll.y().set(this.y().get() as i32 + SCROLL_DY);
    scroll.step().set(1);
    scroll.max().set((this.count().get() - BASE_ROWS).max(0));
    scroll.track().set(SCROLL_TRACK);
    scroll_widget_set(scroll, kept[5]);
    let set = scroll.position().get();
    f();
    let now = scroll.position().get();
    for (f, k) in fields.iter().zip(kept) {
        f.set(k);
    }
    if now != set {
        scroll_widget_set(scroll, now);
    }
}

/// Hook on `item_list_draw`.
pub fn draw(this: ItemList) -> Flow {
    if crate::render::original_look::drawing() {
        as_original(this, || item_list_draw::original(this));
        return Flow::Done(());
    }
    let Some(set) = this.sprites().get() else {
        return Flow::Done(());
    };
    let shown = shown(this);
    let count = shown.len() as i32;
    if state().trace_game {
        let shape = (count, rows(count), columns(count));
        if LAST.swap(shape.0 * 256 + shape.1 * 16 + shape.2, Ordering::Relaxed) != shape.0 * 256 + shape.1 * 16 + shape.2 {
            eprintln!("gorky17: item list: {} entries, {} rows, {} columns", shape.0, shape.1, shape.2);
        }
    }
    let l = layout(this, count);
    draw_background(&l, set);
    // The scroll bar (arrows and handle).
    this.scroll().draw();
    // The items.
    let first = first_shown(this, l.cols);
    for n in 0..l.slots() {
        let index = first + n;
        if index >= count {
            break;
        }
        let Some(entry) = entry(this, shown[index as usize]) else { continue };
        let Some(item) = entry.item().get() else { continue };
        let Some(sprite) = item.sprite().get() else { continue };
        let r = cell(&l, n);
        with_rect(r.0, r.1, r.2, r.3, |rect| {
            draw_portrait(Some(rect), Some(sprite), ITEM_FRAME);
            fit_sprite_in_rect(rect, Some(sprite), ITEM_FRAME);
        });
        crate::render::fonts::keep_inside(r.0, r.1, r.2, r.3);
        let owned = entry.count().get();
        if item.kind_number() == KIND_AMMO || owned > 1 {
            let colour = number_colour();
            crate::game::items::item_badges::draw_count(r.2 - COUNT_DX, r.1 + COUNT_DY, owned.to_string().as_bytes(), colour);
        }
        draw_charges(item, r);
        if let Some(hero) = ACTIVE_HERO.get() {
            draw_ammo(item, hero, r);
        }
        crate::game::items::item_badges::draw(item, ACTIVE_HERO.get(), r.0, r.1, r.2, r.3);
        if entry.unusable().get() {
            with_rect(r.0 - 1, r.1, r.2, r.3, |rect| draw_portrait(Some(rect), PANEL_SPRITES.get(), UNUSABLE_MARK));
        }
    }
    Flow::Done(())
}

#[cfg(test)]
mod tests {
    use super::{AREA_LEFT, CORNER_END, Layout, MAX_COLS, PITCH, columns, last_first, rows, source};

    #[test]
    fn columns_and_rows_follow_the_entries() {
        // One column at least, three at most, and no more rows than they need (four at least).
        let got: Vec<i32> = [0, 1, 4, 5, 9, 10, 14, 15, 99].iter().map(|&n| columns(n)).collect();
        assert_eq!(got, [1, 1, 1, 2, 2, 3, 3, 3, 3]);
        assert_eq!([3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 99].map(rows), [4, 5, 4, 4, 4, 5, 5, 4, 4, 5, 5]);
    }

    #[test]
    fn the_list_ends_in_an_empty_cell() {
        for count in 0..60 {
            let (cols, slots) = (columns(count), columns(count) * rows(count));
            let first = last_first(count, slots, cols);
            // An empty cell at the end, and never more than a row of them scrolled to.
            assert!(first + slots > count, "{count}");
            assert!(first == 0 || first + slots - count <= cols, "{count}");
        }
        assert_eq!([14, 15, 17, 18, 34].map(|n| last_first(n, 15, 3)), [0, 3, 3, 6, 21]);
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

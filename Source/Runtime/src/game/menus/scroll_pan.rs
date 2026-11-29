//! scroll_pan.rs: two fingers on the trackpad (or a mouse wheel) move the game's scrolling lists,
//! the list under the pointer following the fingers as on the Mac.
//!
//! **The original** reads no scrolling: its window procedure copies only the messages up to
//! 0x209 into its input queue, and WM_MOUSEWHEEL is 0x20a. Its lists move with their scroll bars
//! (`scroll_widget_update` `f_004aea50`: a click on the track moves a step, the handle drags, the
//! arrow keys move the handle) or, in the menu screen's load and save lists, with the up and down
//! keys and by resting the mouse on the selected first or last row shown.
//!
//! **Here** the window's scrolling (window.rs: the trackpad in the game's pixels, a wheel in
//! lines) waits in `Input::scroll`. At the start of each tick (`screen_update` `f_00406040`) it
//! becomes the tick's, and what the last tick left is dropped, so scrolling where there is no
//! list never moves one later. A list takes it when the mouse is over it and moves a row each
//! time the fingers have gone a row's height (a wheel line: a row); the part of a row left over
//! carries on, and is dropped at either end of the list, after a pause, or when another list
//! takes over. The lists:
//! - scroll bar widgets (the hook on `scroll_widget_update`, after the game's own): the
//!   inventory's bag (an entry per cell height: the cells run down one column and on into the
//!   next), the weapon skills popup (a weapon per row), the battle summary (a hero per row; it
//!   covers the screen, so anywhere) and the item list (a column per row height, moving up and
//!   down or sideways: its grid runs on to the right, item_list.rs);
//! - the current menu (the hook on `main_menu_update`, before the game's): its first row shown.
//!   When that leaves the selected row out of sight, the selection moves to the nearest row shown
//!   but stays off the first and last ones: the game's tick scrolls on by itself while the
//!   selected row at either edge is the one under the mouse (a timer: a row every 7 ticks), which
//!   would undo the move. At the list's own ends it doesn't, so those rows may be selected.

use crate::platform::input::Scroll;
use bridge::Flow;
use bridge::battle::BATTLE_SUMMARY;
use bridge::input::{MOUSE_X, MOUSE_Y};
use bridge::inventory::{BAG_CELL_COUNT, BAG_CELLS, INVENTORY_SCROLL};
use bridge::menu::{CURRENT_MENU, MENU_ROW_PITCH, Menu};
use bridge::panel::{ITEM_LIST, ScrollWidget, WEAPON_SKILL_ROW_COUNT, WEAPON_SKILL_ROWS, WEAPON_SKILLS, scroll_widget_set, scroll_widget_update};
use bridge::sprites::Rect;
use std::cell::Cell;

/// How far apart the rows are: the bag's cells (70 x 46), the weapon skills popup's weapons and
/// the battle summary's heroes.
const BAG_PITCH: f32 = 46.0;
const WEAPON_PITCH: f32 = 69.0;
const SUMMARY_PITCH: f32 = 102.0;
/// Ticks without scrolling after which the part of a row left over is dropped (half a second).
const PAUSE_TICKS: u32 = 15;

/// The list that took the scrolling last.
#[derive(Clone, Copy, PartialEq)]
enum List {
    Bag,
    Weapons,
    Summary,
    Items,
    Menu(Menu),
}

impl std::fmt::Debug for List {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(match self {
            List::Bag => "bag",
            List::Weapons => "weapon skills",
            List::Summary => "battle summary",
            List::Items => "item list",
            List::Menu(_) => "menu",
        })
    }
}

#[derive(Clone, Copy, Default)]
struct Pan {
    /// This tick's scrolling, until a list takes it.
    scroll: Scroll,
    /// The list that took it last, and the part of a row it left over (pixels, toward the start).
    list: Option<List>,
    rest: f32,
    /// Ticks since scrolling last came.
    idle: u32,
}

thread_local! {
    static PAN: Cell<Pan> = Cell::new(Pan::default());
}

/// Entry hook on `screen_update`: the scrolling since the last tick becomes this tick's.
pub fn tick() {
    let scroll = std::mem::take(&mut crate::state().user32.input.scroll);
    if !crate::state().trackpad_scrolling {
        return;
    }
    let mut pan = PAN.get();
    pan.idle = if scroll == Scroll::default() { pan.idle.saturating_add(1) } else { 0 };
    if pan.idle > PAUSE_TICKS {
        pan.rest = 0.0;
    }
    pan.scroll = scroll;
    PAN.set(pan);
}

/// Whole rows in `total` pixels for rows `pitch` apart, to the nearest, and what is left over.
fn split(total: f32, pitch: f32) -> (i32, f32) {
    let rows = (total / pitch).round();
    (rows as i32, total - rows * pitch)
}

/// Takes this tick's scrolling for `list` (rows `pitch` apart; `along` reads the axes it moves
/// on): the rows it moves toward its start (negative: toward its end).
fn take_rows(list: List, pitch: f32, along: fn(&Scroll, f32) -> f32) -> i32 {
    let mut pan = PAN.get();
    let moved = along(&pan.scroll, pitch);
    pan.scroll = Scroll::default();
    if pan.list != Some(list) {
        pan.list = Some(list);
        pan.rest = 0.0;
    }
    let (rows, rest) = split(pan.rest + moved, pitch);
    pan.rest = rest;
    PAN.set(pan);
    rows
}

/// The list reached an end: nothing carries on.
fn stop() {
    PAN.with(|p| p.set(Pan { rest: 0.0, ..p.get() }));
}

/// A rectangle on the screen: left, top, right, bottom (exclusive).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Area(i32, i32, i32, i32);

impl Area {
    fn of(r: Rect, dx: i32, dy: i32) -> Area {
        Area(r.left().get() + dx, r.top().get() + dy, r.right().get() + dx, r.bottom().get() + dy)
    }
    fn union(self, o: Area) -> Area {
        Area(self.0.min(o.0), self.1.min(o.1), self.2.max(o.2), self.3.max(o.3))
    }
    fn contains(self, x: i32, y: i32) -> bool {
        (self.0..self.2).contains(&x) && (self.1..self.3).contains(&y)
    }
}

/// A scroll bar's track and handle.
fn bar(w: ScrollWidget) -> Area {
    let (x, y) = (w.x().get(), w.y().get());
    Area(x, y, x + w.width().get().max(w.handle_width().get()), y + w.track().get() + w.handle_height().get())
}

/// Which list a scroll bar belongs to, where that list is (None: anywhere), and how far apart its
/// rows are; None for a scroll bar of no list we know.
fn list_of(w: ScrollWidget) -> Option<(List, Option<Area>, f32)> {
    if w == INVENTORY_SCROLL {
        let cells = (1..BAG_CELL_COUNT).fold(Area::of(BAG_CELLS.rect(0), 0, 0), |a, i| a.union(Area::of(BAG_CELLS.rect(i), 0, 0)));
        Some((List::Bag, Some(cells.union(bar(w))), BAG_PITCH))
    } else if w == WEAPON_SKILLS.scroll() {
        let (dx, dy) = (WEAPON_SKILLS.x().get() as i32, WEAPON_SKILLS.y().get() as i32);
        let rows = (1..WEAPON_SKILL_ROW_COUNT)
            .fold(Area::of(WEAPON_SKILL_ROWS.rect(0), dx, dy), |a, i| a.union(Area::of(WEAPON_SKILL_ROWS.rect(i), dx, dy)));
        Some((List::Weapons, Some(rows.union(bar(w))), WEAPON_PITCH))
    } else if w == BATTLE_SUMMARY.scroll() {
        Some((List::Summary, None, SUMMARY_PITCH))
    } else if w == ITEM_LIST.scroll() {
        let (left, top, right, bottom) = crate::game::items::item_list::area(ITEM_LIST);
        Some((List::Items, Some(Area(left, top, right, bottom)), crate::game::items::item_list::ROW_PITCH as f32))
    } else {
        None
    }
}

/// Hook on `scroll_widget_update`: the game's update, then this tick's scrolling if the mouse is
/// over the widget's list.
pub fn widget_update(w: ScrollWidget) -> Flow<bool> {
    let acted = scroll_widget_update::original(w);
    Flow::Done(pan_widget(w) || acted)
}

fn pan_widget(w: ScrollWidget) -> bool {
    let Some((list, area, pitch)) = list_of(w) else { return false };
    if area.is_some_and(|a| !a.contains(MOUSE_X.get(), MOUSE_Y.get())) {
        return false;
    }
    let along = if list == List::Items { Scroll::both } else { Scroll::vertical };
    let rows = take_rows(list, pitch, along);
    if rows == 0 {
        return false;
    }
    let before = w.position().get();
    let wanted = before - rows * w.step().get().max(1);
    scroll_widget_set(w, wanted); // clamps to the range and moves the handle
    let now = w.position().get();
    if now != wanted {
        stop();
    }
    if crate::state().trace {
        eprintln!("gorky17: scroll pan: {list:?} {rows:+} rows, position {before} -> {now} (of 0-{})", w.max().get());
    }
    now != before
}

/// Before the menu screen's tick (the hook on `main_menu_update`): this tick's scrolling moves the
/// current menu's rows.
pub fn menu_update() {
    let Some(menu) = CURRENT_MENU.get() else { return };
    let (count, shown) = (menu.count().get(), menu.shown().get());
    let last_first = (count - shown).max(0);
    if last_first == 0 || shown < 1 {
        return;
    }
    let pitch = MENU_ROW_PITCH.get().max(1) as f32;
    let rows = take_rows(List::Menu(menu), pitch, Scroll::vertical);
    if rows == 0 {
        return;
    }
    let wanted = menu.first_shown().get() - rows;
    let first = wanted.clamp(0, last_first);
    if first != wanted {
        stop();
    }
    menu.first_shown().set(first);
    keep_selection_shown(menu, first, shown, count);
    if crate::state().trace {
        eprintln!("gorky17: scroll pan: menu {rows:+} rows, first row shown {first} (of 0-{last_first}), selected {}", menu.selected().get());
    }
}

/// The rows the selection may move to with `first` the first of `shown` rows shown out of
/// `count`: those shown, less the first and last unless they are the list's own ends (or fewer
/// than three are shown).
fn selection_range(first: i32, shown: i32, count: i32) -> (i32, i32) {
    let last = (first + shown - 1).min(count - 1);
    let lo = if first > 0 { first + 1 } else { first };
    let hi = if last < count - 1 { last - 1 } else { last };
    if lo <= hi { (lo, hi) } else { (first, last) }
}

/// Moves the selection into the rows it may take after a scroll (`selection_range`): to the
/// nearest selectable one, from the side it left by. A selection already there stays.
fn keep_selection_shown(menu: Menu, first: i32, shown: i32, count: i32) {
    let selected = menu.selected().get();
    let (lo, hi) = selection_range(first, shown, count);
    if (lo..=hi).contains(&selected) {
        return;
    }
    let Some(items) = menu.items().get() else { return };
    let selectable = |row: i32| items.item(row as u32).get().is_some_and(|item| item.selectable().get());
    let found = if selected < lo { (lo..=hi).find(|&r| selectable(r)) } else { (lo..=hi).rev().find(|&r| selectable(r)) };
    if let Some(row) = found {
        menu.selected().set(row); // the game's tick tells the items (f_00415a50) as it starts
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_to_the_nearest() {
        assert_eq!(split(0.0, 46.0), (0, 0.0));
        assert_eq!(split(22.0, 46.0), (0, 22.0));
        assert_eq!(split(24.0, 46.0), (1, -22.0));
        assert_eq!(split(-100.0, 46.0), (-2, -8.0));
    }

    #[test]
    fn selection_stays_off_the_scrolling_edges() {
        // Rows 3-8 of 20 shown: not 3 or 8, where resting the mouse scrolls on.
        assert_eq!(selection_range(3, 6, 20), (4, 7));
        // At the list's ends the edge rows may be selected.
        assert_eq!(selection_range(0, 6, 20), (0, 4));
        assert_eq!(selection_range(14, 6, 20), (15, 19));
        // Two rows shown: both.
        assert_eq!(selection_range(5, 2, 20), (5, 6));
    }

    #[test]
    fn areas() {
        let a = Area(10, 20, 30, 40).union(Area(0, 25, 15, 50));
        assert_eq!(a, Area(0, 20, 30, 50));
        assert!(a.contains(0, 20) && !a.contains(30, 20) && !a.contains(5, 50));
    }
}

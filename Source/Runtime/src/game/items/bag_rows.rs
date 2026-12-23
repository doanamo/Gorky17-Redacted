//! bag_rows.rs: the inventory's bag lays its entries out row by row and scrolls a row at a time,
//! so the items shown keep their cells while the bag moves under them.
//!
//! **The original:** the bag shows `BAG_CELL_COUNT` (16) entries from its scroll bar's position on
//! (`scroll_widget_position` `f_004ae970`, read by the bag's drawing and by the click on a cell),
//! entry `position + k` in cell rectangle `k` of `BAG_CELLS`. The rectangles run down the left
//! column and on into the right one, and a step of the scroll bar is one entry, so each step
//! moves every item one cell: down the column, and from the top of the right column to the
//! bottom of the left. The range (count − 16 entries) is set only when the screen opens
//! (`f_0042dc10`), not when a tab or a drop changes the count.
//!
//! **Here** the rectangles are put in row order once at startup (entry `k` in row `k / 2`,
//! column `k % 2`), and the bag's scroll bar counts rows: at each tick of the bag (before the
//! game's `scroll_widget_update`) its range becomes the rows that don't fit, of the bag's current
//! entries and an empty cell after them (scrolled to its end, the bag shows that nothing follows,
//! as the item list does, item_list.rs), and the bag's position as the game reads it is the row's first entry. The bar's
//! handle, track clicks, arrow keys and trackpad scrolling (scroll_pan.rs) all move whole rows.
//! `--no-bag-rows` turns it off.

use bridge::inventory::{BAG_CELL_COUNT, BAG_CELLS, INVENTORY_BAG_COUNT, INVENTORY_SCROLL};
use bridge::panel::{ScrollWidget, scroll_widget_set};

/// The bag's columns.
const COLUMNS: i32 = 2;
/// The bag's rows (8).
const ROWS: i32 = BAG_CELL_COUNT as i32 / COLUMNS;

/// The original cell (down the left column, then the right) that shows entry `k` in row order.
fn original_cell(k: u32) -> u32 {
    (k % COLUMNS as u32) * ROWS as u32 + k / COLUMNS as u32
}

/// The rows the scroll bar moves through for `count` entries: those of the entries and the empty
/// cell after them that don't fit the bag.
fn scroll_rows(count: i32) -> i32 {
    ((count + 1 - BAG_CELL_COUNT as i32).max(0) + COLUMNS - 1) / COLUMNS
}

/// At startup: the bag's cell rectangles in row order.
pub fn arrange() {
    let rects: Vec<[i32; 4]> = (0..BAG_CELL_COUNT)
        .map(|i| {
            let r = BAG_CELLS.rect(i);
            [r.left().get(), r.top().get(), r.right().get(), r.bottom().get()]
        })
        .collect();
    for k in 0..BAG_CELL_COUNT {
        let [left, top, right, bottom] = rects[original_cell(k) as usize];
        let r = BAG_CELLS.rect(k);
        r.left().set(left);
        r.top().set(top);
        r.right().set(right);
        r.bottom().set(bottom);
    }
}

/// Runs `draw` with the bag as the game lays it out (the rectangles down the left column, then
/// the right; the scroll bar counting entries from the row's first), then puts back the rows
/// (a scroll `draw` made kept): for the original's look, its drawing and, in the window, its
/// tick.
pub fn as_original(draw: impl FnOnce()) {
    let s = crate::state();
    if !s.bag_rows {
        return draw();
    }
    let rect = |k: u32| {
        let r = BAG_CELLS.rect(k);
        [r.left(), r.top(), r.right(), r.bottom()]
    };
    let rows: Vec<[i32; 4]> = (0..BAG_CELL_COUNT).map(|k| rect(k).map(|v| v.get())).collect();
    for k in 0..BAG_CELL_COUNT {
        rect(original_cell(k)).iter().zip(rows[k as usize]).for_each(|(v, value)| v.set(value));
    }
    let w = INVENTORY_SCROLL;
    let fields = [w.max(), w.position(), w.handle()];
    let kept = fields.map(|f| f.get());
    let first = first_entry();
    w.max().set((INVENTORY_BAG_COUNT.get() - BAG_CELL_COUNT as i32).max(0));
    scroll_widget_set(w, first);
    let set = w.position().get();
    s.bag_rows = false;
    draw();
    crate::state().bag_rows = true;
    // A scroll the tick made (in entries) is kept, in rows.
    let now = w.position().get();
    for (f, k) in fields.iter().zip(kept) {
        f.set(k);
    }
    if now != set {
        scroll_widget_set(w, now / COLUMNS);
    }
    for k in 0..BAG_CELL_COUNT {
        rect(k).iter().zip(rows[k as usize]).for_each(|(v, value)| v.set(value));
    }
}

/// Before the game's update of a scroll bar: the bag's range in rows of its current entries
/// (the position kept within it).
pub fn before_update(w: ScrollWidget) {
    if w != INVENTORY_SCROLL || !crate::state().bag_rows {
        return;
    }
    let max = scroll_rows(INVENTORY_BAG_COUNT.get());
    if w.max().get() != max {
        w.max().set(max);
        scroll_widget_set(w, w.position().get()); // clamps the position and moves the handle
    }
}

/// The first bag entry shown: the scroll bar's row, in entries.
pub fn first_entry() -> i32 {
    let position = INVENTORY_SCROLL.position().get();
    if crate::state().bag_rows { position * COLUMNS } else { position }
}

/// Hook on `scroll_widget_position`: the bag's first entry shown, other scroll bars' own position.
pub fn position(w: ScrollWidget) -> i32 {
    if w == INVENTORY_SCROLL { first_entry() } else { w.position().get() }
}

#[cfg(test)]
mod tests {
    use super::{original_cell, scroll_rows};

    #[test]
    fn entries_fill_rows() {
        // Row 0: the two columns' top cells, row 1: their second, ...
        let cells: Vec<u32> = (0..16).map(original_cell).collect();
        assert_eq!(cells, [0, 8, 1, 9, 2, 10, 3, 11, 4, 12, 5, 13, 6, 14, 7, 15]);
    }

    #[test]
    fn rows_that_do_not_fit() {
        assert_eq!(scroll_rows(0), 0);
        assert_eq!(scroll_rows(15), 0);
        assert_eq!(scroll_rows(16), 1);
        assert_eq!(scroll_rows(17), 1);
        assert_eq!(scroll_rows(18), 2);
    }
}

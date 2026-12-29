//! count_dialog.rs: the dialog asking how many of a stack to give another hero shows the transfer
//! (the giving hero, an arrow, the item, an arrow, the receiving hero, and on each hero's portrait
//! how many they have after it, if any) and has a slider between - and +, under the count.
//!
//! **The original** (`count_dialog_update` `f_004b3110`, `count_dialog_draw` `f_004b3330`): the
//! sprite set `giveman.spr` (frame 0: the 147x168 panel; frames 1 to 4: -, +, Accept and Cancel
//! pressed) at 260, 140, with the item's picture, name and number, the count (from 1; 0 to all)
//! between - and +, Accept and Cancel. The inventory screen opens it when a stack is dropped on
//! another hero's portrait; out of the inventory it is a mode of its own, over the location and
//! the battle panel. A button acts when the mouse is let go over the one it went down on.
//!
//! **Here** both functions are replaced, doing what the original does with the same four buttons.
//! The slider runs from 0 to all: a press on its handle takes hold of it, one beside it brings it
//! there, and it follows the mouse until the button is let go. The panel is made from frame 0's own
//! pixels (`columns`, `rows`), the bronze stretched back and forth (`stretch`), so nothing shows a
//! seam, and its boxes' dark insides are pieces of the inventory screen's background (`INSIDES`).
//! The slider's handle is the scroll bars' turned sideways (`handle`); the arrows look as the
//! sprite's own - and + (`arrow`). The dialog is in the middle of the screen, also of a wide frame.
//!
//! `--no-new-item-transfer` turns it off; the original's looks keep the original dialog.

use crate::game::items::{item_badges, item_list};
use crate::platform::mac::cursor::{Frame, guest_frame};
use crate::render::pictures::draw_made;
use crate::state;
use bridge::battle::PANEL_SHOWN;
use bridge::canvas::{draw_text_centred, get_string, sprite_font_draw_centred};
use bridge::heroes::{Hero, PORTRAIT_NORMAL};
use bridge::input::{KEY_ESCAPE, LEFT_BUTTON, MOUSE_X, MOUSE_Y, RIGHT_BUTTON, key_pressed, mouse_button_clicked, mouse_button_held, mouse_button_pressed};
use bridge::interface::{MOUSE_SPRITES, TOOLTIP_TEXT};
use bridge::inventory::{CountDialog, count_dialog_close, item_count_transfer};
use bridge::panel::battle_panel_draw;
use bridge::sound::{INTERFACE_SOUND_PLACE, INVENTORY_BUTTON_SOUND, INVENTORY_SELECT_SOUND, sound_slot_play};
use bridge::sprites::{SpriteSet, draw_sprite_centred, draw_sprite_frame};
use bridge::{Flow, with_game_str};
use std::sync::atomic::{AtomicI32, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

/// What `count_dialog_update` answers when the dialog has closed.
const CLOSED: u32 = 2;

/// The panel's width and its top row on the screen.
const WIDTH: usize = 233;
const TOP: i32 = 137;
/// Frame 0's size.
const SOURCE: (usize, usize) = (147, 168);

/// The dialog's buttons, as `BUTTONS` lists them; the first four keep the original's numbers.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Button {
    Less,
    More,
    Accept,
    Cancel,
}
use Button::*;

/// Each button's place on the panel (left, top, right, bottom, inclusive: - and + taller
/// than the original's, Accept and Cancel wider) and the frame of its pressed look.
const BUTTONS: [(Button, [i32; 4], u32); 4] = [
    (Less, [10, 81, 41, 122], 1),
    (More, [188, 81, 219, 122], 2),
    (Accept, [15, 139, 115, 160], 3),
    (Cancel, [117, 139, 217, 160], 4),
];

/// Where the heroes' portraits, the item's picture and the arrows between them have their middle,
/// and the item's name its middle and top.
const GIVER: (i32, i32) = (39, 41);
const RECEIVER: (i32, i32) = (194, 41);
const PICTURE: (i32, i32) = (116, 40);
const ARROWS: [(i32, i32); 2] = [(71, 40), (161, 40)];
const NAME: (i32, i32) = (116, 57);
/// The count's middle and last row.
const COUNT: (i32, i32) = (116, 105);
/// A wide button's text: its middle from the button's left, its top from the button's top.
const LABEL: (i32, i32) = (51, 6);
/// The slider: its picture's left and top, where its handle's middle is at 0 and at all, and where
/// a press takes hold of it (left, top, right, bottom, inclusive).
const SLIDER_PLACE: (i32, i32) = (56, 111);
const SLIDER_LEFT: i32 = 69;
const SLIDER_RIGHT: i32 = 165;
const SLIDER_AREA: [i32; 4] = [54, 107, 181, 124];
/// The slider's number among the buttons (`CountDialog::pressed`), after `BUTTONS`.
const SLIDER: usize = BUTTONS.len();
/// The fonts of the name, and of the labels, and the sprite font of the count.
const NAME_FONT: u32 = 2;
const LABEL_FONT: u32 = 3;
const COUNT_FONT: u32 = 1;
/// The frame of an item's sprite set the dialog shows.
const ITEM_FRAME: u32 = 1;
/// The game's texts "Accept" and "Cancel".
const ACCEPT_TEXT: u32 = 0x200;
const CANCEL_TEXT: u32 = 5;

/// The count after `button`, of `owned`.
fn counted(button: Button, count: i32, owned: i32) -> i32 {
    match button {
        Less => (count - 1).max(0),
        More => (count + 1).min(owned.max(count)),
        Accept | Cancel => count,
    }
}

/// The panel's left and top on the screen: in the middle of the inventory's 640 pixels, or of the
/// location's frame.
fn place(this: CountDialog) -> (i32, i32) {
    let extra = if this.from_inventory().get() { 0 } else { crate::game::widescreen::frame_extra() as i32 };
    ((640 + extra - WIDTH as i32) / 2, TOP)
}

/// The number of the button at x, y of the panel, or the slider's.
fn button_at(x: i32, y: i32) -> Option<usize> {
    BUTTONS.iter().map(|b| b.1).chain([SLIDER_AREA]).position(|r| (r[0]..=r[2]).contains(&x) && (r[1]..=r[3]).contains(&y))
}

/// Where the slider's handle has its middle for `count` of `owned`.
fn handle_x(count: i32, owned: i32) -> i32 {
    let owned = owned.max(1);
    SLIDER_LEFT + ((SLIDER_RIGHT - SLIDER_LEFT) * count.clamp(0, owned) + owned / 2) / owned
}

/// The count nearest to a handle with its middle at `x`.
fn count_at(x: i32, owned: i32) -> i32 {
    let length = SLIDER_RIGHT - SLIDER_LEFT;
    ((x.clamp(SLIDER_LEFT, SLIDER_RIGHT) - SLIDER_LEFT) * owned.max(0) + length / 2) / length
}

/// How far right of the handle's middle the mouse took hold of it.
static GRAB: AtomicI32 = AtomicI32::new(0);

/// Hook on `count_dialog_update`: the original's, with the buttons here.
pub fn update(this: CountDialog) -> Flow<u32> {
    if !state().new_item_transfer || crate::render::original_look::live() {
        return Flow::RunOriginal;
    }
    let play = |sound| sound_slot_play(sound, INTERFACE_SOUND_PLACE, 1.0);
    if key_pressed(KEY_ESCAPE) != 0 || mouse_button_pressed(RIGHT_BUTTON) != 0 {
        play(INVENTORY_BUTTON_SOUND);
        count_dialog_close(this);
        return Flow::Done(CLOSED);
    }
    TOOLTIP_TEXT.clear();
    let (left, top) = place(this);
    let hovered = button_at(MOUSE_X.get() - left, MOUSE_Y.get() - top);
    let number = hovered.map_or(-1, |i| i as i32);
    this.hovered().set(number);
    let x = MOUSE_X.get() - left;
    if (mouse_button_pressed(LEFT_BUTTON) != 0 || mouse_button_clicked(LEFT_BUTTON) != 0) && this.pressed().get() < 0 {
        this.pressed().set(number);
        if hovered == Some(SLIDER) {
            let off = x - handle_x(this.count().get(), this.owned().get());
            GRAB.store(if off.abs() <= HANDLE.0 as i32 / 2 { off } else { 0 }, Relaxed);
            play(INVENTORY_SELECT_SOUND);
        }
    }
    if mouse_button_held(LEFT_BUTTON) != 0 {
        if this.pressed().get() == SLIDER as i32 {
            let (from, owned) = (this.count().get(), this.owned().get());
            let count = count_at(x - GRAB.load(Relaxed), owned);
            if count != from {
                this.count().set(count);
                if state().trace_game {
                    eprintln!("gorky17: count dialog: slider: {from} -> {count} of {owned}");
                }
            }
        }
        return Flow::Done(0);
    }
    let pressed = this.pressed().get();
    this.pressed().set(-1);
    let Some(&(button, ..)) = hovered.filter(|_| pressed == number).and_then(|i| BUTTONS.get(i)) else { return Flow::Done(0) };
    let (count, owned) = (this.count().get(), this.owned().get());
    if state().trace_game {
        eprintln!("gorky17: count dialog: {button:?}: {count} -> {} of {owned}", counted(button, count, owned));
    }
    match button {
        Accept => {
            play(INVENTORY_BUTTON_SOUND);
            item_count_transfer(this);
            Flow::Done(CLOSED)
        }
        Cancel => {
            play(INVENTORY_BUTTON_SOUND);
            count_dialog_close(this);
            Flow::Done(CLOSED)
        }
        _ => {
            this.count().set(counted(button, count, owned));
            play(INVENTORY_SELECT_SOUND);
            Flow::Done(0)
        }
    }
}

/// Hook on `count_dialog_draw`: the original's, on the panel here.
pub fn draw(this: CountDialog) -> Flow {
    if !state().new_item_transfer || crate::render::original_look::drawing() {
        return Flow::RunOriginal;
    }
    let Some(art) = this.sprites().get().and_then(art) else { return Flow::RunOriginal };
    let Some(item) = this.item().get() else { return Flow::RunOriginal };
    if !this.from_inventory().get() && PANEL_SHOWN.get() {
        battle_panel_draw();
    }
    let (left, top) = place(this);
    draw_made(&art.panel, left, top);
    let pressed = this.pressed().get();
    if pressed == this.hovered().get()
        && let Some((_, r, _)) = BUTTONS.get(pressed as usize)
    {
        draw_made(&art.pressed[pressed as usize], left + r[0], top + r[1]);
    }
    // The transfer: what the giver keeps and what the receiver has then.
    let (count, owned) = (this.count().get(), this.owned().get());
    let hero = |hero: Hero, at: (i32, i32), has: i32| {
        draw_sprite_centred(left + at.0, top + at.1, hero.portrait().get(), PORTRAIT_NORMAL);
        item_badges::draw_hero_count(left + at.0, top + at.1, has);
    };
    if let Some(giver) = this.giver().get() {
        hero(giver, GIVER, owned - count);
    }
    if let Some(receiver) = this.receiver().get() {
        hero(receiver, RECEIVER, item_badges::owned(item, receiver) + count);
    }
    draw_sprite_centred(left + PICTURE.0, top + PICTURE.1, item.sprite().get(), ITEM_FRAME);
    for (x, y) in ARROWS {
        draw_made(&art.arrow, left + x - art.arrow.width as i32 / 2, top + y - art.arrow.height as i32 / 2);
    }
    draw_text_centred(NAME_FONT, left + NAME.0, top + NAME.1, get_string(item.id().get()), item_list::screen_colour([0xff; 3]), true);
    with_game_str(count.to_string().as_bytes(), |text| sprite_font_draw_centred(left + COUNT.0, top + COUNT.1, text, COUNT_FONT));
    let handle = handle_x(count, owned) - SLIDER_PLACE.0 - HANDLE.0 as i32 / 2;
    draw_made(&slider(&art, handle as usize), left + SLIDER_PLACE.0, top + SLIDER_PLACE.1);
    for (button, r, _) in BUTTONS {
        let text = match button {
            Accept => ACCEPT_TEXT,
            Cancel => CANCEL_TEXT,
            Less | More => continue,
        };
        draw_text_centred(LABEL_FONT, left + r[0] + LABEL.0, top + r[1] + LABEL.1, get_string(text), item_list::number_colour(), true);
    }
    if let Some(mouse) = MOUSE_SPRITES.get() {
        draw_sprite_frame(mouse, MOUSE_X.get(), MOUSE_Y.get(), 0, None);
    }
    Flow::Done(())
}

/// The pictures made from the game's: the panel, each button's pressed look, the
/// arrow, and the slider's handle.
struct Art {
    panel: Arc<Frame>,
    pressed: Vec<Arc<Frame>>,
    arrow: Arc<Frame>,
    handle: Frame,
}

/// The pictures made last, with the frame 0 they are made from (decoded once while it is loaded).
static ART: Mutex<Option<(Arc<Frame>, Arc<Art>)>> = Mutex::new(None);

fn art(set: SpriteSet) -> Option<Arc<Art>> {
    let source = guest_frame(set, 0)?;
    let mut kept = ART.lock().unwrap();
    if let Some((from, art)) = kept.as_ref()
        && Arc::ptr_eq(from, &source)
    {
        return Some(art.clone());
    }
    let inventory = crate::game::battle::portrait::inventory_sprites()?;
    let (background, scroll) = (guest_frame(inventory, 0)?, guest_frame(inventory, SCROLL_HANDLE)?);
    let art = Arc::new(make(&source, &background, &scroll, |frame| guest_frame(set, frame))?);
    *kept = Some((source, art.clone()));
    Some(art)
}

/// Makes the pictures (`background`: the inventory screen's; `scroll`: the scroll bars' handle);
/// None when the frames are not the size they are known to have.
fn make(source: &Frame, background: &Frame, scroll: &Frame, frame: impl Fn(u32) -> Option<Arc<Frame>>) -> Option<Art> {
    if (source.width, source.height) != SOURCE || (scroll.width, scroll.height) != (15, 29) || (background.width, background.height) != (640, 480) {
        return None;
    }
    let mut pressed = Vec::new();
    for (button, _, number) in BUTTONS {
        let f = frame(number)?;
        pressed.push(match button {
            Accept | Cancel if (f.width, f.height) == (58, 22) => {
                let columns: Vec<usize> = (0..6).chain(stretch(6, 52, 89)).chain(52..58).collect();
                Arc::new(picked(&f, &vec![columns; f.height], 0..f.height))
            }
            // As tall as `rows` makes them.
            Less | More if (f.width, f.height) == (36, 40) => {
                let rows = (0..6).chain(stretch(6, 8, 5)).chain(8..32).chain(stretch(32, 33, 4)).chain(33..40);
                Arc::new(picked(&f, &vec![(0..36).collect(); 40], rows))
            }
            _ => return None,
        });
    }
    Some(Art { panel: Arc::new(panel(source, background)), pressed, arrow: Arc::new(arrow()), handle: handle(scroll) })
}

/// A picture of `f`'s rows `rows`, of each the columns `columns` lists for it.
fn picked(f: &Frame, columns: &[Vec<usize>], rows: impl Iterator<Item = usize>) -> Frame {
    let pixels: Vec<_> = rows.flat_map(|y| columns[y].iter().map(move |&x| f.pixels[y * f.width + x])).collect();
    let width = columns[0].len();
    Frame { width, height: pixels.len() / width, pixels }
}

/// The source pixels `from..to` made `len` long: to the end, back and to the end again as often as
/// needed, the last time only some of the way back, so it starts and ends as they do and never jumps.
fn stretch(from: usize, to: usize, len: usize) -> impl Iterator<Item = usize> {
    let n = to - from;
    let (extra, odd) = ((len - n) / 2, (len - n) % 2);
    let turns = (0..extra / n).map(move |_| n).chain([extra % n]);
    (from..to).chain(std::iter::repeat_n(to - 1, odd)).chain(turns.flat_map(move |back| (to - back..to).rev().chain(to - back..to)))
}

/// The panel's columns in source row `y`: down to the item's box, in the count's, and in Accept's
/// and Cancel's.
fn columns(y: usize) -> Vec<usize> {
    match y {
        0..75 => (0..20).chain(stretch(20, 95, 161)).chain(95..147).collect(),
        75..126 => (0..55).chain(stretch(55, 95, 126)).chain(95..147).collect(),
        _ => (0..20).chain(stretch(20, 68, 91)).chain(68..80).chain(stretch(80, 128, 91)).chain(128..147).collect(),
    }
}

/// The panel's rows: the count's box taller, for the slider, by rows of the -'s and +'s faces above
/// and below the signs.
fn rows() -> impl Iterator<Item = usize> {
    (0..84).chain(stretch(84, 88, 7)).chain(88..113).chain(stretch(113, 116, 6)).chain(116..SOURCE.1)
}

/// The dark insides of the item's box and the count's: their place on the panel (left, top), their
/// size, and the left and top of the piece of the inventory screen's background that fills them (its
/// description box and its bag: the same material, wide enough in one piece, where `columns` would
/// repeat the marks on frame 0's).
const INSIDES: [([usize; 2], [usize; 2], [usize; 2]); 2] = [([17, 17], [201, 50], [210, 360]), ([54, 79], [128, 46], [20, 325])];

/// The panel: frame 0 with its columns and rows as `columns` and `rows` say, and its boxes' `INSIDES`.
fn panel(source: &Frame, background: &Frame) -> Frame {
    let columns: Vec<_> = (0..SOURCE.1).map(columns).collect();
    let mut panel = picked(source, &columns, rows());
    for ([left, top], [width, height], [x, y]) in INSIDES {
        for row in 0..height {
            let (to, from) = ((top + row) * panel.width + left, (y + row) * background.width + x);
            panel.pixels[to..to + width].copy_from_slice(&background.pixels[from..from + width]);
        }
    }
    panel
}

/// The colours (565) of the sprite's own - and +: their light edge, their face and their dark edge.
const LIGHT: u16 = 0xffff;
const METAL: u16 = 0x8410;
const DARK: u16 = 0x0000;

/// The arrow's shape.
const ARROW: [&str; 13] = [
    "........#......",
    "........##.....",
    "........###....",
    "........####...",
    "#############..",
    "##############.",
    "###############",
    "##############.",
    "#############..",
    "........####...",
    "........###....",
    "........##.....",
    "........#......",
];

/// The arrow, with a light edge at the upper left and a dark one at the lower right.
fn arrow() -> Frame {
    let (width, height) = (ARROW[0].len(), ARROW.len());
    let set = |x: usize, y: usize| ARROW.get(y).is_some_and(|row| row.as_bytes().get(x) == Some(&b'#'));
    let pixel = |x: usize, y: usize| {
        let light = x == 0 || y == 0 || !set(x - 1, y) || !set(x, y - 1);
        let dark = !set(x + 1, y) || !set(x, y + 1);
        set(x, y).then_some(if dark { DARK } else if light { LIGHT } else { METAL })
    };
    let pixels = (0..height).flat_map(|y| (0..width).map(move |x| pixel(x, y))).collect();
    Frame { width, height, pixels }
}

/// The scroll bars' handle in inventory.spr: its frame, and in it the metal's rows and columns
/// (the rest is the bar's track).
const SCROLL_HANDLE: u32 = 1;
const METAL_ROWS: std::ops::Range<usize> = 2..27;
const METAL_COLUMNS: std::ops::Range<usize> = 3..12;
/// The slider's handle, with a dark line around the metal.
const HANDLE: (usize, usize) = (27, 11);

/// The slider's handle: the scroll bars' turned sideways, its rows from left to right and its
/// columns from top to bottom, so the light still comes from the upper left.
fn handle(scroll: &Frame) -> Frame {
    let pixel = |x: usize, y: usize| {
        let (row, column) = (METAL_ROWS.start + x.wrapping_sub(1), METAL_COLUMNS.start + y.wrapping_sub(1));
        if x > 0 && y > 0 && row < METAL_ROWS.end && column < METAL_COLUMNS.end { scroll.pixels[row * scroll.width + column] } else { Some(DARK) }
    };
    let pixels = (0..HANDLE.1).flat_map(|y| (0..HANDLE.0).map(move |x| pixel(x, y))).collect();
    Frame { width: HANDLE.0, height: HANDLE.1, pixels }
}

/// The slider's groove in its picture: its first row, a dark edge, then the rows filled left of the
/// handle (565, the count's colours), then a lit edge.
const GROOVE_TOP: usize = 3;
const FILLED: [u16; 3] = [0x7db8, 0x5cb4, 0x3b8f];
const GROOVE_EDGE: u16 = 0x5aca;

/// The slider drawn last and where its handle was.
static SLIDER_MADE: Mutex<Option<(usize, Arc<Frame>)>> = Mutex::new(None);

/// The slider's picture with its handle at column `at`.
fn slider(art: &Art, at: usize) -> Arc<Frame> {
    let mut made = SLIDER_MADE.lock().unwrap();
    if let Some((_, frame)) = made.as_ref().filter(|m| m.0 == at) {
        return frame.clone();
    }
    let width = (SLIDER_RIGHT - SLIDER_LEFT) as usize + HANDLE.0;
    let pixel = |x: usize, y: usize| {
        if (at..at + HANDLE.0).contains(&x) {
            return art.handle.pixels[y * HANDLE.0 + x - at];
        }
        match y.checked_sub(GROOVE_TOP)? {
            0 => Some(DARK),
            row @ 1..=3 => Some(if x < at { FILLED[row - 1] } else { DARK }),
            4 => Some(GROOVE_EDGE),
            _ => None,
        }
    };
    let pixels = (0..HANDLE.1).flat_map(|y| (0..width).map(move |x| pixel(x, y))).collect();
    let frame = Arc::new(Frame { width, height: HANDLE.1, pixels });
    *made = Some((at, frame.clone()));
    frame
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_stay_between_none_and_all() {
        assert_eq!([Less, More].map(|b| counted(b, 1, 12)), [0, 2]);
        assert_eq!([(Less, 0), (More, 12)].map(|(b, count)| counted(b, count, 12)), [0, 12]);
    }

    #[test]
    fn the_slider_gives_back_every_count() {
        for owned in 1..=SLIDER_RIGHT - SLIDER_LEFT {
            assert!((0..=owned).all(|count| count_at(handle_x(count, owned), owned) == count));
            assert_eq!([count_at(-50, owned), count_at(500, owned)], [0, owned]);
        }
    }

    #[test]
    fn the_pictures_are_made_whole() {
        assert!((0..SOURCE.1).all(|y| columns(y).len() == WIDTH && columns(y).iter().all(|&x| x < SOURCE.0)));
        let blank = |(width, height): (usize, usize)| Frame { width, height, pixels: vec![Some(1); width * height] };
        let background = blank((640, 480));
        let panel = panel(&blank(SOURCE), &background);
        assert_eq!((panel.width, panel.height, panel.pixels.len()), (WIDTH, 174, WIDTH * 174));
        let art = make(&blank(SOURCE), &background, &blank((15, 29)), |frame| Some(Arc::new(blank(if frame < 3 { (36, 40) } else { (58, 22) })))).unwrap();
        for (made, (_, r, _)) in art.pressed.iter().zip(BUTTONS) {
            assert!(made.width as i32 >= r[2] - r[0] && made.height as i32 >= r[3] - r[1] + 1);
        }
        for x in [SLIDER_LEFT, SLIDER_RIGHT] {
            let slider = slider(&art, (x - SLIDER_PLACE.0) as usize - HANDLE.0 / 2);
            assert_eq!(slider.pixels.len(), slider.width * slider.height);
        }
    }

    #[test]
    fn no_button_covers_another() {
        for (i, (_, r, _)) in BUTTONS.iter().enumerate() {
            for (x, y) in [(r[0], r[1]), (r[2], r[1]), (r[0], r[3]), (r[2], r[3])] {
                assert_eq!(button_at(x, y), Some(i));
            }
        }
    }
}

//! count_dialog.rs: the dialog asking how many of a stack to give another hero shows the transfer
//! (the giving hero, an arrow, the item, an arrow, the receiving hero, and under each how many: the
//! outer two what each hero has after it) and has a slider between - and +.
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
//! pixels (`columns`, `rows`), the areas without a pattern stretched back and forth (`stretch`), so
//! nothing shows a seam; the slider's handle from the scroll bars' (`handle`), its track as the
//! hero's stat bars look (`slider`); the arrows as the sprite's own - and + (`arrow`). The dialog is
//! in the middle of the screen, also of a wide frame.
//!
//! `--no-give-slider` turns it off; the original's looks keep the original dialog.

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
const TOP: i32 = 125;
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

/// Each button's place on the panel (left, top, right, bottom, inclusive: as large as the
/// original's, Accept and Cancel wider) and the frame of its pressed look.
const BUTTONS: [(Button, [i32; 4], u32); 4] = [
    (Less, [10, 111, 41, 146], 1),
    (More, [188, 111, 219, 146], 2),
    (Accept, [15, 163, 115, 184], 3),
    (Cancel, [117, 163, 217, 184], 4),
];

/// Where the heroes' portraits, the item's picture and the arrows between them have their middle,
/// and the item's name its middle and top.
const GIVER: (i32, i32) = (39, 41);
const RECEIVER: (i32, i32) = (194, 41);
const PICTURE: (i32, i32) = (116, 36);
const ARROWS: [(i32, i32); 2] = [(71, 36), (161, 36)];
const NAME: (i32, i32) = (116, 57);
/// The last row of the numbers under them.
const NUMBERS: i32 = 93;
/// A wide button's text: its middle from the button's left, its top from the button's top.
const LABEL: (i32, i32) = (51, 6);
/// The slider: its picture's left and top, where its handle's middle is at 0 and at all, and where
/// a press takes hold of it (left, top, right, bottom, inclusive).
const SLIDER_PLACE: (i32, i32) = (58, 115);
const SLIDER_LEFT: i32 = 66;
const SLIDER_RIGHT: i32 = 170;
const SLIDER_AREA: [i32; 4] = [55, 110, 180, 146];
/// The slider's number among the buttons (`CountDialog::pressed`), after `BUTTONS`.
const SLIDER: usize = BUTTONS.len();
/// The fonts of the name and the labels, and the sprite font of the numbers.
const NAME_FONT: u32 = 2;
const LABEL_FONT: u32 = 3;
const NUMBER_FONT: u32 = 1;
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
    if !state().give_slider || crate::render::original_look::live() {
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
            GRAB.store(if off.abs() <= HANDLE_WIDTH as i32 / 2 { off } else { 0 }, Relaxed);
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
    if !state().give_slider || crate::render::original_look::drawing() {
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
    // The transfer: what the giver keeps, what goes over and what the receiver has then.
    let (count, owned) = (this.count().get(), this.owned().get());
    let number = |x: i32, number: i32| {
        with_game_str(number.to_string().as_bytes(), |text| sprite_font_draw_centred(left + x, top + NUMBERS, text, NUMBER_FONT));
    };
    let portrait = |hero: Hero, at: (i32, i32)| draw_sprite_centred(left + at.0, top + at.1, hero.portrait().get(), PORTRAIT_NORMAL);
    if let Some(giver) = this.giver().get() {
        portrait(giver, GIVER);
        number(GIVER.0, owned - count);
    }
    if let Some(receiver) = this.receiver().get() {
        portrait(receiver, RECEIVER);
        number(RECEIVER.0, item_badges::owned(item, receiver) + count);
    }
    draw_sprite_centred(left + PICTURE.0, top + PICTURE.1, item.sprite().get(), ITEM_FRAME);
    number(PICTURE.0, count);
    for (x, y) in ARROWS {
        draw_made(&art.arrow, left + x - art.arrow.width as i32 / 2, top + y - art.arrow.height as i32 / 2);
    }
    draw_text_centred(NAME_FONT, left + NAME.0, top + NAME.1, get_string(item.id().get()), item_list::screen_colour([0xff; 3]), true);
    let handle = handle_x(count, owned) - SLIDER_PLACE.0 - HANDLE_WIDTH as i32 / 2;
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

/// The pictures made from the game's: the panel, each button's pressed look, the arrow and the
/// slider's handle.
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
    let scroll = guest_frame(crate::game::battle::portrait::inventory_sprites()?, SCROLL_HANDLE)?;
    let art = Arc::new(make(&source, &scroll, |frame| guest_frame(set, frame))?);
    *kept = Some((source, art.clone()));
    Some(art)
}

/// Makes the pictures; None when the frames are not the size they are known to have.
fn make(source: &Frame, scroll: &Frame, frame: impl Fn(u32) -> Option<Arc<Frame>>) -> Option<Art> {
    if (source.width, source.height) != SOURCE || (scroll.width, scroll.height) != (15, 29) {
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
            Less | More if (f.width, f.height) == (36, 40) => f,
            _ => return None,
        });
    }
    Some(Art { panel: Arc::new(panel(source)), pressed, arrow: Arc::new(arrow()), handle: handle(scroll) })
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

/// The panel's rows: the item's box taller, for the numbers.
fn rows() -> impl Iterator<Item = usize> {
    (0..20).chain(stretch(20, 60, 70)).chain(60..SOURCE.1)
}

/// The panel: frame 0 with its columns and rows as `columns` and `rows` say.
fn panel(source: &Frame) -> Frame {
    let columns: Vec<_> = (0..SOURCE.1).map(columns).collect();
    picked(source, &columns, rows())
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

/// The scroll bars' handle in inventory.spr: its frame, and in it the metal's rows and columns,
/// the inner columns twice for the slider's wider one.
const SCROLL_HANDLE: u32 = 1;
const HANDLE_ROWS: std::ops::Range<usize> = 2..27;
const HANDLE_COLUMNS: [usize; 15] = [3, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11];
/// The slider's handle, with a dark line around it.
const HANDLE_WIDTH: usize = HANDLE_COLUMNS.len() + 2;

fn handle(scroll: &Frame) -> Frame {
    let metal = picked(scroll, &vec![HANDLE_COLUMNS.to_vec(); scroll.height], HANDLE_ROWS);
    let (width, height) = (HANDLE_WIDTH, metal.height + 2);
    let pixel = |x: usize, y: usize| {
        let inside = (1..width - 1).contains(&x) && (1..height - 1).contains(&y);
        if inside { metal.pixels[(y - 1) * metal.width + x - 1] } else { Some(DARK) }
    };
    let pixels = (0..height).flat_map(|y| (0..width).map(move |x| pixel(x, y))).collect();
    Frame { width, height, pixels }
}

/// The slider's track: its width and rows in the slider's picture, dark lines around it, and the
/// width of its bars, a dark line after each, as the hero's stat bars have them.
const TRACK_WIDTH: usize = 121;
const TRACK_ROWS: std::ops::Range<usize> = 7..20;
const BAR: usize = 5;
/// The bars' colours: from the first over the middle to the last left of the handle, and those
/// right of it by their column.
const FULL_BARS: [[f32; 3]; 3] = [[41.0, 101.0, 98.0], [123.0, 161.0, 164.0], [238.0, 242.0, 246.0]];
const EMPTY_BARS: [u16; 4] = [0x2944, 0x41e6, 0x41e6, 0x5269];

/// The slider drawn last and where its handle was.
static SLIDER_MADE: Mutex<Option<(usize, Arc<Frame>)>> = Mutex::new(None);

/// The slider's picture with its handle at column `at`.
fn slider(art: &Art, at: usize) -> Arc<Frame> {
    let mut made = SLIDER_MADE.lock().unwrap();
    if let Some((_, frame)) = made.as_ref().filter(|m| m.0 == at) {
        return frame.clone();
    }
    let handle = &art.handle;
    let pixel = |x: usize, y: usize| {
        if (at..at + handle.width).contains(&x) {
            return handle.pixels[y * handle.width + x - at];
        }
        if !TRACK_ROWS.contains(&y) {
            return None;
        }
        let edge = x == 0 || y == TRACK_ROWS.start || y == TRACK_ROWS.end - 1;
        let column = x.wrapping_sub(1) % BAR;
        Some(if edge || column == BAR - 1 {
            DARK
        } else if x < at {
            full_bar((x - 1) / BAR * BAR)
        } else {
            EMPTY_BARS[column]
        })
    };
    let pixels = (0..handle.height).flat_map(|y| (0..TRACK_WIDTH).map(move |x| pixel(x, y))).collect();
    let frame = Arc::new(Frame { width: TRACK_WIDTH, height: handle.height, pixels });
    *made = Some((at, frame.clone()));
    frame
}

/// The colour of the filled bar that starts at column `x` of the track.
fn full_bar(x: usize) -> u16 {
    let along = 2.0 * x as f32 / TRACK_WIDTH as f32;
    let (from, share) = (along as usize, along.fract());
    let [r, g, b] = std::array::from_fn(|i| (FULL_BARS[from][i] + (FULL_BARS[from + 1][i] - FULL_BARS[from][i]) * share) as u16);
    (r >> 3) << 11 | (g >> 2) << 5 | b >> 3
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
        for owned in 1..=99 {
            assert!((0..=owned).all(|count| count_at(handle_x(count, owned), owned) == count));
            assert_eq!([count_at(-50, owned), count_at(500, owned)], [0, owned]);
        }
    }

    #[test]
    fn the_pictures_are_made_whole() {
        assert!((0..SOURCE.1).all(|y| columns(y).len() == WIDTH && columns(y).iter().all(|&x| x < SOURCE.0)));
        let blank = |(width, height): (usize, usize)| Frame { width, height, pixels: vec![Some(1); width * height] };
        let panel = panel(&blank(SOURCE));
        assert_eq!((panel.width, panel.height, panel.pixels.len()), (WIDTH, 198, WIDTH * 198));
        let handle = handle(&blank((15, 29)));
        let art = Art { panel: Arc::new(panel), pressed: Vec::new(), arrow: Arc::new(arrow()), handle };
        for x in [SLIDER_LEFT, SLIDER_RIGHT] {
            let at = (x - SLIDER_PLACE.0) as usize - HANDLE_WIDTH / 2;
            assert!(at + HANDLE_WIDTH <= TRACK_WIDTH);
            assert_eq!(slider(&art, at).pixels.len(), TRACK_WIDTH * art.handle.height);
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

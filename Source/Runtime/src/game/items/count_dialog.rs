//! count_dialog.rs: the dialog asking how many of a stack to give another hero gets buttons for
//! two fewer, two more, half and all, on a wider panel in the middle of the screen, which also
//! shows who gives (the portrait left of the item) and who gets it (right).
//!
//! **The original** (`count_dialog_update` `f_004b3110`, `count_dialog_draw` `f_004b3330`): the
//! sprite set `giveman.spr` (frame 0: the 147x168 panel; frames 1 to 4: -, +, Accept and Cancel
//! pressed) at 260, 140, with the item's picture, name and number, the count (from 1; 0 to all)
//! between - and +, Accept and Cancel. The inventory screen opens it when a stack is dropped on
//! another hero's portrait; out of the inventory it is a mode of its own, over the location and
//! the battle panel. A button acts when the mouse is let go over the one it went down on.
//!
//! **Here** both functions are replaced, doing what the original does with eight buttons: -2, -,
//! + and +2 around the count, Half and Max under them, then Accept and Cancel. Half is rounded
//! down, but at least 1. The panel is made from frame 0's own pixels (`columns`, `rows`): the cells
//! of - and + twice, the row of Accept and Cancel twice, and the areas without a pattern
//! stretched back and forth (`stretch`), so nothing shows a seam. -2 and +2 are drawn on the
//! cells' faces in the look of the sprite's own signs (`engrave`). In a wide frame the mode's
//! dialog is in its middle.
//!
//! `--no-count-buttons` turns it off; the original's looks keep the original dialog.

use crate::game::items::{item_badges, item_list};
use crate::game::texts::{COUNT_HALF, COUNT_MAX};
use crate::platform::mac::cursor::{Frame, guest_frame};
use crate::state;
use bridge::battle::PANEL_SHOWN;
use bridge::canvas::{draw_text_centred, get_string, sprite_font_draw_centred, text_width};
use bridge::heroes::PORTRAIT_NORMAL;
use bridge::input::{KEY_ESCAPE, LEFT_BUTTON, MOUSE_X, MOUSE_Y, RIGHT_BUTTON, key_pressed, mouse_button_clicked, mouse_button_held, mouse_button_pressed};
use bridge::interface::{MOUSE_SPRITES, TOOLTIP_TEXT};
use bridge::inventory::{CountDialog, count_dialog_close, item_count_transfer};
use bridge::panel::battle_panel_draw;
use bridge::sound::{INTERFACE_SOUND_PLACE, INVENTORY_BUTTON_SOUND, INVENTORY_SELECT_SOUND, sound_slot_play};
use bridge::sprites::{SpriteSet, draw_sprite_centred, draw_sprite_frame};
use bridge::{Flow, with_game_str};
use std::sync::{Arc, Mutex};

/// What `count_dialog_update` answers when the dialog has closed.
const CLOSED: u32 = 2;

/// The panel's size and its top row on the screen.
const WIDTH: usize = 233;
const HEIGHT: usize = 201;
const TOP: i32 = 124;
/// Frame 0's size.
const SOURCE: (usize, usize) = (147, 168);

/// The dialog's buttons, as `BUTTONS` lists them; the first four keep the original's numbers.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Button {
    Less,
    More,
    Accept,
    Cancel,
    LessTwo,
    MoreTwo,
    Half,
    Max,
}
use Button::*;

/// Each button's place on the panel (left, top, right, bottom, inclusive: as large as the
/// original's, Accept and the others in its rows wider) and the frame of its pressed look.
const BUTTONS: [(Button, [i32; 4], u32); 8] = [
    (Less, [52, 81, 83, 116], 1),
    (More, [147, 81, 178, 116], 2),
    (Accept, [15, 166, 115, 187], 3),
    (Cancel, [117, 166, 217, 187], 4),
    (LessTwo, [10, 81, 41, 116], 1),
    (MoreTwo, [188, 81, 219, 116], 2),
    (Half, [15, 133, 115, 154], 3),
    (Max, [117, 133, 217, 154], 4),
];

/// Where the item's picture, the giving and the receiving hero's portrait and the count have their
/// middle, the item's name its middle and top, and the giver's number of it, beside the giver, its
/// right and top.
const PICTURE: (i32, i32) = (116, 42);
const GIVER: (i32, i32) = (39, 42);
const RECEIVER: (i32, i32) = (194, 42);
const COUNT: (i32, i32) = (116, 109);
const NAME: (i32, i32) = (116, 57);
const OWNED: (i32, i32) = (82, 20);
/// A wide button's text: its middle from the button's left, its top from the button's top.
const LABEL: (i32, i32) = (51, 6);
/// The fonts of the name, of the labels and the number, and the sprite font of the count.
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
        LessTwo => (count - 2).max(0),
        MoreTwo => (count + 2).min(owned.max(count)),
        Half => (owned / 2).max(1).min(owned),
        Max => owned,
        Accept | Cancel => count,
    }
}

/// The panel's left and top on the screen: in the middle of the inventory's 640 pixels, or of the
/// location's frame.
fn place(this: CountDialog) -> (i32, i32) {
    let extra = if this.from_inventory().get() { 0 } else { crate::game::widescreen::frame_extra() as i32 };
    ((640 + extra - WIDTH as i32) / 2, TOP)
}

/// The number of the button at x, y of the panel.
fn button_at(x: i32, y: i32) -> Option<usize> {
    BUTTONS.iter().position(|(_, r, _)| (r[0]..=r[2]).contains(&x) && (r[1]..=r[3]).contains(&y))
}

/// Hook on `count_dialog_update`: the original's, with the buttons here.
pub fn update(this: CountDialog) -> Flow<u32> {
    if !state().count_buttons || crate::render::original_look::live() {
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
    if (mouse_button_pressed(LEFT_BUTTON) != 0 || mouse_button_clicked(LEFT_BUTTON) != 0) && this.pressed().get() < 0 {
        this.pressed().set(number);
    }
    if mouse_button_held(LEFT_BUTTON) != 0 {
        return Flow::Done(0);
    }
    let pressed = this.pressed().get();
    this.pressed().set(-1);
    let Some(i) = hovered.filter(|_| pressed == number) else { return Flow::Done(0) };
    let button = BUTTONS[i].0;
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

/// Hook on `count_dialog_draw`: the original's, on the wider panel.
pub fn draw(this: CountDialog) -> Flow {
    if !state().count_buttons || crate::render::original_look::drawing() {
        return Flow::RunOriginal;
    }
    let Some(art) = this.sprites().get().and_then(art) else { return Flow::RunOriginal };
    let Some(item) = this.item().get() else { return Flow::RunOriginal };
    if !this.from_inventory().get() && PANEL_SHOWN.get() {
        battle_panel_draw();
    }
    let (left, top) = place(this);
    crate::render::pictures::draw_made(&art.panel, left, top);
    for (hero, at) in [(this.giver().get(), GIVER), (this.receiver().get(), RECEIVER)] {
        draw_sprite_centred(left + at.0, top + at.1, hero.and_then(|h| h.portrait().get()), PORTRAIT_NORMAL);
    }
    draw_sprite_centred(left + PICTURE.0, top + PICTURE.1, item.sprite().get(), ITEM_FRAME);
    let pressed = this.pressed().get();
    if pressed == this.hovered().get()
        && let Some((_, r, _)) = BUTTONS.get(pressed as usize)
    {
        crate::render::pictures::draw_made(&art.pressed[pressed as usize], left + r[0], top + r[1]);
    }
    let colour = item_list::number_colour();
    let owned = this.owned().get().to_string();
    let width = with_game_str(owned.as_bytes(), |text| text_width(LABEL_FONT, text));
    item_badges::draw_count(left + OWNED.0 - width, top + OWNED.1, owned.as_bytes(), colour);
    let count = format!("{:02}", this.count().get());
    with_game_str(count.as_bytes(), |text| sprite_font_draw_centred(left + COUNT.0, top + COUNT.1, text, COUNT_FONT));
    draw_text_centred(NAME_FONT, left + NAME.0, top + NAME.1, get_string(item.id().get()), item_list::screen_colour([0xff; 3]), true);
    for (button, r, _) in BUTTONS {
        let (x, y) = (left + r[0] + LABEL.0, top + r[1] + LABEL.1);
        let own = |key| with_game_str(state().texts.get(key), |text| draw_text_centred(LABEL_FONT, x, y, text, colour, true));
        match button {
            Accept => draw_text_centred(LABEL_FONT, x, y, get_string(ACCEPT_TEXT), colour, true),
            Cancel => draw_text_centred(LABEL_FONT, x, y, get_string(CANCEL_TEXT), colour, true),
            Half => own(COUNT_HALF),
            Max => own(COUNT_MAX),
            Less | More | LessTwo | MoreTwo => {}
        }
    }
    if let Some(mouse) = MOUSE_SPRITES.get() {
        draw_sprite_frame(mouse, MOUSE_X.get(), MOUSE_Y.get(), 0, None);
    }
    Flow::Done(())
}

/// The panel and each button's pressed look, made from the dialog's sprite set.
struct Art {
    panel: Arc<Frame>,
    pressed: Vec<Arc<Frame>>,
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
    let art = Arc::new(make(&source, |frame| guest_frame(set, frame))?);
    *kept = Some((source, art.clone()));
    Some(art)
}

/// Makes the pictures; None when the frames are not the size they are known to have.
fn make(source: &Frame, frame: impl Fn(u32) -> Option<Arc<Frame>>) -> Option<Art> {
    if (source.width, source.height) != SOURCE {
        return None;
    }
    let mut panel = panel(source);
    let face = |x: usize, y: usize| source.pixels[(FACE.1 + mirror(y, FACE.3)) * SOURCE.0 + FACE.0 + mirror(x, FACE.2)];
    let ink = |f: &Frame, at: [(usize, usize); 3]| at.map(|(x, y)| f.pixels[y * f.width + x]);
    let mut pressed = Vec::new();
    for (button, r, number) in BUTTONS {
        let f = frame(number)?;
        let sign = match button {
            Accept | Cancel | Half | Max if (f.width, f.height) == (58, 22) => {
                pressed.push(Arc::new(widened(&f)));
                continue;
            }
            _ if (f.width, f.height) != (36, 40) => return None,
            Less | More => {
                pressed.push(f);
                continue;
            }
            LessTwo => MINUS_TWO,
            _ => PLUS_TWO,
        };
        // The colours of the sprite's + (its light edge, its face, its dark edge): on the panel
        // and pressed.
        let more = frame(2)?;
        let origin = (r[0] as usize, r[1] as usize);
        engrave(&mut panel, origin, PLAIN_AREA, &face, sign, ink(source, [(116, 92), (118, 92), (121, 93)]));
        let mut down = Frame { width: f.width, height: f.height, pixels: f.pixels.clone() };
        engrave(&mut down, (0, 0), PRESSED_AREA, &face, sign, ink(&more, [(15, 9), (16, 12), (20, 12)]));
        pressed.push(Arc::new(down));
    }
    Some(Art { panel: Arc::new(panel), pressed })
}

/// Index `t` of a run of `n` pixels repeated back and forth.
fn mirror(t: usize, n: usize) -> usize {
    let p = t % (2 * n);
    if p < n { p } else { 2 * n - 1 - p }
}

/// The source pixels `from..to` made `len` long: to the end, some of the way back and to the end
/// again, so it starts and ends as they do and never jumps (at most three times as long).
fn stretch(from: usize, to: usize, len: usize) -> impl Iterator<Item = usize> {
    let n = to - from;
    let (back, odd) = ((len - n) / 2, (len - n) % 2);
    (from..to).chain(std::iter::repeat_n(to - 1, odd)).chain((to - back..to).rev()).chain(to - back..to)
}

/// The source columns of the panel's columns: in the rows down to the item's box, in those of
/// the count, and in those of the wide buttons.
fn columns() -> [Vec<usize>; 3] {
    let top = (0..20).chain(stretch(20, 95, 161)).chain(95..147);
    // The -'s cell ends with the light line at 49 and starts, after such a line, at 8; the +'s
    // runs from the light line at 98 to before the next one at 139.
    let count = (0..50).chain(8..60).chain(stretch(60, 90, 33)).chain(90..139).chain(98..147);
    let buttons = (0..20).chain(stretch(20, 68, 91)).chain(68..80).chain(stretch(80, 128, 91)).chain(128..147);
    [top.collect(), count.collect(), buttons.collect()]
}

/// The first row of the count's band, of the wide buttons' (its dark top line), and the row after
/// the buttons, where the band starts again for the second row of them.
const COUNT_ROW: usize = 75;
const BUTTON_ROW: usize = 126;
const BUTTON_ROW_END: usize = 159;
/// The screws in the lower corners: from this row on, within these columns of the edges.
const SCREW_ROW: usize = 151;
const SCREW_COLUMNS: usize = 14;

/// The panel: frame 0 with its columns as `columns` says and the wide buttons' rows twice, the
/// first time without the screws (the rows above them, mirrored).
fn panel(source: &Frame) -> Frame {
    let columns = columns();
    let mut pixels = Vec::with_capacity(WIDTH * HEIGHT);
    for (y, row) in (0..BUTTON_ROW_END).chain(BUTTON_ROW..SOURCE.1).enumerate() {
        let band = &columns[if row < COUNT_ROW { 0 } else if row < BUTTON_ROW { 1 } else { 2 }];
        for &x in band {
            let screw = y < BUTTON_ROW_END && row >= SCREW_ROW && !(SCREW_COLUMNS..SOURCE.0 - SCREW_COLUMNS).contains(&x);
            let row = if screw { 2 * SCREW_ROW - 1 - row } else { row };
            pixels.push(source.pixels[row * SOURCE.0 + x]);
        }
    }
    Frame { width: WIDTH, height: HEIGHT, pixels }
}

/// A pressed look of Accept or Cancel as wide as the buttons are here.
fn widened(f: &Frame) -> Frame {
    let columns: Vec<usize> = (0..6).chain(stretch(6, 52, 89)).chain(52..58).collect();
    let pixels = (0..f.height).flat_map(|y| columns.iter().map(move |&x| f.pixels[y * f.width + x])).collect();
    Frame { width: columns.len(), height: f.height, pixels }
}

/// A piece of frame 0 without a pattern, Accept's face (x, y, width, height): laid over the signs.
const FACE: (usize, usize, usize, usize) = (18, 137, 48, 13);
/// The part of a small button's face its sign and the sign's shade are in (x, y, width, height,
/// from the button's place): on the panel and in the pressed looks.
const PLAIN_AREA: [usize; 4] = [4, 6, 27, 28];
const PRESSED_AREA: [usize; 4] = [6, 7, 24, 26];

/// The signs of -2 and +2, strokes as thick as they can be with both in a button.
const MINUS_TWO: [&str; 16] = [
    "............##########",
    "............##########",
    "............##########",
    "............##########",
    "..................####",
    "..................####",
    "##########..##########",
    "##########..##########",
    "##########..##########",
    "##########..##########",
    "............####......",
    "............####......",
    "............##########",
    "............##########",
    "............##########",
    "............##########",
];
const PLUS_TWO: [&str; 16] = [
    "............##########",
    "............##########",
    "............##########",
    "...####.....##########",
    "...####...........####",
    "...####...........####",
    "##########..##########",
    "##########..##########",
    "##########..##########",
    "##########..##########",
    "...####.....####......",
    "...####.....####......",
    "...####.....##########",
    "............##########",
    "............##########",
    "............##########",
];

/// Clears `area` of the button at `origin` with `face` and draws `sign` in its middle as the
/// sprite's own signs are: a light edge at the upper left, a dark one at the lower right, and the
/// face darker beside it. `ink`: the light edge's colour, the sign's and the dark edge's.
fn engrave(f: &mut Frame, origin: (usize, usize), area: [usize; 4], face: &impl Fn(usize, usize) -> Option<u16>, sign: [&str; 16], ink: [Option<u16>; 3]) {
    let [left, top, width, height] = area;
    let (sign_left, sign_top) = ((width - sign[0].len()) / 2, (height - sign.len()) / 2);
    let set = |x: i32, y: i32| {
        let (x, y) = (x - sign_left as i32, y - sign_top as i32);
        x >= 0 && y >= 0 && sign.get(y as usize).is_some_and(|row| row.as_bytes().get(x as usize) == Some(&b'#'))
    };
    for y in 0..height {
        for x in 0..width {
            let (sx, sy) = (x as i32, y as i32);
            let pixel = if set(sx, sy) {
                let light = !set(sx - 1, sy) || !set(sx, sy - 1);
                let dark = !set(sx + 1, sy) || !set(sx, sy + 1);
                ink[if light == dark { 1 } else if light { 0 } else { 2 }]
            } else {
                let near = |d: i32| (-d..=d).any(|dy| (-d..=d).any(|dx| set(sx + dx, sy + dy)));
                let eighths = if near(1) { 5 } else if near(2) { 6 } else { 8 };
                face(x, y).map(|c| dimmed(c, eighths))
            };
            f.pixels[(origin.1 + top + y) * f.width + origin.0 + left + x] = pixel;
        }
    }
}

/// A 565 colour at `eighths` of its brightness.
fn dimmed(c: u16, eighths: u32) -> u16 {
    let c = c as u32;
    let channel = |mask: u32| ((c & mask) * eighths / 8) & mask;
    (channel(0xf800) | channel(0x07e0) | channel(0x001f)) as u16
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_stay_between_none_and_all() {
        assert_eq!([Less, LessTwo, More, MoreTwo].map(|b| counted(b, 1, 12)), [0, 0, 2, 3]);
        assert_eq!([Less, LessTwo, More, MoreTwo].map(|b| counted(b, 11, 12)), [10, 9, 12, 12]);
        assert_eq!([1, 2, 5, 12].map(|owned| counted(Half, 1, owned)), [1, 1, 2, 6]);
        assert_eq!(counted(Max, 3, 12), 12);
    }

    #[test]
    fn the_panel_is_made_whole() {
        for columns in columns() {
            assert_eq!(columns.len(), WIDTH);
            assert!(columns.iter().all(|&x| x < SOURCE.0));
        }
        let source = Frame { width: SOURCE.0, height: SOURCE.1, pixels: vec![Some(0); SOURCE.0 * SOURCE.1] };
        assert_eq!(panel(&source).pixels.len(), WIDTH * HEIGHT);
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

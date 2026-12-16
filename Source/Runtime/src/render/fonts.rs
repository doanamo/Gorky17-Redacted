//! The pixel fonts' letters drawn again at the window's resolution in a matching font (Direct3D on
//! Metal; `--no-smooth-fonts` for the game's own). The game draws its texts (dialogues, tooltips,
//! the inventory, the battle panel...) with four pixel fonts of one byte a pixel (`TextFont`),
//! a letter at a time (`glyph_blit`, f_00434d10) into the 640 picture, where the window can only
//! magnify their pixels.
//!
//! **Recording:** the hook on `glyph_blit` runs the original and notes the letter (font, code,
//! colour, its cell and the canvas's clip) with the pixels it wrote and what was under them
//! (`Drawn`), for the letters of a font with a replacement (`REPLACEMENTS`) that has the
//! character.
//!
//! **Out of the picture:** at the Unlock of the twin the letters went into, the renderer gives the
//! written pixels back what was under them where nothing drew over the letter since (`strip`), so
//! neither the twin nor the interface layer shows the pixel letters; guest memory keeps them,
//! as the game drew. A letter something drew over stays as the game drew it. The renderer keeps
//! the letters it took out for each twin (`Shown`) until the game writes into their cells again,
//! an interface pass starts (it is drawn afresh each frame) or the twin is drawn anew.
//!
//! **Drawn again:** the frame shown takes its twin's letters along, and the window draws each in
//! the replacement font over everything else (display.rs, `draw_letters`): on the pixel
//! letter's baseline, sized between the pixel font's capitals and small letters, each word set
//! with the font's own advances fitted to the pixel word's width (`pens`), clipped as the game
//! clipped it.
//!
//! The replacements are fonts under the SIL Open Font License (`Source/Runtime/fonts`, each with
//! its licence).

use ab_glyph::{Font, FontRef, ScaleFont, VariableFont};
use bridge::Flow;
use bridge::canvas::{Glyph, SPRITE_FONT_COUNT, SPRITE_FONTS, SpriteFont, TEXT_FONT_COUNT, TextCanvas, glyph_blit, sprite_font_draw, text_font};
use bridge::sprites::{SPRITE_CLIP, SPRITE_TARGET};
use bridge::renderer::{LOCKED_HEIGHT, LOCKED_PITCH};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

/// A replacement for one of the game's pixel fonts.
pub struct Replacement {
    /// The font file.
    data: &'static [u8],
    /// The weight, for a variable font (its `wght` axis).
    weight: Option<f32>,
    /// How much bolder its strokes are drawn, in game pixels (a font without a bold weight):
    /// each letter smeared that far to the right, as a synthetic bold.
    bold: f32,
    /// Drawn with a bevel (`bevel`), as the game's shaded sprite letters.
    shaded: bool,
    /// Characters drawn with another's glyph (`glyph`).
    instead: &'static [(char, char)],
}

/// The first number of the sprite fonts here: the text fonts (`TextFont`) come first, then the
/// sprite fonts (`SpriteFont`).
pub const SPRITE: u8 = TEXT_FONT_COUNT as u8;
/// The location captions' letters (render/caption.rs): pictures in the game, not a font.
pub const CAPTION: u8 = SPRITE + SPRITE_FONT_COUNT as u8;
/// The number of fonts drawn again: the pixel fonts, text and sprite, and the captions'.
pub const FONTS: u8 = CAPTION + 1;

/// The replacement of each pixel font: the text fonts 0 "01_credits", 1 "02_dialog",
/// 2 "03_small", 3 "04_system", then the sprite fonts 4 "01_inv", 5 "02_HP", 6 "03_sejf", then
/// the captions' typewriter letters.
const REPLACEMENTS: [Option<Replacement>; FONTS as usize] = [
    // The credits' worn typewriter: TT2020's inked style E, as the captions'.
    Some(Replacement { data: TT2020, weight: None, bold: 0.0, shaded: false, instead: &[] }),
    // The dialogue's thin, squarish sans.
    Some(Replacement { data: JURA, weight: Some(500.0), bold: 0.0, shaded: false, instead: &[] }),
    // The small font's squarish sans of one-pixel strokes: Jura a little heavier.
    Some(Replacement { data: JURA, weight: Some(600.0), bold: 0.0, shaded: false, instead: &[] }),
    // The system font's bold one: Jura's boldest, a little bolder still.
    Some(Replacement { data: JURA, weight: Some(700.0), bold: 0.25, shaded: false, instead: &[] }),
    // The small green letters and digits (the level-up screen's counters).
    Some(Replacement { data: JURA, weight: Some(700.0), bold: 0.0, shaded: false, instead: &[] }),
    // The large, thin teal digits (the level-up screen's points, the give dialogue's count):
    // Josefin Sans, the same tall, thin geometric digits (an oval zero), with their bevel; its
    // one has a flag, the game's is a plain bar: its I, as tall as its digits. Smoothed in their own shapes, they stayed blurred or blocky.
    Some(Replacement { data: JOSEFIN, weight: Some(400.0), bold: 0.0, shaded: true, instead: &[('1', 'I')] }),
    // The italic segment digits keep their own look.
    None,
    // The captions' worn typewriter letters: TT2020's inked style E, as heavy as the picture's.
    Some(Replacement { data: TT2020, weight: None, bold: 0.0, shaded: false, instead: &[] }),
];

/// Jura (a variable font, weights 300-700): Latin with its accented letters and Cyrillic, every
/// language of the GOG releases (Share Tech, closer to the small fonts, has no Polish or
/// Russian letters).
const JURA: &[u8] = include_bytes!("../../fonts/Jura/Jura[wght].ttf");

/// Josefin Sans (a variable font, weights 100-700): only its digits are used.
const JOSEFIN: &[u8] = include_bytes!("../../fonts/JosefinSans/JosefinSans[wght].ttf");

/// TT2020 (style E: worn, heavily inked typewriter letters): Latin with its accented letters
/// and Cyrillic, like Jura.
const TT2020: &[u8] = include_bytes!("../../fonts/TT2020/TT2020StyleE-Regular.ttf");

/// The replacement fonts, ready to use (None for a font without one).
fn faces() -> &'static [Option<FontRef<'static>>; FONTS as usize] {
    static FACES: OnceLock<[Option<FontRef<'static>>; FONTS as usize]> = OnceLock::new();
    FACES.get_or_init(|| {
        std::array::from_fn(|i| {
            let r = REPLACEMENTS[i].as_ref()?;
            let mut face = FontRef::try_from_slice(r.data).map_err(|e| eprintln!("gorky17: warning: replacement font {i}: {e}")).ok()?;
            if let Some(weight) = r.weight {
                face.set_variation(b"wght", weight);
            }
            Some(face)
        })
    })
}

/// The replacement font for pixel font `font`, if it has one.
pub fn face(font: u8) -> Option<&'static FontRef<'static>> {
    faces().get(font as usize)?.as_ref()
}

/// The glyph font `font`'s replacement draws `char` with (`Replacement::instead`).
fn glyph(font: u8, face: &FontRef<'static>, char: char) -> ab_glyph::GlyphId {
    let instead = REPLACEMENTS.get(font as usize).and_then(|r| r.as_ref()).and_then(|r| r.instead.iter().find(|&&(c, _)| c == char));
    face.glyph_id(instead.map_or(char, |&(_, g)| g))
}

/// On: Direct3D on Metal draws the port's look, not `--no-smooth-fonts`.
pub fn enabled() -> bool {
    !crate::state().original_fonts && crate::state().direct3d && !crate::render::original_look::live()
}

/// What a pixel font's letters measure, in game pixels from the top of a letter's cell: where
/// the baseline lies (below the capital H), how tall its capitals and its small letters (x) are
/// (0: no small letters, the size follows the capitals; a font of digits: its 0, `digits`),
/// and how wide its letters run against its replacement's of that height (`width_ratio`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Metrics {
    pub baseline: f32,
    pub cap_height: f32,
    pub x_height: f32,
    pub width: f32,
    pub digits: bool,
}

/// What a font's metrics were measured from: a text font's H, a sprite font itself (a font
/// loaded again is measured again).
#[derive(Clone, Copy, PartialEq)]
enum Measured {
    Text(Glyph),
    Sprite(SpriteFont),
    /// Given by the captions (`measure_caption`).
    Caption,
}

/// Each pixel font's `Metrics`, measured when first drawn.
static METRICS: Mutex<[Option<(Measured, Metrics)>; FONTS as usize]> = Mutex::new([None; FONTS as usize]);

/// Pixel font `font`'s metrics (window side: those measured last).
pub fn metrics(font: u8) -> Option<Metrics> {
    METRICS.lock().unwrap().get(font as usize).copied().flatten().map(|(_, m)| m)
}

/// The first and last rows of `glyph` with ink.
fn inked_rows(glyph: Glyph) -> Option<(i32, i32)> {
    let (w, rows, key) = (glyph.width().get(), glyph.height().get(), glyph.key().get() as u8);
    let inked = |y: i32| (0..w).any(|x| glyph.pixel((y * w + x) as u32).get() != key);
    Some(((0..rows).find(|&y| inked(y))?, (0..rows).rev().find(|&y| inked(y))?))
}

/// Measures text font `font` from its H and x: the rows with ink.
fn measure(font: u32) -> Option<Metrics> {
    let h = text_font(font).glyph(b'H' as u32).get()?;
    if let Some(m) = measured(font as u8, Measured::Text(h)) {
        return Some(m);
    }
    let (top, bottom) = inked_rows(h)?;
    let (x_top, _) = text_font(font).glyph(b'x' as u32).get().and_then(inked_rows).unwrap_or((top, bottom));
    let mut m = Metrics { baseline: (bottom + 1) as f32, cap_height: (bottom + 1 - top) as f32, x_height: (bottom + 1 - x_top) as f32, width: 1.0, digits: false };
    // `draw_text` sets each letter its width less 1 on.
    m.width = width_ratio(font as u8, m, |c| text_font(font).glyph(c as u32).get().map(|g| (g.width().get() - 1) as f32))?;
    METRICS.lock().unwrap()[font as usize] = Some((Measured::Text(h), m));
    Some(m)
}

/// Sprite font `number`'s metrics, from its H (or its 0, for a font of digits) and x: their
/// rectangles' heights; a letter's cell starts where its baseline's row lies its height above
/// the baseline.
fn measure_sprite(number: u32) -> Option<Metrics> {
    let font = SPRITE_FONTS.font(number).get()?;
    let id = SPRITE + number as u8;
    if let Some(m) = measured(id, Measured::Sprite(font)) {
        return Some(m);
    }
    let height = |c: u8| {
        let l = font.letter(c as u32);
        (l.right().get() > l.left().get()).then(|| (l.baseline().get() - l.top().get() + 1) as f32)
    };
    let (cap, digits) = match height(b'H') {
        Some(h) => (h, false),
        None => (height(b'0')?, true),
    };
    let mut m = Metrics { baseline: cap, cap_height: cap, x_height: height(b'x').unwrap_or(0.0), width: 1.0, digits };
    let spacing = font.spacing().get();
    m.width = width_ratio(id, m, |c| {
        let l = font.letter(c as u32);
        (l.right().get() > l.left().get()).then(|| (l.advance().get() + spacing) as f32)
    })?;
    METRICS.lock().unwrap()[id as usize] = Some((Measured::Sprite(font), m));
    Some(m)
}

/// The captions' metrics: `baseline`, `cap_height` and `x_height` as in the game's pictures, the
/// letters `advance` apart (game pixels, a typewriter's fixed step).
pub fn measure_caption(baseline: f32, cap_height: f32, x_height: f32, advance: f32) -> Option<Metrics> {
    if let Some(m) = measured(CAPTION, Measured::Caption) {
        return Some(m);
    }
    let mut m = Metrics { baseline, cap_height, x_height, width: 1.0, digits: false };
    m.width = width_ratio(CAPTION, m, |_| Some(advance))?;
    METRICS.lock().unwrap()[CAPTION as usize] = Some((Measured::Caption, m));
    Some(m)
}

/// Font `font`'s metrics if they were measured from `from`.
fn measured(font: u8, from: Measured) -> Option<Metrics> {
    METRICS.lock().unwrap()[font as usize].filter(|&(m, _)| m == from).map(|(_, m)| m)
}

/// How wide pixel font `font`'s letters run against its replacement's at the size `metrics`
/// give: their advances as the game sets them (`advance`) over the replacement's, for the
/// letters A-Z and a-z it has (or the digits). The replacement is drawn that much narrower or
/// wider (`px_scale`), so a word keeps the pixel word's width with the font's own spacing: Jura
/// at the dialogue font's height runs about a quarter wider, and its words squeezed to fit set
/// letters against each other. Kept between 0.7 and 1.1, so a font's shapes stay recognisable.
fn width_ratio(font: u8, metrics: Metrics, advance: impl Fn(char) -> Option<f32>) -> Option<f32> {
    let face = face(font)?;
    let scaled = face.as_scaled(px_scale(face, Metrics { width: 1.0, ..metrics }, 1.0)?);
    let (mut pixel, mut replacement) = (0.0, 0.0);
    for c in ('A'..='Z').chain('a'..='z') {
        let Some(a) = advance(c) else { continue };
        pixel += a;
        replacement += scaled.h_advance(glyph(font, face, c));
    }
    if replacement == 0.0 {
        for c in '0'..='9' {
            let Some(a) = advance(c) else { continue };
            pixel += a;
            replacement += scaled.h_advance(glyph(font, face, c));
        }
    }
    Some(if replacement > 0.0 { (pixel / replacement).clamp(0.7, 1.1) } else { 1.0 })
}

/// Which pixel font and code each letter is (`TextFont`): looked up again whenever a letter
/// isn't there or has moved (a font loaded again).
static LETTERS: Mutex<Option<HashMap<Glyph, (u8, u8)>>> = Mutex::new(None);

/// The pixel font and code of `glyph`, if it is one of the fonts' letters.
fn letter_of(glyph: Glyph) -> Option<(u8, u8)> {
    let mut letters = LETTERS.lock().unwrap();
    let still = |&(font, code): &(u8, u8)| text_font(font as u32).glyph(code as u32).get() == Some(glyph);
    if let Some(found) = letters.as_ref().and_then(|l| l.get(&glyph)).copied().filter(still) {
        return Some(found);
    }
    let mut map = HashMap::new();
    for font in 0..TEXT_FONT_COUNT {
        for code in 0..256 {
            if let Some(g) = text_font(font).glyph(code).get() {
                map.entry(g).or_insert((font as u8, code as u8));
            }
        }
    }
    let found = map.get(&glyph).copied();
    *letters = Some(map);
    found
}

/// A letter the game drew with `glyph_blit`, not yet handed to the renderer.
pub struct Drawn {
    /// The bytes a row of the picture it went into.
    pub pitch: u32,
    /// It went into the scaled panel's own picture (`panel_begin`), not the locked one.
    pub panel: bool,
    pub letter: Letter,
    /// The pixels it wrote, from the cell's corner (x, y), each with the pixel that was there and
    /// the one written (a text font's letter writes its colour, a sprite letter its shades).
    pub ink: Vec<(i16, i16, u16, u16)>,
    /// When it was drawn among the letters and pictures (`pictures::next_order`).
    pub order: u64,
}

/// A letter of a pixel font where the game drew it: its cell's corner and size in the pixels of
/// the picture it went into (the one locked, `LOCKED_PIXELS`), the clip rectangle (inclusive),
/// the font, the code and the character it stands for, and the colour (RGB 565).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Letter {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub clip: [i32; 4],
    pub font: u8,
    pub code: u8,
    pub char: char,
    pub colour: u16,
    /// The last column its run's replacement may reach (`keep_inside`; i32::MAX: none).
    pub limit: i32,
}

/// How far inside an item's picture its numbers stay, in game pixels: the game sets a stack's
/// count and the level badges against the picture's right edge, its pixel digits a pixel or
/// two from the scroll bar beside the bag and the item list; Jura's, as wide but brighter and
/// sharper, looked as if they ran into it.
const INSIDE: i32 = 4;

/// The item pictures drawn this frame (left, top, right, bottom, in the target's pixels): text
/// drawn in one is kept `INSIDE` its right edge.
static BOXES: Mutex<Vec<[i32; 4]>> = Mutex::new(Vec::new());

/// An item's picture is drawn in rectangle left, top, right, bottom (item_badges.rs,
/// item_list.rs): the numbers drawn in it stay inside its right edge.
pub fn keep_inside(left: i32, top: i32, right: i32, bottom: i32) {
    if enabled() {
        let mut boxes = BOXES.lock().unwrap();
        if boxes.len() < 256 {
            boxes.push([left, top, right, bottom]);
        }
    }
}

/// Set while the game draws text over the item pictures noted so far (`over_item_pictures`).
static OVER_ITEMS: AtomicBool = AtomicBool::new(false);

/// Runs `draw`, which draws over the item pictures noted so far (the weapon skills popup over the
/// inventory screen's bag): its text is not kept inside them. Its name, drawn over the bag's
/// first column, was set to end inside a cell, left of the portrait.
pub fn over_item_pictures(draw: impl FnOnce()) {
    let was = OVER_ITEMS.swap(true, Ordering::Relaxed);
    draw();
    OVER_ITEMS.store(was, Ordering::Relaxed);
}

/// The last column a letter whose cell starts at `x`, `y` (the target's pixels) may reach: in an
/// item picture noted this frame (and not drawn over), or in a row of the weapon skills popup
/// (its weapons' levels, drawn by the game at the row's upper right).
fn limit_at(x: i32, y: i32) -> i32 {
    let inside = |b: [i32; 4]| (b[0]..=b[2]).contains(&x) && (b[1]..=b[3]).contains(&y);
    if !OVER_ITEMS.load(Ordering::Relaxed)
        && let Some(b) = BOXES.lock().unwrap().iter().rev().find(|&&b| inside(b))
    {
        return b[2] - INSIDE;
    }
    use bridge::panel::{WEAPON_SKILL_ROW_COUNT, WEAPON_SKILL_ROWS, WEAPON_SKILLS, WEAPON_SKILLS_OPEN};
    if WEAPON_SKILLS_OPEN.get() {
        let (dx, dy) = (WEAPON_SKILLS.x().get() as i32, WEAPON_SKILLS.y().get() as i32);
        for i in 0..WEAPON_SKILL_ROW_COUNT {
            let r = WEAPON_SKILL_ROWS.rect(i);
            let b = [r.left().get() + dx, r.top().get() + dy, r.right().get() + dx, r.bottom().get() + dy];
            if inside(b) {
                return b[2] - INSIDE;
            }
        }
    }
    i32::MAX
}

/// The letters drawn since the renderer last took them.
static DRAWN: Mutex<Vec<Drawn>> = Mutex::new(Vec::new());

/// At most this many letters wait for the renderer: letters drawn into a picture that is no
/// twin (none takes them) are dropped past it.
const MAX_DRAWN: usize = 8192;

/// Hook on `glyph_blit` (f_00434d10): the game's drawing, noting the letter (`Drawn`) when its
/// font has a replacement with the character.
pub fn blit(this: TextCanvas, x: i32, y: i32, glyph: Glyph, colour: u32) -> Flow {
    if !enabled() {
        return Flow::RunOriginal;
    }
    let Some(drawn) = note(this, x, y, glyph, colour) else {
        return if own_glyph(this, x, y, glyph, colour) { Flow::Done(()) } else { Flow::RunOriginal };
    };
    if !crate::render::pictures::unread(drawn.panel) {
        glyph_blit::original(this, x, y, glyph, colour);
    }
    let mut all = if drawn.panel { PANEL_DRAWN.lock().unwrap() } else { DRAWN.lock().unwrap() };
    if all.len() >= MAX_DRAWN {
        all.clear();
    }
    all.push(drawn);
    Flow::Done(())
}

/// The letters of fonts without a replacement made into pictures so far, by their bitmap
/// (width, height, transparent value, pixels) and colour.
static GLYPHS: std::sync::LazyLock<Mutex<std::collections::HashMap<(i32, i32, u8, Vec<u8>, u16), std::sync::Arc<crate::platform::mac::cursor::Frame>>>> =
    std::sync::LazyLock::new(Default::default);

/// A letter of a font without a replacement, drawn into the location's interface pass or the
/// scaled panel's picture with the interface's sprites on the GPU: a picture the window draws
/// (`pictures::draw_own_in`), its bitmap in its colour, made once. Whether it took the call.
fn own_glyph(canvas: TextCanvas, x: i32, y: i32, glyph: Glyph, colour: u32) -> bool {
    let Some(pixels) = canvas.pixels().get() else { return false };
    let pitch = canvas.pitch().get();
    if canvas.pixel_bytes().get() != 2 || glyph.pixel_bytes().get() != 1 || !crate::render::pictures::own_pictures_in(pixels, pitch) {
        return false;
    }
    let (w, h, key) = (glyph.width().get(), glyph.height().get(), glyph.key().get() as u8);
    if w <= 0 || h <= 0 {
        return true;
    }
    let bitmap: Vec<u8> = (0..(w * h) as u32).map(|i| glyph.pixel(i).get()).collect();
    let frame = {
        let mut made = GLYPHS.lock().unwrap();
        let name = (w, h, key, bitmap, colour as u16);
        if let Some(f) = made.get(&name) {
            f.clone()
        } else {
            let f = std::sync::Arc::new(crate::platform::mac::cursor::Frame { width: w as usize, height: h as usize, pixels: name.3.iter().map(|&b| (b != key).then_some(colour as u16)).collect() });
            if made.len() >= MAX_DRAWN {
                made.clear();
            }
            made.insert(name, f.clone());
            f
        }
    };
    let clip = [canvas.left().get(), canvas.top().get(), canvas.right().get(), canvas.bottom().get()];
    crate::render::pictures::draw_own_in(pixels, pitch, clip, &frame, None, x + canvas.origin_x().get(), y + canvas.origin_y().get(), [1.0; 3]);
    true
}

/// The letter `glyph_blit` is about to draw and the pixels under the ones it will write; None
/// when it isn't replaced.
fn note(canvas: TextCanvas, x: i32, y: i32, glyph: Glyph, colour: u32) -> Option<Drawn> {
    let (font, code) = letter_of(glyph)?;
    let char = crate::state().texts.character(code)?;
    if face(font)?.glyph_id(char).0 == 0 || canvas.pixel_bytes().get() != 2 || glyph.pixel_bytes().get() != 1 {
        return None;
    }
    measure(font as u32)?;
    let pixels = canvas.pixels().get()?;
    let pitch = canvas.pitch().get();
    let (panel, row, column) = in_picture(pixels, pitch)?;
    let (w, h, key) = (glyph.width().get(), glyph.height().get(), glyph.key().get() as u8);
    let (ox, oy) = (canvas.origin_x().get(), canvas.origin_y().get());
    // Item pictures are drawn at the coordinates text is (before the canvas's origin).
    let limit = limit_at(x, y).saturating_add(ox + column);
    let (x, y) = (x + ox, y + oy);
    let clip = [canvas.left().get(), canvas.top().get(), canvas.right().get(), canvas.bottom().get()];
    let mut ink = Vec::new();
    for dy in 0..h {
        let py = y + dy;
        if py < clip[1] || py > clip[3] {
            continue;
        }
        for dx in 0..w {
            let px = x + dx;
            if px < clip[0] || px > clip[2] || glyph.pixel((dy * w + dx) as u32).get() == key {
                continue;
            }
            let under = pixels.bytes(py * pitch as i32 + px * 2).with_slice(1, |p| p[0]);
            ink.push((dx as i16, dy as i16, under, colour as u16));
        }
    }
    let clip = [clip[0] + column, clip[1] + row, clip[2] + column, clip[3] + row];
    let letter = Letter { x: x + column, y: y + row, width: w, height: h, clip, font, code, char, colour: colour as u16, limit };
    Some(Drawn { pitch, letter, ink, panel, order: crate::render::pictures::next_order() })
}

/// Where 2D drawing into `pixels` (`pitch`-byte rows) lands: in the scaled panel's own picture
/// (`panel_begin`) or the locked one, and at which row and column of it. None for any other.
pub(crate) fn in_picture(pixels: bridge::renderer::Pixels, pitch: u32) -> Option<(bool, i32, i32)> {
    let panel = PANEL.lock().unwrap().as_ref().map(|&(room, room_pitch, _, _)| (room, room_pitch)).filter(|&(room, room_pitch)| room_pitch == pitch && pixels.within(room, pitch * PANEL_ROWS));
    let (start, panel) = match panel {
        Some((room, _)) => (room, true),
        None => {
            // The picture's own start: a 640 interface centred in a wide frame is drawn with
            // LOCKED_PIXELS moved within it (widescreen.rs).
            let locked = crate::game::widescreen::picture_start()?;
            if pitch != LOCKED_PITCH.get() || !pixels.within(locked, pitch * LOCKED_HEIGHT.get()) {
                return None;
            }
            (locked, false)
        }
    };
    if pitch == 0 || pixels.bytes_after(start) % 2 != 0 {
        return None;
    }
    let offset = pixels.bytes_after(start);
    Some((panel, (offset / pitch) as i32, (offset % pitch / 2) as i32))
}

/// Hook on `sprite_font_draw` (f_0047a6e0): the game's drawing, noting the letter (`Drawn`)
/// when its font has a replacement with the character: the pixels it changed (in the letter's
/// rectangle at the truncated position), and its colour, the mean of its brighter pixels (the
/// sprite letters have shaded edges).
pub fn sprite_letter(x: f32, y: f32, code: u32, font: u32) -> Flow<i32> {
    let Some(before) = sprite_before(x, y, code, font) else { return Flow::RunOriginal };
    let advance = sprite_font_draw::original(x, y, code, font);
    let (letter, picture_place, under) = before;
    let (panel, pitch) = picture_place;
    let mut ink = Vec::new();
    let mut colours = Vec::new();
    for (dx, dy, px, py, was) in under {
        let Some(now) = SPRITE_TARGET.pixel(px, py).map(|v| v.get()) else { continue };
        if now != was {
            ink.push((dx, dy, was, now));
            colours.push(now);
        }
    }
    if !ink.is_empty() {
        let luma = |c: u16| ((c >> 11) & 31) as u32 * 2 * 3 + ((c >> 5) & 63) as u32 * 6 + (c & 31) as u32 * 2;
        let top = colours.iter().map(|&c| luma(c)).max().unwrap_or(0);
        let bright: Vec<u16> = colours.iter().copied().filter(|&c| luma(c) * 10 >= top * 7).collect();
        let mean = |shift: u32, bits: u16| (bright.iter().map(|&c| ((c >> shift) & bits) as u32).sum::<u32>() / bright.len() as u32) as u16;
        let letter = Letter { colour: (mean(11, 31) << 11) | (mean(5, 63) << 5) | mean(0, 31), ..letter };
        let drawn = Drawn { pitch, letter, ink, panel, order: crate::render::pictures::next_order() };
        let mut all = if panel { PANEL_DRAWN.lock().unwrap() } else { DRAWN.lock().unwrap() };
        if all.len() >= MAX_DRAWN {
            all.clear();
        }
        all.push(drawn);
    }
    Flow::Done(advance)
}

/// What `sprite_letter` notes before the drawing: the letter (its colour still unknown), whether
/// it goes into the scaled panel's picture and the pitch, and each pixel of its rectangle
/// within the clip (from the letter's corner, on the target, and its value now). None when it
/// isn't replaced.
#[allow(clippy::type_complexity)]
fn sprite_before(x: f32, y: f32, code: u32, number: u32) -> Option<(Letter, (bool, u32), Vec<(i16, i16, i32, i32, u16)>)> {
    if !enabled() || number >= SPRITE_FONT_COUNT || code > 255 {
        return None;
    }
    let id = SPRITE + number as u8;
    let char = crate::state().texts.character(code as u8)?;
    if face(id)?.glyph_id(char).0 == 0 {
        return None;
    }
    let baseline = measure_sprite(number)?.baseline;
    let font = SPRITE_FONTS.font(number).get()?;
    let l = font.letter(code);
    let (w, h) = (l.right().get() - l.left().get() + 1, l.bottom().get() - l.top().get() + 1);
    if w <= 0 || h <= 0 {
        return None;
    }
    let pitch = SPRITE_TARGET.pitch().get();
    let (panel, row, column) = in_picture(SPRITE_TARGET.start()?, pitch)?;
    // The game truncates the position (ftol).
    let (x0, y0) = (x as i32, y as i32);
    let clip = [SPRITE_CLIP.left().get(), SPRITE_CLIP.top().get(), SPRITE_CLIP.right().get(), SPRITE_CLIP.bottom().get()];
    // The letter's cell: its top where its baseline's row lies the font's baseline above.
    let cell_y = y0 + (l.baseline().get() - l.top().get() + 1) - baseline as i32;
    let mut under = Vec::new();
    for py in y0.max(clip[1])..(y0 + h).min(clip[3] + 1) {
        for px in x0.max(clip[0])..(x0 + w).min(clip[2] + 1) {
            let was = SPRITE_TARGET.pixel(px, py)?.get();
            under.push(((px - x0) as i16, (py - cell_y) as i16, px, py, was));
        }
    }
    let advance = l.advance().get() + font.spacing().get();
    let letter = Letter {
        x: x0 + column,
        y: cell_y + row,
        width: advance + 1,
        height: h,
        clip: [clip[0] + column, clip[1] + row, clip[2] + column, clip[3] + row],
        font: id,
        code: code as u8,
        char,
        colour: 0,
        limit: limit_at(x0, y0).saturating_add(column),
    };
    Some((letter, (panel, pitch), under))
}

/// The rows of the scaled panel's own picture (a 480-row screen).
const PANEL_ROWS: u32 = 480;

/// The scaled panel's own picture while the game draws the panel into it (widescreen.rs,
/// `draw_scaled`): its first pixel, the bytes a row, its pixels before (what the interface
/// sprites taken out of it get back, render/pictures.rs) and whether it is left unread
/// (`panel_unread`).
static PANEL: Mutex<Option<(bridge::renderer::Pixels, u32, Vec<u16>, bool)>> = Mutex::new(None);

/// Whether the scaled panel's picture is being drawn and left unread: with the interface's
/// sprites on the GPU all of it is pictures and letters the window draws (render/pictures.rs),
/// as in the location's interface pass.
pub fn panel_unread() -> bool {
    PANEL.lock().unwrap().as_ref().is_some_and(|p| p.3)
}

/// The letters drawn into the scaled panel's picture since `panel_begin`.
static PANEL_DRAWN: Mutex<Vec<Drawn>> = Mutex::new(Vec::new());

/// The game starts drawing the panel into its own picture (`room`, `pitch`-byte rows of 480):
/// its letters are noted apart (widescreen.rs, `draw_scaled`).
pub fn panel_begin(room: bridge::renderer::Pixels, pitch: u32) -> bool {
    let unread = crate::render::pictures::interface_enabled() && !crate::state().check_interface_lock;
    let before = if unread { Vec::new() } else { room.with_slice((pitch / 2 * PANEL_ROWS) as usize, |p| p.to_vec()) };
    *PANEL.lock().unwrap() = Some((room, pitch, before, unread));
    crate::render::pictures::panel_begin();
    PANEL_DRAWN.lock().unwrap().clear();
    unread
}

/// The game has drawn the panel into its own picture: its letters and portraits
/// (render/pictures.rs) that nothing drew over are taken out of it (as `Shown::unlock` does for
/// a twin) and returned, in the picture's pixels, for the window to draw over the panel's layer.
///
/// Also returns the picture without the letters, with the sprites (what the frame keeps under
/// the layer, and shows through its holes).
pub fn panel_end() -> (Shown, Vec<u16>) {
    let Some((room, pitch, before, unread)) = PANEL.lock().unwrap().take() else { return (Shown::default(), Vec::new()) };
    let drawn = std::mem::take(&mut *PANEL_DRAWN.lock().unwrap());
    let portraits = crate::render::pictures::take_panel_drawn();
    let columns = (pitch / 2) as usize;
    let mut shown = Shown::default();
    if unread {
        shown.take_all(drawn, portraits, columns, PANEL_ROWS as usize);
        return (shown, Vec::new());
    }
    let inks = letter_inks(&drawn, columns);
    let mut with_sprites = Vec::new();
    let intact = room.with_slice(columns * PANEL_ROWS as usize, |picture| {
        with_sprites = picture.to_vec();
        let at = |i: usize| before.get(i).copied().unwrap_or(0);
        let (pictures, intact) = crate::render::pictures::strip(portraits, &inks, picture, columns, at);
        shown.pictures = pictures;
        intact
    });
    // The picture with the letters taken out (each, last first, gives back what was under it).
    for (l, _) in inks.iter().zip(&intact).rev().filter(|(_, ok)| **ok) {
        for &(i, under, _) in &l.ink {
            if let Some(p) = with_sprites.get_mut(i) {
                *p = under;
            }
        }
    }
    for (d, _) in drawn.iter().zip(&intact).filter(|(_, ok)| **ok) {
        shown.letters.push(d.letter);
        shown.ink.push(Ink { order: d.order, at: d.ink.iter().map(|&(dx, dy, _, _)| (dx, dy)).collect() });
    }
    (shown, with_sprites)
}

/// A letter the port drew into the 640 picture itself (render/caption.rs), handed to the renderer
/// as the game's are.
pub fn add_drawn(drawn: Drawn) {
    let mut all = if drawn.panel { PANEL_DRAWN.lock().unwrap() } else { DRAWN.lock().unwrap() };
    if all.len() >= MAX_DRAWN {
        all.clear();
    }
    all.push(drawn);
}

/// Takes the letters drawn into the locked picture, `pitch`-byte rows of `columns` × `rows`
/// pixels (the clip cut to it).
pub fn take_drawn(pitch: u32, columns: usize, rows: usize) -> Vec<Drawn> {
    let all = std::mem::take(&mut *DRAWN.lock().unwrap());
    all.into_iter()
        .filter(|d| d.pitch == pitch)
        .map(|mut d| {
            let c = &mut d.letter.clip;
            *c = [c[0].max(0), c[1].max(0), c[2].min(columns as i32 - 1), c[3].min(rows as i32 - 1)];
            d
        })
        .collect()
}

/// Drops the letters waiting for the renderer (a frame shown without them).
pub fn drop_drawn() {
    DRAWN.lock().unwrap().clear();
    BOXES.lock().unwrap().clear();
}

/// How far a kept letter may lie from the same letter drawn anew, in game pixels, to count as
/// moved (`Shown::unlock`).
const MOVED: i32 = 4;

/// The letters and portraits (render/pictures.rs) a twin shows drawn again.
#[derive(Clone, Default)]
pub struct Shown {
    pub letters: Vec<Letter>,
    pub pictures: Vec<crate::render::pictures::Picture>,
    /// Each letter's drawing order and pixels.
    ink: Vec<Ink>,
}

/// A letter's place in the drawing order (`pictures::next_order`) and its pixels (from its
/// cell's corner), for `Shown::unlock`.
#[derive(Clone, Default)]
struct Ink {
    order: u64,
    at: Vec<(i16, i16)>,
}

impl Shown {
    /// An Unlock of the twin (`before`: guest memory at the Lock, `after`: now, `columns` wide):
    /// the letters and pictures drawn since (`drawn`, `pictures`) are taken out of `after`
    /// together, last drawn first (`pictures::strip`): a letter something other than a letter or
    /// picture drew over stays in the picture, the rest are kept and drawn by the window in the
    /// game's order. Then a kept letter most of whose pixels the game wrote again is dropped,
    /// and the kept pictures lose the pixels written since (`pictures::keep`).
    pub fn unlock(&mut self, drawn: Vec<Drawn>, pictures: Vec<crate::render::pictures::Drawn>, before: &[u16], after: &mut [u16], columns: usize) {
        let inks = letter_inks(&drawn, columns);
        let pictures = crate::render::pictures::takeable(pictures, before, after);
        let (pictures, intact) = crate::render::pictures::strip(pictures, &inks, after, columns, |at| before[at]);
        let index = |l: &Letter, dx: i16, dy: i16| (l.y + dy as i32) as usize * columns + (l.x + dx as i32) as usize;
        // Kept letters most of whose pixels the game wrote since go: it erased them, drew them
        // again (then they come back among `drawn`) or covered them. One partly covered later
        // stays whole over what covers it (a tooltip's icon over a stack count's edge): the twin
        // no longer has its pixel letter, so dropped it would vanish.
        let changed = |l: &Letter, ink: &Ink| {
            let written = ink.at.iter().filter(|&&(dx, dy)| {
                let i = index(l, dx, dy);
                before.get(i) != after.get(i)
            });
            before.len() != after.len() || written.count() * 2 > ink.at.len()
        };
        let mut k = 0;
        while k < self.letters.len() {
            if changed(&self.letters[k], &self.ink[k]) {
                self.letters.remove(k);
                self.ink.remove(k);
            } else {
                k += 1;
            }
        }
        // A letter drawn again where it was replaces the kept one, so each is drawn once and in
        // the game's order (a shadow under its text); so does one drawn a few pixels from it,
        // the same letter moved (the credits scroll a pixel a frame: most of the kept letter's
        // pixels lie under the moved one, so it doesn't count as written over, and its edge
        // showed under the new one).
        let moved = |l: &Letter, d: &Letter| {
            l.font == d.font && l.char == d.char && l.colour == d.colour && (l.x - d.x).abs() <= MOVED && (l.y - d.y).abs() <= MOVED
        };
        let new: Vec<&Drawn> = drawn.iter().zip(&intact).filter(|(_, ok)| **ok).map(|(d, _)| d).collect();
        let mut k = 0;
        while k < self.letters.len() {
            if new.iter().any(|d| self.letters[k] == d.letter || moved(&self.letters[k], &d.letter)) {
                self.letters.remove(k);
                self.ink.remove(k);
            } else {
                k += 1;
            }
        }
        for d in new {
            self.letters.push(d.letter);
            self.ink.push(Ink { order: d.order, at: d.ink.iter().map(|&(dx, dy, _, _)| (dx, dy)).collect() });
        }
        crate::render::pictures::keep(&mut self.pictures, pictures, before, after, columns);
    }

    /// The location's interface pass drawn without its picture being read (renderer.rs,
    /// `interface_blind`): the letters and pictures drawn since (`drawn`, `pictures`; the
    /// picture `columns` × `rows`) are all the window's, whole, in their order.
    pub fn take_all(&mut self, drawn: Vec<Drawn>, pictures: Vec<crate::render::pictures::Drawn>, columns: usize, rows: usize) {
        for d in drawn {
            self.letters.push(d.letter);
            self.ink.push(Ink { order: d.order, at: d.ink.iter().map(|&(dx, dy, _, _)| (dx, dy)).collect() });
        }
        self.pictures.extend(crate::render::pictures::take_all(pictures, columns, rows));
    }

    /// Letter `k`'s place in the drawing order (`pictures::next_order`): the window draws the
    /// letters and pictures in it.
    pub fn letter_order(&self, k: usize) -> u64 {
        self.ink.get(k).map_or(0, |i| i.order)
    }

    /// `letters` the port draws itself, in a frame's pixels (render/caption.rs).
    pub fn of(letters: Vec<Letter>) -> Shown {
        Shown { ink: vec![Ink::default(); letters.len()], letters, pictures: Vec::new() }
    }

    /// Nothing to draw again.
    pub fn is_empty(&self) -> bool {
        self.letters.is_empty() && self.pictures.is_empty()
    }

    /// The game drew a new interface or the twin anew: no letter or portrait is shown any more.
    pub fn clear(&mut self) {
        self.letters.clear();
        self.pictures.clear();
        self.ink.clear();
    }
}

/// The letters `drawn` as `pictures::strip` takes them: their pixels' places in a picture
/// `columns` wide.
fn letter_inks(drawn: &[Drawn], columns: usize) -> Vec<crate::render::pictures::LetterInk> {
    let index = |l: &Letter, dx: i16, dy: i16| (l.y + dy as i32) as usize * columns + (l.x + dx as i32) as usize;
    drawn
        .iter()
        .map(|d| crate::render::pictures::LetterInk { order: d.order, ink: d.ink.iter().map(|&(dx, dy, under, written)| (index(&d.letter, dx, dy), under, written)).collect() })
        .collect()
}

/// A letter as the window draws it: where its bitmap goes in the window (whole pixels from the
/// drawable's corner) and the clip.
pub struct Placed {
    /// The bitmap's corner in the window (pixels), before clipping.
    pub x: i32,
    pub y: i32,
    /// The clip rectangle in the window (pixels, x0, y0, x1, y1 exclusive).
    pub clip: [i32; 4],
}

/// A letter's bitmap at a size: its pixels (B, G, R, A, `width` × `height`: a replacement's
/// white, to take the letter's colour, shaded for a bevel) and the offset of its
/// corner from the pen's position on the baseline.
pub struct Bitmap {
    pub width: usize,
    pub height: usize,
    pub left: i32,
    pub top: i32,
    pub bgra: Vec<u8>,
}

/// White pixels of coverage `coverage`, as a bitmap's.
fn white(coverage: &[u8]) -> Vec<u8> {
    coverage.iter().flat_map(|&a| [255, 255, 255, a]).collect()
}

/// The size of a replacement font for a pixel font of `metrics` at `scale` window pixels a game
/// pixel: between the sizes that make its capitals and its small letters as tall as the pixel
/// font's (the geometric mean), as their proportions differ; `metrics.width` times as wide.
fn px_scale(face: &FontRef<'static>, metrics: Metrics, scale: f32) -> Option<ab_glyph::PxScale> {
    // The H (a font of digits: the 0) and x stand on the baseline: their bounds' heights are
    // the capitals' and the small letters' (in font units).
    let height = |c: char| face.outline(face.glyph_id(c)).map(|o| (o.bounds.max.y - o.bounds.min.y).abs()).filter(|&h| h > 0.0);
    let (cap, x) = (height(if metrics.digits { '0' } else { 'H' })?, height('x')?);
    let units = if metrics.x_height > 0.0 { (metrics.cap_height / cap * metrics.x_height / x).sqrt() } else { metrics.cap_height / cap };
    let size = units * scale * face.height_unscaled();
    Some(ab_glyph::PxScale { x: size * metrics.width, y: size })
}

/// Character `char` of pixel font `font`'s replacement at `scale` window pixels a game
/// pixel, as a bitmap; None for a character without one or nothing to draw (a space).
pub fn rasterize(font: u8, metrics: Metrics, scale: f32, char: char) -> Option<Bitmap> {
    let face = face(font)?;
    let mut px = px_scale(face, metrics, scale)?;
    let drawn = glyph(font, face, char);
    if drawn != face.glyph_id(char) {
        // Another character's glyph, as tall as the character's own (an I for a 1).
        let height = |id: ab_glyph::GlyphId| face.outline(id).map(|o| (o.bounds.max.y - o.bounds.min.y).abs()).filter(|&h| h > 0.0);
        if let (Some(own), Some(other)) = (height(face.glyph_id(char)), height(drawn)) {
            px.y *= own / other;
        }
    }
    let id = drawn.with_scale_and_position(px, ab_glyph::point(0.0, 0.0));
    let outlined = face.outline_glyph(id)?;
    let bounds = outlined.px_bounds();
    let (width, height) = (bounds.width() as usize, bounds.height() as usize);
    if width == 0 || height == 0 {
        return None;
    }
    let mut coverage = vec![0u8; width * height];
    outlined.draw(|x, y, c| {
        if let Some(v) = coverage.get_mut(y as usize * width + x as usize) {
            *v = (c.clamp(0.0, 1.0) * 255.0).round() as u8;
        }
    });
    let bold = REPLACEMENTS[font as usize].as_ref().map_or(0.0, |r| r.bold) * scale;
    let (width, coverage) = if bold > 0.0 { embolden(&coverage, width, height, bold) } else { (width, coverage) };
    let shaded = REPLACEMENTS[font as usize].as_ref().is_some_and(|r| r.shaded);
    let bgra = if shaded { bevel(&coverage, width, height, scale) } else { white(&coverage) };
    Some(Bitmap { width, height, left: bounds.min.x as i32, top: bounds.min.y as i32, bgra })
}

/// Coverage `coverage` (`width` × `height`, at `scale` window pixels a game pixel) shaded as the
/// game's sprite digits are: their strokes about three pixels wide, lit from the top left (the
/// side facing it about 1.15 times the middle's brightness, the other about 0.75; the letter's
/// colour is about 1.1 times the middle's). The slope of the coverage blurred over about a
/// stroke's width says which way each pixel faces.
fn bevel(coverage: &[u8], width: usize, height: usize, scale: f32) -> Vec<u8> {
    let r = (scale * 1.5).round().max(1.0) as i32;
    let at = |x: i32, y: i32| if x >= 0 && y >= 0 && (x as usize) < width && (y as usize) < height { coverage[y as usize * width + x as usize] as f32 / 255.0 } else { 0.0 };
    // A box blur, across then down.
    let mut across = vec![0.0f32; width * height];
    for y in 0..height as i32 {
        for x in 0..width as i32 {
            across[y as usize * width + x as usize] = (-r..=r).map(|d| at(x + d, y)).sum::<f32>() / (2 * r + 1) as f32;
        }
    }
    let a = |x: i32, y: i32| if x >= 0 && y >= 0 && (x as usize) < width && (y as usize) < height { across[y as usize * width + x as usize] } else { 0.0 };
    let mut blur = vec![0.0f32; width * height];
    for y in 0..height as i32 {
        for x in 0..width as i32 {
            blur[y as usize * width + x as usize] = (-r..=r).map(|d| a(x, y + d)).sum::<f32>() / (2 * r + 1) as f32;
        }
    }
    let b = |x: i32, y: i32| if x >= 0 && y >= 0 && (x as usize) < width && (y as usize) < height { blur[y as usize * width + x as usize] } else { 0.0 };
    // The light comes from the left, a little from above (unit vector).
    let (lx, ly) = (-0.8f32, -0.6f32);
    let mut out = Vec::with_capacity(width * height * 4);
    for y in 0..height as i32 {
        for x in 0..width as i32 {
            // The way out of the stroke (down the slope), in coverage a stroke's width.
            let (gx, gy) = ((b(x + 1, y) - b(x - 1, y)) * r as f32, (b(x, y + 1) - b(x, y - 1)) * r as f32);
            let facing = (-(gx * lx + gy * ly)).clamp(-1.0, 1.0);
            let shade = (0.9 + facing * if facing > 0.0 { 0.15 } else { 0.25 }).clamp(0.0, 1.0);
            let v = (shade * 255.0).round() as u8;
            out.extend_from_slice(&[v, v, v, coverage[y as usize * width + x as usize]]);
        }
    }
    out
}

/// `coverage` (`width` × `height`) smeared `by` pixels to the right: each pixel the most of
/// those within that distance on its left, the last fraction weighted. Its new width and
/// coverage.
fn embolden(coverage: &[u8], width: usize, height: usize, by: f32) -> (usize, Vec<u8>) {
    let whole = by.floor() as usize;
    let part = by - whole as f32;
    let wider = width + whole + usize::from(part > 0.0);
    let at = |x: isize, y: usize| if x >= 0 && (x as usize) < width { coverage[y * width + x as usize] as f32 } else { 0.0 };
    let mut out = vec![0u8; wider * height];
    for y in 0..height {
        for x in 0..wider {
            let mut v = (0..=whole).map(|k| at(x as isize - k as isize, y)).fold(0.0, f32::max);
            v = v.max(at(x as isize - whole as isize - 1, y) * part);
            out[y * wider + x] = v.round() as u8;
        }
    }
    (wider, out)
}

/// Letter `l`'s bitmap at `scale` window pixels a game pixel, `narrow` times its font's width
/// (`pens`): its replacement's character.
pub fn bitmap(l: &Letter, scale: f32, narrow: f32) -> Option<Bitmap> {
    let metrics = metrics(l.font)?;
    rasterize(l.font, Metrics { width: metrics.width * narrow, ..metrics }, scale, l.char)
}

/// Where each letter's pen starts across, in game pixels: each run of letters (of one font, side
/// by side on one line as `draw_text` sets them: the next one's cell starts a pixel before the
/// last one's ends; spaces included) is set with the replacement font's own advances and
/// kerning, evenly fitted to the pixel run's width, so a line starts and ends where the game's
/// does. The replacement is drawn at the pixel font's width (`width_ratio`), so the fit stays
/// near 1. Centred letter by letter in the pixel font's cells, narrow letters (ll, i) stood too
/// close to their neighbours; words fitted one by one squeezed Jura's letters together, or
/// left uneven spaces between words. None for a letter of a font without a replacement or
/// metrics; else the pen and how much narrower than the font's width the run is drawn.
pub fn pens(letters: &[Letter]) -> Vec<Option<(f32, f32)>> {
    let mut pens = vec![None; letters.len()];
    let mut start = 0;
    while start < letters.len() {
        let first = letters[start];
        let mut end = start + 1;
        while end < letters.len() {
            let (prev, next) = (letters[end - 1], letters[end]);
            // Side by side: the next cell starts where `draw_text`'s advance puts it, a pixel
            // more or less (a text drawn with other spacing).
            let gap = next.x - (prev.x + prev.width - 1);
            if next.font != first.font || next.y != first.y || !(-1..=1).contains(&gap) {
                break;
            }
            end += 1;
        }
        if let (Some(face), Some(metrics)) = (face(first.font), metrics(first.font)) {
            // Advances at 1 window pixel a game pixel: the font's proportions don't depend on it.
            if let Some(px) = px_scale(face, metrics, 1.0) {
                let scaled = face.as_scaled(px);
                let word = &letters[start..end];
                let mut at = Vec::with_capacity(word.len());
                let mut pen = 0.0;
                for (k, l) in word.iter().enumerate() {
                    let id = glyph(l.font, face, l.char);
                    if k > 0 {
                        pen += scaled.kern(glyph(l.font, face, word[k - 1].char), id);
                    }
                    at.push(pen);
                    pen += scaled.h_advance(id);
                }
                // A run much wider than the pixel one (narrow pixel digits and points: a badge's
                // "Poz.14" against its cell's edge) is drawn narrower, in steps of 5 %, down to
                // 0.7; then the advances are stretched or squeezed evenly to the pixel run's
                // width (its last letter's advance less the overlap), within reason; what
                // remains is shared by either side.
                let last = word[word.len() - 1];
                let span = (last.x + last.width - 1 - first.x) as f32;
                let need = if pen > 0.0 { span / pen } else { 1.0 };
                let narrow = if need < 0.95 { ((need / 0.05).round() * 0.05).max(0.7) } else { 1.0 };
                let pen = pen * narrow;
                let fit = if pen > 0.0 { (span / pen).clamp(0.9, 1.15) } else { 1.0 };
                let mut left = first.x as f32 + (span - pen * fit) / 2.0;
                // In an item's picture: the last letter's ink kept inside its right edge, and
                // no further right than the pixel run's (a wider run grew both ways).
                let limit = word.iter().map(|l| l.limit).min().unwrap_or(i32::MAX);
                let limit = if limit < i32::MAX { limit.min(first.x + span as i32) } else { limit };
                if let (true, Some(&a), Some(l)) = (limit < i32::MAX, at.last(), word.last()) {
                    let id = glyph(l.font, face, l.char);
                    if let Some(o) = face.outline(id) {
                        let right = left + (a + o.bounds.max.x * scaled.h_scale_factor()) * narrow * fit;
                        left -= (right - (limit + 1) as f32).max(0.0);
                    }
                }
                for (k, a) in at.into_iter().enumerate() {
                    pens[start + k] = Some((left + a * narrow * fit, narrow));
                }
            }
        }
        start = end;
    }
    pens
}

/// Where letter `l` goes in the window: the frame's rectangle starts at (`left`, `top`) and has
/// `scale` window pixels a game pixel; its pen starts at `pen` game pixels across (`pens`), on
/// the pixel letter's baseline. None for a letter of a font without metrics.
pub fn place(l: &Letter, pen: f32, left: f32, top: f32, scale: f32, bitmap: &Bitmap) -> Option<Placed> {
    let baseline = metrics(l.font)?.baseline;
    let pen_x = left + pen * scale;
    let pen_y = top + (l.y as f32 + baseline) * scale;
    let clip = [
        (left + l.clip[0] as f32 * scale).round() as i32,
        (top + l.clip[1] as f32 * scale).round() as i32,
        (left + (l.clip[2] + 1) as f32 * scale).round() as i32,
        (top + (l.clip[3] + 1) as f32 * scale).round() as i32,
    ];
    Some(Placed { x: pen_x.round() as i32 + bitmap.left, y: pen_y.round() as i32 + bitmap.top, clip })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The dialogue font's measures (02_dialog: H on rows 2-12, x on 6-12 of 18).
    const DIALOG: Metrics = Metrics { baseline: 13.0, cap_height: 11.0, x_height: 7.0, width: 0.8, digits: false };

    #[test]
    fn replacements_draw_letters_about_as_tall_as_the_pixel_fonts() {
        for scale in [1.0, 2.25, 3.0, 4.5] {
            let b = rasterize(1, DIALOG, scale, 'H').expect("an H");
            let tall = b.height as f32 / scale;
            assert!((tall - DIALOG.cap_height).abs() <= 1.5, "H {tall} game pixels tall at {scale}");
            assert_eq!(b.top + b.height as i32, 0, "H stands on the baseline at {scale}");
        }
        assert!(rasterize(1, DIALOG, 3.0, ' ').is_none(), "a space draws nothing");
        assert!(rasterize(1, DIALOG, 3.0, 'ż').is_some(), "Polish letters");
        assert!(rasterize(1, DIALOG, 3.0, 'Ж').is_some(), "Russian letters");
    }

    #[test]
    fn replacements_have_the_letters_of_every_release() {
        let letters = ('!'..='~').chain('À'..='ÿ').chain("ąćęłńóśźżĄĆĘŁŃÓŚŹŻ".chars()).chain('А'..='я').chain(['Ё', 'ё']);
        // The captions' font draws only the captions' texts (render/caption.rs tests those).
        for font in (0..FONTS).filter(|&f| f != CAPTION) {
            let Some(face) = face(font) else { continue };
            // 02_HP has only digits; TT2020 (the credits) lacks Ð, Ø and ø, which the Polish
            // release's credits.inf doesn't have (a letter without a glyph stays the game's).
            let lacks: &[char] = if font == 0 { &['×', '÷', 'Ð', 'Ø', 'ø'] } else { &['×', '÷'] };
            let needed: Vec<char> = if font == SPRITE + 1 { ('0'..='9').collect() } else { letters.clone().filter(|c| !lacks.contains(c)).collect() };
            for c in needed {
                assert_ne!(face.glyph_id(c).0, 0, "font {font} lacks {c}");
            }
        }
    }
}

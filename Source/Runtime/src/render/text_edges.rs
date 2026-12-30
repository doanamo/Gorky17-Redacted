//! The 3D text's letters with sharp, smooth edges at any size (Direct3D on Metal;
//! `--no-crisp-text` for the game's own). The game draws its "3D" fonts (the battle's
//! floating texts and turn texts, `3d_msg`; the menus, `3d_menu`) one character at a time as a
//! textured square (`draw_menu_char`, f_0047abe0, through `draw_sprite`). A font with alpha
//! (ARGB 4444: letters about 25 texels tall, a white fill inside a grey outline about a texel wide,
//! the shape in alpha with an antialiased edge) gets its shape from that alpha, which MetalFX
//! doesn't upscale (render/textures/upscale.rs): magnified (a turn text at scale 1.5 on a 4x window is
//! about 6 screen pixels a texel) its edges showed as blurred steps, and the outline as a soft band
//! of uneven width.
//!
//! **The change:** while `draw_menu_char` runs (a replacement hook around the original), the
//! texture the renderer draws with is marked a font (render/renderer.rs, `TextureCopies::font`).
//! For it (`font_fields`) we make two signed distance fields, `SCALE` times as large as the
//! texture: the shape and the fill (the shape less the outline's width, measured where the
//! texels' white fill meets their outline), and measure the font's fill and outline colours. The
//! shader (`fragment_3d`, `texture_alpha` 3) draws each field's zero level as an edge one screen
//! pixel wide, whatever the magnification, the outline between them in its colour: clean edges
//! and an outline of even width.
//!
//! **Oswald's letters** (`--no-battle-text-font` for the game's shapes): traced from 25 texels
//! and 16 alpha levels, the game's letters kept their steps on diagonals and curves however
//! smooth the edge drawn ("z", "w"). So the shape in each character's cell (the font's table,
//! `MenuFontCell`) is Oswald's letter, a condensed grotesque like the game's, drawn into the cell
//! at the size and place of the game's letter (`glyph_field`); the outline's width and the
//! colours still come from the texels, and a cell Oswald can't fill keeps the game's shape.
//!
//! **Made ahead:** the fields take some tens of milliseconds on all cores (`Performance.md`,
//! "Hitches"; several times that on one, a stall at the first damage number of a battle). The game makes its fonts with `menu_font_new` (`3d_msg` at its
//! start-up load, `3d_menu` with the main menu), each with two textures that `set_texture` only
//! loads at their first use. Our hook on it notes the textures and starts their fields at once
//! (`precache_fonts`), loading the textures with the game's own loader as that first use would;
//! every loading screen does the same for any not made yet. The renderer keeps the fields by
//! the texels' hash for the whole run (render/renderer.rs, `Renderer::fonts`).

use ab_glyph::{Font, FontRef, GlyphId, PxScale, VariableFont, point};
use bridge::canvas::{MenuFont, draw_menu_char, menu_font_new};
use bridge::renderer::{TEXTURE_SLOT_COUNT, TEXTURE_SLOTS, TextureRecord, texture_load};
use bridge::{Flow, GameStr};
use std::sync::{Mutex, OnceLock};
use std::sync::atomic::{AtomicBool, Ordering};

/// The font textures `menu_font_new` loaded: number, file name (a slot freed or given to
/// another texture since is skipped) and the cells the font draws from it.
static FONT_TEXTURES: Mutex<Vec<(u32, String, Vec<Cell>)>> = Mutex::new(Vec::new());

/// A character's cell in a font texture (`MenuFontCell`): the character it draws (in the
/// release's code page) and the texels its square shows, `x .. x + width`, `y .. y + height`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cell {
    pub char: char,
    pub x: usize,
    pub y: usize,
    pub width: usize,
    pub height: usize,
}

/// The sharp edges are on: Direct3D on Metal, not `--no-crisp-text`.
fn enabled() -> bool {
    !crate::state().original_text_edges && crate::state().direct3d
}

/// Hook on `menu_font_new` (f_0047ad40: the font object; name, 256, 256, size): runs the
/// original, notes the font's two textures and starts their fields.
pub fn font_new(this: MenuFont, name: GameStr, width: u32, height: u32, size: i32) -> Flow<MenuFont> {
    if !enabled() {
        return Flow::RunOriginal;
    }
    let font = menu_font_new::original(this, name, width, height, size);
    {
        let mut fonts = FONT_TEXTURES.lock().expect("font textures");
        for number in [this.first_texture().get(), this.second_texture().get()] {
            if let Some(name) = slot_name(number) {
                if !fonts.iter().any(|(n, s, _)| (*n, s) == (number, &name)) {
                    fonts.push((number, name, cells(this, number)));
                }
            }
        }
    }
    precache_fonts();
    Flow::Done(font)
}

/// The cells `font` draws its characters from in texture `number`, those of characters the
/// release's code page has (none with `--no-battle-text-font`: the fields follow the game's
/// letters).
fn cells(font: MenuFont, number: u32) -> Vec<Cell> {
    let state = crate::state();
    if state.original_battle_font {
        return Vec::new();
    }
    let (texture_width, texture_height) = (font.texture_width().get() as usize, font.texture_height().get() as usize);
    (0..=255u8)
        .filter_map(|code| {
            let cell = font.cell(code as u32);
            let char = state.texts.character(code).filter(|&c| c != ' ')?;
            let (x, y) = (cell.x().get() as usize, cell.y().get() as usize);
            let (width, height) = (cell.width().get() as usize, cell.height().get() as usize);
            let inside = width > 0 && height > 0 && x + width <= texture_width && y + height <= texture_height;
            (cell.texture().get() == number && inside).then_some(Cell { char, x, y, width, height })
        })
        .collect()
}

/// A texture slot's record; None for no texture or an empty slot.
fn slot(number: u32) -> Option<TextureRecord> {
    if number >= TEXTURE_SLOT_COUNT {
        return None;
    }
    TEXTURE_SLOTS.slot(number).get()
}

/// A texture slot's file name; None for no texture or an empty slot.
pub fn slot_name(number: u32) -> Option<String> {
    let name = slot(number)?.name().get()?;
    Some(String::from_utf8_lossy(&name.to_bytes().into_iter().take(260).collect::<Vec<u8>>()).into_owned())
}

/// The file name of the texture in the surface at `surface`.
pub fn surface_name(surface: u32) -> Option<String> {
    let textures = &crate::state().ddraw.textures;
    (0..TEXTURE_SLOT_COUNT).find(|&n| slot(n).is_some_and(|r| textures.get(&r.texture().get()) == Some(&surface))).and_then(slot_name)
}

/// Starts the fields of every font texture noted by `font_new` that the renderer has not yet
/// got (when a font is made, and at each loading screen: `start_loading_animation`). A texture
/// not loaded yet is loaded by the game's `texture_load`, as its first `set_texture` would.
pub fn precache_fonts() {
    if !enabled() {
        return;
    }
    let fonts = FONT_TEXTURES.lock().expect("font textures").clone();
    for (number, name, cells) in fonts {
        if slot_name(number).as_ref() != Some(&name) {
            continue;
        }
        if slot(number).is_some_and(|r| r.texture().get() == 0) {
            texture_load(number);
        }
        let texture = slot(number).map_or(0, |r| r.texture().get());
        let dd = &mut crate::state().ddraw;
        let Some(source) = dd.textures.get(&texture).copied().and_then(|s| dd.surface(s)).map(|t| crate::render::renderer::TextureSource {
            surface: t.addr,
            pixels: t.pixels,
            pitch: t.pitch,
            width: t.width,
            height: t.height,
            format: t.format,
            facing_arrow: false,
        }) else {
            continue;
        };
        let count = cells.len();
        if dd.metal.as_mut().is_some_and(|r| r.precache_font(&source, cells)) {
            eprintln!("gorky17: text edges: font texture {name} ({number}): fields started ahead, {count} characters in Oswald");
        }
    }
}

/// How many times larger the distance fields are than the font's texture.
pub const SCALE: usize = 4;
/// The fields are worked out on a grid this many times finer than the texture, then averaged
/// down to `SCALE`.
const FINE: usize = 8;
/// The distances are smoothed by a Gaussian this wide (in texels): it irons out the wobble of
/// the font's 16 alpha levels and the texel grid, rounding sharp corners only slightly.
const SMOOTHING: f32 = 0.35;
/// A field byte holds 128 + 32 × the distance in texels (± 4 texels, 1/32 texel steps).
pub const UNITS_PER_TEXEL: f32 = 32.0;

/// Inside our call of `draw_menu_char`: the texture drawn with is a font's.
static DRAWING: AtomicBool = AtomicBool::new(false);

/// Whether a draw now is a 3D font's character (and the change is on).
pub fn drawing_char() -> bool {
    DRAWING.load(Ordering::Relaxed)
}

/// Hook on `draw_menu_char` (f_0047abe0: the font; x, y, the character, scale, colour, flag; the
/// advance in st0): runs the original with `DRAWING` set. Its result and registers stay as it
/// left them.
pub fn draw_char(this: MenuFont, x: f32, y: f32, character: u32, scale: f32, colour: u32, flag: u32) -> Flow<f64> {
    if !enabled() {
        return Flow::RunOriginal;
    }
    DRAWING.store(true, Ordering::Relaxed);
    let advance = draw_menu_char::original(this, x, y, character, scale, colour, flag);
    DRAWING.store(false, Ordering::Relaxed);
    Flow::Done(advance)
}

/// Puts the calling thread at macOS's utility quality of service: the font fields' workers (a
/// dozen threads for some tens of milliseconds) must not take the cores from the game's thread.
pub fn utility_priority() {
    const QOS_CLASS_UTILITY: u32 = 0x11;
    unsafe extern "C" {
        fn pthread_set_qos_class_self_np(qos_class: u32, relative_priority: i32) -> i32;
    }
    // SAFETY: sets the calling thread's own quality of service.
    unsafe { pthread_set_qos_class_self_np(QOS_CLASS_UTILITY, 0) };
}

/// What the shader needs for a font: the fields (`SCALE` times the texture's size, BGRA words:
/// the shape's distance in alpha, the fill's in red) and the colours (RGB and the mean opacity
/// of the group's visible texels, 0-1).
pub struct FontFields {
    pub texels: Vec<u32>,
    pub fill: [f32; 4],
    pub outline: [f32; 4],
    /// The outline's width in texels.
    pub outline_width: f32,
}

/// A font texture's fields from its texels (`argb`, 0xAARRGGBB, width × height), the shape in
/// the `cells` given from Oswald's letters (`glyph_field`).
pub fn font_fields(argb: &[u32], width: usize, height: usize, cells: &[Cell]) -> FontFields {
    let alpha: Vec<f32> = argb.iter().map(|p| (p >> 24) as f32 / 255.0).collect();
    let rgb = |p: u32| [(p >> 16 & 0xff) as f32 / 255.0, (p >> 8 & 0xff) as f32 / 255.0, (p & 0xff) as f32 / 255.0];
    let luma = |p: u32| {
        let [r, g, b] = rgb(p);
        0.299 * r + 0.587 * g + 0.114 * b
    };
    // The visible texels' brightness falls into two groups: the fill and the outline (two means).
    let visible: Vec<u32> = argb.iter().copied().filter(|p| p >> 24 >= 128).collect();
    let (mut lo, mut hi) = visible.iter().fold((1.0f32, 0.0f32), |(lo, hi), &p| (lo.min(luma(p)), hi.max(luma(p))));
    for _ in 0..16 {
        let mid = (lo + hi) / 2.0;
        let mean = |keep: &dyn Fn(f32) -> bool| {
            let v: Vec<f32> = visible.iter().map(|&p| luma(p)).filter(|&l| keep(l)).collect();
            if v.is_empty() { None } else { Some(v.iter().sum::<f32>() / v.len() as f32) }
        };
        let (l, h) = (mean(&|l| l < mid).unwrap_or(lo), mean(&|l| l >= mid).unwrap_or(hi));
        (lo, hi) = (l, h);
    }
    // Each group's mean colour, and its mean opacity (the outline's texels are partly clear).
    let average = |keep: &dyn Fn(f32) -> bool| {
        let v: Vec<u32> = visible.iter().copied().filter(|&p| keep(luma(p))).collect();
        let n = v.len().max(1) as f32;
        let s = v.iter().fold([0.0; 4], |s, &p| {
            let c = rgb(p);
            [s[0] + c[0], s[1] + c[1], s[2] + c[2], s[3] + (p >> 24) as f32 / 255.0]
        });
        [s[0] / n, s[1] / n, s[2] / n, s[3] / n]
    };
    let mid = (lo + hi) / 2.0;
    let outlined = hi - lo > 0.1;
    let fill = average(&|l| !outlined || l >= mid);
    let outline = if outlined { average(&|l| l < mid) } else { fill };
    // Fillness: 1 in the fill, 0 in the outline and outside.
    let fillness: Vec<f32> = argb
        .iter()
        .map(|&p| if !outlined { (p >> 24) as f32 / 255.0 } else if p >> 24 < 128 { 0.0 } else { ((luma(p) - lo) / (hi - lo)).clamp(0.0, 1.0) })
        .collect();
    // The fields are independent: worked out side by side (each also splits into bands).
    let (shape, filled, glyphs) = std::thread::scope(|s| {
        let shape = s.spawn(|| {
            utility_priority();
            distance_field(&alpha, width, height)
        });
        let glyphs = s.spawn(|| {
            utility_priority();
            glyph_field(&alpha, width, height, cells)
        });
        let filled = distance_field(&fillness, width, height);
        (shape.join().expect("distance field thread"), filled, glyphs.join().expect("glyph field thread"))
    });
    let w = width * SCALE;
    let mut depths: Vec<f32> = (0..filled.len() - 1)
        .filter(|&i| (i + 1) % w != 0 && (filled[i] >= 0.0) != (filled[i + 1] >= 0.0))
        .map(|i| (shape[i] + shape[i + 1]) / 2.0)
        .collect();
    depths.sort_by(f32::total_cmp);
    let outline_width = if outlined { depths.get(depths.len() / 2).copied().unwrap_or(0.0).max(0.0) } else { 0.0 };
    // The outline's width comes from the game's letters; inside the cells with Oswald's letters
    // the shape is theirs.
    let mut shape = shape;
    if let Some((glyphs, replaced)) = glyphs {
        for ((s, g), r) in shape.iter_mut().zip(glyphs).zip(replaced) {
            if r {
                *s = g;
            }
        }
    }
    let filled: Vec<f32> = shape.iter().map(|&d| d - outline_width).collect();
    let byte = |d: f32| (128.0 + d * UNITS_PER_TEXEL).round().clamp(0.0, 255.0) as u32;
    let texels = shape.iter().zip(&filled).map(|(&s, &f)| byte(s) << 24 | byte(f) << 16).collect();
    FontFields { texels, fill, outline, outline_width }
}

/// The signed distance (in texels, positive inside) to `value`'s 0.5 level, `SCALE` times as
/// large as the texture: the values interpolated `FINE` times by Catmull-Rom splines, split at
/// 0.5, the exact Euclidean distances to the other side, smoothed (`SMOOTHING`), then averaged
/// down.
fn distance_field(value: &[f32], width: usize, height: usize) -> Vec<f32> {
    let fine = catmull_rom(value, width, height, FINE);
    let inside: Vec<bool> = fine.iter().map(|&v| v >= 0.5).collect();
    drop(fine);
    field_of(&inside, width, height, SMOOTHING)
}

/// The signed distance (in texels, positive inside) to the edge of `inside` (`FINE` times the
/// texture's width × height), smoothed by `smoothing` texels and averaged down to `SCALE`
/// times the texture's size.
fn field_of(inside: &[bool], width: usize, height: usize, smoothing: f32) -> Vec<f32> {
    let (fw, fh) = (width * FINE, height * FINE);
    let (to_outside, to_inside) = std::thread::scope(|s| {
        let to_outside = s.spawn(|| {
            utility_priority();
            distances(inside, fw, fh, true)
        });
        let to_inside = distances(inside, fw, fh, false);
        (to_outside.join().expect("distance thread"), to_inside)
    });
    // The boundary lies half a fine pixel from the pixels on either side of it.
    let mut field = vec![0f32; fw * fh];
    bands(&mut field, fw, |first, band| {
        for (j, o) in band.iter_mut().enumerate() {
            let i = first * fw + j;
            *o = if inside[i] { to_outside[i] - 0.5 } else { 0.5 - to_inside[i] } / FINE as f32;
        }
    });
    gaussian(&mut field, fw, fh, smoothing * FINE as f32);
    let step = FINE / SCALE;
    let (ow, oh) = (width * SCALE, height * SCALE);
    let mut out = vec![0f32; ow * oh];
    bands(&mut out, ow, |first, band| {
        for (j, o) in band.iter_mut().enumerate() {
            let (y, x) = (first + j / ow, j % ow);
            let mut s = 0.0;
            for dy in 0..step {
                for dx in 0..step {
                    s += field[(y * step + dy) * fw + x * step + dx];
                }
            }
            *o = s / (step * step) as f32;
        }
    });
    out
}

/// Oswald (a variable font, weights 200-700; SIL OFL): a tall, condensed grotesque like the
/// game's battle letters, with Latin's accented letters and Cyrillic (every GOG release).
const OSWALD: &[u8] = include_bytes!("../../../../Data/Fonts/Oswald/Oswald[wght].ttf");
/// Oswald's weight: its letters are the game's whole letters, fill and outline together.
const WEIGHT: f32 = 700.0;
/// A letter of Oswald's narrower than the game's is widened by this part of the difference, up
/// to `MOST_WIDENED` times its width (Oswald's "w" is much narrower: it left a gap in the
/// game's spacing), so its strokes stay about as heavy as the others'.
const WIDEN: f32 = 0.7;
const MOST_WIDENED: f32 = 1.3;
/// Oswald's letters' field is smoothed only over the fine grid's steps (texels).
const GLYPH_SMOOTHING: f32 = 0.1;

fn oswald() -> &'static FontRef<'static> {
    static FACE: OnceLock<FontRef<'static>> = OnceLock::new();
    FACE.get_or_init(|| {
        let mut face = FontRef::try_from_slice(OSWALD).expect("Oswald is a font");
        face.set_variation(b"wght", WEIGHT);
        face
    })
}

/// The game's letter in a cell: the box of its texels at least half opaque (left, top, right,
/// bottom, at the texels' edges); None for an empty cell.
fn ink(alpha: &[f32], width: usize, cell: &Cell) -> Option<[f32; 4]> {
    let mut b: Option<[usize; 4]> = None;
    for y in cell.y..cell.y + cell.height {
        for x in cell.x..cell.x + cell.width {
            if alpha[y * width + x] >= 0.5 {
                b = Some(b.map_or([x, y, x, y], |[x0, y0, x1, y1]| [x0.min(x), y0.min(y), x1.max(x), y1.max(y)]));
            }
        }
    }
    b.map(|[x0, y0, x1, y1]| [x0 as f32, y0 as f32, x1 as f32 + 1.0, y1 as f32 + 1.0])
}

/// The shape's field of Oswald's letters drawn into their cells (`font_fields`), with which of
/// its pixels lie in such a cell; None when no cell gets one. All letters are drawn at one
/// size, as tall and as wide as the game's on the whole (the median over the cells), on one
/// baseline (the median of where each game letter's box puts it), each centred across its game
/// letter's box, narrowed where it would be wider and widened a little where narrower (`WIDEN`). A cell keeps the game's letter if it is
/// empty, Oswald lacks its character, or another character shares it.
fn glyph_field(alpha: &[f32], width: usize, height: usize, cells: &[Cell]) -> Option<(Vec<f32>, Vec<bool>)> {
    let face = oswald();
    let same_place = |a: &Cell, b: &Cell| (a.x, a.y, a.width, a.height) == (b.x, b.y, b.width, b.height);
    // Each letter: its cell, the game's box and Oswald's (font units, y up).
    let letters: Vec<(Cell, [f32; 4], GlyphId, [f32; 4])> = cells
        .iter()
        .filter(|c| cells.iter().filter(|o| same_place(c, o)).count() == 1)
        .filter_map(|c| {
            let ink = ink(alpha, width, c)?;
            let id = face.glyph_id(c.char);
            let b = face.outline(id).filter(|_| id.0 != 0)?.bounds;
            let g = [b.min.x.min(b.max.x), b.min.y.min(b.max.y), b.min.x.max(b.max.x), b.min.y.max(b.max.y)];
            (g[2] > g[0] && g[3] > g[1]).then_some((*c, ink, id, g))
        })
        .collect();
    if letters.is_empty() {
        return None;
    }
    let median = |mut v: Vec<f32>| {
        v.sort_by(f32::total_cmp);
        v[v.len() / 2]
    };
    // Texels per font unit, across and down.
    let across = median(letters.iter().map(|(_, i, _, g)| (i[2] - i[0]) / (g[2] - g[0])).collect());
    let down = median(letters.iter().map(|(_, i, _, g)| (i[3] - i[1]) / (g[3] - g[1])).collect());
    // The baseline in texels below a cell's top: by the game box's top and by its bottom.
    let baseline = median(letters.iter().map(|(c, i, _, g)| (i[1] + g[3] * down + i[3] + g[1] * down) / 2.0 - c.y as f32).collect());
    let fw = width * FINE;
    let mut inside = vec![false; fw * height * FINE];
    let (sw, sh) = (width * SCALE, height * SCALE);
    let mut replaced = vec![false; sw * sh];
    let (fine, units) = (FINE as f32, face.height_unscaled());
    for (c, i, id, g) in &letters {
        let fits = (i[2] - i[0]) / (g[2] - g[0]);
        let across = if fits < across { fits } else { (across + (fits - across) * WIDEN).min(across * MOST_WIDENED) };
        let origin = point(fine * ((i[0] + i[2]) / 2.0 - (g[0] + g[2]) / 2.0 * across), fine * (c.y as f32 + baseline));
        let glyph = id.with_scale_and_position(PxScale { x: fine * across * units, y: fine * down * units }, origin);
        let Some(outlined) = face.outline_glyph(glyph) else { continue };
        let b = outlined.px_bounds();
        let (x0, y0, x1, y1) = ((c.x * FINE) as i64, (c.y * FINE) as i64, ((c.x + c.width) * FINE) as i64, ((c.y + c.height) * FINE) as i64);
        outlined.draw(|x, y, coverage| {
            let (x, y) = (b.min.x as i64 + x as i64, b.min.y as i64 + y as i64);
            if coverage >= 0.5 && (x0..x1).contains(&x) && (y0..y1).contains(&y) {
                inside[y as usize * fw + x as usize] = true;
            }
        });
        for y in c.y * SCALE..(c.y + c.height) * SCALE {
            replaced[y * sw + c.x * SCALE..][..c.width * SCALE].fill(true);
        }
    }
    Some((field_of(&inside, width, height, GLYPH_SMOOTHING), replaced))
}

/// Runs `f(first_row, rows)` over `data`'s rows (`row_len` values each) split into one band of
/// whole rows per core, each on its own thread: the font's fields are 2048² values, worked out
/// the first time a character is drawn, so the time it takes is a hitch in the game.
fn bands<T: Send>(data: &mut [T], row_len: usize, f: impl Fn(usize, &mut [T]) + Sync) {
    let rows = data.len() / row_len.max(1);
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get()).min(rows);
    if cores <= 1 || data.len() < 1 << 16 {
        f(0, data);
        return;
    }
    let per = rows.div_ceil(cores);
    std::thread::scope(|s| {
        for (i, band) in data.chunks_mut(per * row_len).enumerate() {
            let f = &f;
            s.spawn(move || {
                utility_priority();
                f(i * per, band)
            });
        }
    });
}

/// `value` (width × height) interpolated `factor` times larger by Catmull-Rom splines, clamped
/// at the borders. The spline passes through the texels' values, so its 0.5 level runs through
/// the same places as bilinear's, but bends smoothly between them.
fn catmull_rom(value: &[f32], width: usize, height: usize, factor: usize) -> Vec<f32> {
    let (ow, oh) = (width * factor, height * factor);
    let taps = |out: usize| -> Vec<(isize, [f32; 4])> {
        (0..out)
            .map(|o| {
                let p = (o as f32 + 0.5) / factor as f32 - 0.5;
                let i = p.floor();
                let t = p - i;
                let (t2, t3) = (t * t, t * t * t);
                (i as isize - 1, [(-t3 + 2.0 * t2 - t) / 2.0, (3.0 * t3 - 5.0 * t2 + 2.0) / 2.0, (-3.0 * t3 + 4.0 * t2 + t) / 2.0, (t3 - t2) / 2.0])
            })
            .collect()
    };
    let at = |v: isize, n: usize| v.clamp(0, n as isize - 1) as usize;
    let (cols, rows) = (taps(ow), taps(oh));
    let mut across = vec![0f32; ow * height];
    bands(&mut across, ow, |first, band| {
        for (j, o) in band.chunks_exact_mut(ow).enumerate() {
            let row = &value[(first + j) * width..(first + j + 1) * width];
            for (x, (start, w)) in cols.iter().enumerate() {
                o[x] = (0..4).map(|k| w[k] * row[at(start + k as isize, width)]).sum();
            }
        }
    });
    let mut out = vec![0f32; ow * oh];
    bands(&mut out, ow, |first, band| {
        for (j, o) in band.chunks_exact_mut(ow).enumerate() {
            let (start, w) = &rows[first + j];
            for (x, v) in o.iter_mut().enumerate() {
                *v = (0..4).map(|k| w[k] * across[at(start + k as isize, height) * ow + x]).sum();
            }
        }
    });
    out
}

/// For every pixel, the Euclidean distance to the nearest pixel where `inside` is `!from_inside`
/// (Felzenszwalb and Huttenlocher's exact transform: columns, then rows). Large where none.
/// The columns are worked on as the rows of a transposed copy (contiguous, one band per core).
fn distances(inside: &[bool], w: usize, h: usize, from_inside: bool) -> Vec<f32> {
    const FAR: f32 = 1e12;
    let mut t = vec![0f32; w * h]; // t[x * h + y]
    bands(&mut t, h, |first, band| {
        let mut out = vec![0f32; h];
        let mut scratch = Scratch::new(h);
        for (j, column) in band.chunks_exact_mut(h).enumerate() {
            let x = first + j;
            for (y, v) in column.iter_mut().enumerate() {
                *v = if inside[y * w + x] == from_inside { FAR } else { 0.0 };
            }
            squared_distances(column, &mut out, &mut scratch);
            column.copy_from_slice(&out);
        }
    });
    let mut d = vec![0f32; w * h];
    bands(&mut d, w, |first, band| {
        let mut out = vec![0f32; w];
        let mut line = vec![0f32; w];
        let mut scratch = Scratch::new(w);
        for (j, row) in band.chunks_exact_mut(w).enumerate() {
            let y = first + j;
            for (x, v) in line.iter_mut().enumerate() {
                *v = t[x * h + y];
            }
            squared_distances(&line, &mut out, &mut scratch);
            for (o, v) in row.iter_mut().zip(&out) {
                *o = v.sqrt();
            }
        }
    });
    d
}

/// The 1D transform's working arrays, made once per band.
struct Scratch {
    v: Vec<usize>,
    z: Vec<f32>,
}

impl Scratch {
    fn new(n: usize) -> Self {
        Scratch { v: vec![0; n], z: vec![0.0; n + 1] }
    }
}

/// The 1D squared distance transform of `f` (the lower envelope of parabolas).
fn squared_distances(f: &[f32], out: &mut [f32], scratch: &mut Scratch) {
    let n = f.len();
    let (v, z) = (&mut scratch.v, &mut scratch.z);
    let mut k = 0;
    v[0] = 0;
    z[0] = f32::NEG_INFINITY;
    z[1] = f32::INFINITY;
    let cross = |q: usize, p: usize| ((f[q] + (q * q) as f32) - (f[p] + (p * p) as f32)) / (2.0 * q as f32 - 2.0 * p as f32);
    for q in 1..n {
        let mut s = cross(q, v[k]);
        while s <= z[k] {
            k -= 1;
            s = cross(q, v[k]);
        }
        k += 1;
        v[k] = q;
        z[k] = s;
        z[k + 1] = f32::INFINITY;
    }
    k = 0;
    for (q, o) in out.iter_mut().enumerate() {
        while z[k + 1] < q as f32 {
            k += 1;
        }
        let dq = q as f32 - v[k] as f32;
        *o = dq * dq + f[v[k]];
    }
}

/// A separable Gaussian blur (`sigma` in pixels), clamped at the borders.
fn gaussian(field: &mut [f32], w: usize, h: usize, sigma: f32) {
    if sigma <= 0.0 {
        return;
    }
    let r = (sigma * 3.0).ceil() as isize;
    let kernel: Vec<f32> = (-r..=r).map(|i| (-(i * i) as f32 / (2.0 * sigma * sigma)).exp()).collect();
    let total: f32 = kernel.iter().sum();
    let kernel: Vec<f32> = kernel.iter().map(|k| k / total).collect();
    let mut tmp = vec![0f32; w * h];
    let source = &*field;
    bands(&mut tmp, w, |first, band| {
        for (j, o) in band.chunks_exact_mut(w).enumerate() {
            let row = &source[(first + j) * w..(first + j + 1) * w];
            for (x, v) in o.iter_mut().enumerate() {
                *v = (-r..=r).map(|i| kernel[(i + r) as usize] * row[(x as isize + i).clamp(0, w as isize - 1) as usize]).sum();
            }
        }
    });
    bands(field, w, |first, band| {
        for (j, o) in band.chunks_exact_mut(w).enumerate() {
            let y = first + j;
            o.fill(0.0);
            for i in -r..=r {
                let k = kernel[(i + r) as usize];
                let row = &tmp[(y as isize + i).clamp(0, h as isize - 1) as usize * w..][..w];
                for (v, t) in o.iter_mut().zip(row) {
                    *v += k * t;
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A disc drawn into a small texture (white fill, grey outline ring, clear outside): the shape
    /// field is zero at the disc's edge and the fill field at the ring's inner edge, both the same
    /// distance from the centre in every direction (round, not stepped), and the colours are found.
    #[test]
    fn font_fields_are_round_and_find_the_colours() {
        let n = 32;
        let (cx, cy, r) = (16.0f32, 16.0f32, 10.0f32);
        let argb: Vec<u32> = (0..n * n)
            .map(|i| {
                let (x, y) = ((i % n) as f32 + 0.5, (i / n) as f32 + 0.5);
                let d = ((x - cx).powi(2) + (y - cy).powi(2)).sqrt();
                let a = ((r - d) + 0.5).clamp(0.0, 1.0);
                let a = ((a * 15.0).round() * 17.0) as u32; // 4-bit alpha, as ARGB 4444
                let c = if d < r - 1.5 { 0xff } else { 0x60 };
                a << 24 | c << 16 | c << 8 | c
            })
            .collect();
        let f = font_fields(&argb, n, n, &[]);
        assert!(f.fill[0] > 0.95 && (f.outline[0] - 0x60 as f32 / 255.0).abs() < 0.02, "{:?} {:?}", f.fill, f.outline);
        assert!(f.fill[3] > 0.99 && f.outline[3] > 0.5 && f.outline[3] < 1.0, "opacity {} {}", f.fill[3], f.outline[3]);
        let s = SCALE as f32;
        // Where along a ray from the centre each field crosses zero, in texels.
        let crossing = |angle: f32, shift: u32| {
            let field = |t: f32| {
                let (x, y) = ((cx + t * angle.cos()) * s - 0.5, (cy + t * angle.sin()) * s - 0.5);
                let v = f.texels[y.round() as usize * n * SCALE + x.round() as usize] >> shift & 0xff;
                (v as f32 - 128.0) / UNITS_PER_TEXEL
            };
            let mut t = 0.0;
            while field(t) > 0.0 {
                t += 0.01;
            }
            t
        };
        for k in 0..16 {
            let angle = k as f32 * std::f32::consts::TAU / 16.0;
            let (shape, fill) = (crossing(angle, 24), crossing(angle, 16));
            assert!((shape - r).abs() < 0.35, "shape edge at {shape} (angle {angle})");
            assert!((fill - (r - 1.5)).abs() < 0.5, "fill edge at {fill} (angle {angle})");
        }
    }

    /// Oswald has every letter of every GOG release's code page (as the pixel fonts' replacements,
    /// render/fonts.rs), else that release's letter would keep the game's shape.
    #[test]
    fn oswald_has_the_letters_of_every_release() {
        let letters = ('!'..='~').chain('À'..='ÿ').chain("ąćęłńóśźżĄĆĘŁŃÓŚŹŻ".chars()).chain('А'..='я').chain(['Ё', 'ё']);
        for c in letters.filter(|c| !['×', '÷'].contains(c)) {
            assert_ne!(oswald().glyph_id(c).0, 0, "Oswald lacks {c}");
        }
    }

    /// Oswald's "I" (a plain bar) in a cell whose game letter is a bar 4 × 20 texels: its shape
    /// field crosses zero at the game bar's edges, and only the cell's pixels take it.
    #[test]
    fn glyphs_take_the_game_letters_place() {
        let n = 32;
        let alpha: Vec<f32> = (0..n * n).map(|i| if (14..18).contains(&(i % n)) && (5..25).contains(&(i / n)) { 1.0 } else { 0.0 }).collect();
        let cell = Cell { char: 'I', x: 4, y: 2, width: 24, height: 28 };
        let (field, replaced) = glyph_field(&alpha, n, n, &[cell]).expect("a letter");
        let s = SCALE as f32;
        let at = |x: f32, y: f32| field[(y * s - 0.5).round() as usize * n * SCALE + (x * s - 0.5).round() as usize];
        for (x, y) in [(14.0, 15.0), (18.0, 15.0), (16.0, 5.0), (16.0, 25.0)] {
            assert!(at(x, y).abs() < 0.3, "{x},{y}: {}", at(x, y));
        }
        assert!(at(16.0, 15.0) > 1.5 && at(10.0, 15.0) < -3.0);
        assert!(replaced[(10 * SCALE) * n * SCALE + 10 * SCALE] && !replaced[SCALE * n * SCALE + SCALE]);
    }

    /// The distance transform against brute force.
    #[test]
    fn distances_are_exact() {
        let (w, h) = (9, 7);
        let inside: Vec<bool> = (0..w * h).map(|i| (i * 7 + i / 3) % 5 == 0).collect();
        let d = distances(&inside, w, h, false);
        for i in 0..w * h {
            let best = (0..w * h).filter(|&j| inside[j]).map(|j| (((i % w) as f32 - (j % w) as f32).powi(2) + ((i / w) as f32 - (j / w) as f32).powi(2)).sqrt()).fold(f32::INFINITY, f32::min);
            assert!((d[i] - best).abs() < 1e-3, "{i}: {} vs {best}", d[i]);
        }
    }
}

//! The 3D text's letters with sharp, smooth edges at any size (Direct3D on Metal;
//! `--original-text-edges` for the game's own). The game draws its "3D" fonts (the battle's
//! floating texts and turn texts, `3d_msg`; the menus, `3d_menu`) one character at a time as a
//! textured square (`draw_menu_char`, f_0047abe0, through `draw_sprite`). A font with alpha
//! (ARGB 4444: letters about 25 texels tall, a white fill inside a grey outline about a texel wide,
//! the shape in alpha with an antialiased edge) gets its shape from that alpha, which MetalFX
//! doesn't upscale (texture_upscale.rs): magnified (a turn text at scale 1.5 on a 4x window is
//! about 6 screen pixels a texel) its edges showed as blurred steps, and the outline as a soft band
//! of uneven width.
//!
//! **The change:** while `draw_menu_char` runs (a replacement hook around the original), the
//! texture the renderer draws with is marked a font (direct3d.rs, `TextureCopies::font`). From
//! the font's own texels (`font_fields`) we make two signed distance fields, `SCALE` times as
//! large as the texture: the shape (alpha's 0.5 level) and the fill (where the white fill meets
//! the outline), and measure the font's fill and outline colours. The shader (`fragment_3d`,
//! `texture_alpha` 3) draws each field's zero level as an edge one screen pixel wide, whatever the
//! magnification, the outline between them in its colour: clean edges and an outline of even
//! width.
//!
//! **Made ahead:** the fields take some 35 ms (on all cores; 235 ms on one, a stall at the first
//! damage number of a battle). The game makes its fonts with `menu_font_new` (`3d_msg` at its
//! start-up load, `3d_menu` with the main menu), each with two textures that `set_texture` only
//! loads at their first use. Our hook on it notes the textures and starts their fields at once
//! (`precache_fonts`), loading the textures with the game's own loader as that first use would;
//! every loading screen does the same for any not made yet. The renderer keeps the fields by
//! the texels' hash for the whole run (direct3d.rs, `Renderer::fonts`).

use bridge::raw::{Cpu, rd32};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

/// `menu_font_new` (f_0047ad40; thiscall, the font object in ecx; name, 256, 256, size;
/// `ret 10h`, the object in eax): loads the font's two texture numbers into +0xc and +0x10.
pub const MENU_FONT_NEW: u32 = 0x0047_ad40;
/// The texture slots: `[TEXTURE_SLOTS + 4 × number]` a record, its Direct3D texture at +8 (0
/// until `texture_load` made it), its file name at +0x24. 512 of them.
const TEXTURE_SLOTS: u32 = 0x0054_a6cc;
/// `texture_load` (f_004090c0, cdecl: number): reads a texture's file and makes its surface;
/// `set_texture` calls it at the texture's first use.
const TEXTURE_LOAD: u32 = 0x0040_90c0;

/// The font textures `menu_font_new` loaded: number and file name (a slot freed or given to
/// another texture since is skipped).
static FONT_TEXTURES: Mutex<Vec<(u32, String)>> = Mutex::new(Vec::new());
/// Inside our call of `menu_font_new`.
static MAKING_FONT: AtomicBool = AtomicBool::new(false);

/// The sharp edges are on: Direct3D on Metal, not `--original-text-edges`.
fn enabled() -> bool {
    !crate::state().original_text_edges && crate::state().direct3d
}

/// Replacement hook for `menu_font_new`: runs the original, notes the font's textures and
/// starts their fields.
pub fn font_new(c: &mut Cpu) -> bool {
    if !enabled() || MAKING_FONT.load(Ordering::Relaxed) {
        return false;
    }
    let object = c.ecx;
    let args: Vec<u32> = (1..=4).map(|i| rd32(c.esp + 4 * i)).collect();
    MAKING_FONT.store(true, Ordering::Relaxed);
    bridge::raw::call_guest(c, MENU_FONT_NEW, &args);
    MAKING_FONT.store(false, Ordering::Relaxed);
    c.esp += 4 + 4 * 4; // ret 10h
    {
        let mut fonts = FONT_TEXTURES.lock().expect("font textures");
        for number in [rd32(object + 0xc), rd32(object + 0x10)] {
            if let Some(name) = slot_name(number) {
                if !fonts.iter().any(|(n, s)| (*n, s) == (number, &name)) {
                    fonts.push((number, name));
                }
            }
        }
    }
    precache_fonts(c);
    c.eax = object;
    true
}

/// A texture slot's file name; None for no texture or an empty slot.
fn slot_name(number: u32) -> Option<String> {
    if number >= 512 {
        return None;
    }
    let record = rd32(TEXTURE_SLOTS + 4 * number);
    let name = if record == 0 { 0 } else { rd32(record + 0x24) };
    if name == 0 {
        return None;
    }
    let bytes: Vec<u8> = (0..260).map(|i| bridge::raw::rd8(name + i)).take_while(|&b| b != 0).collect();
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// Starts the fields of every font texture noted by `font_new` that the renderer has not yet
/// got (when a font is made, and at each loading screen: `start_loading_animation`). A texture
/// not loaded yet is loaded by the game's `texture_load`, as its first `set_texture` would.
/// The registers are kept.
pub fn precache_fonts(c: &mut Cpu) {
    if !enabled() {
        return;
    }
    let fonts = FONT_TEXTURES.lock().expect("font textures").clone();
    let saved = (c.eax, c.ecx, c.edx, c.ebx, c.esi, c.edi, c.ebp);
    for (number, name) in fonts {
        if slot_name(number).as_ref() != Some(&name) {
            continue;
        }
        if rd32(rd32(TEXTURE_SLOTS + 4 * number) + 8) == 0 {
            bridge::raw::call_guest(c, TEXTURE_LOAD, &[number]);
        }
        let record = rd32(TEXTURE_SLOTS + 4 * number);
        let texture = if record == 0 { 0 } else { rd32(record + 8) };
        let dd = &mut crate::state().ddraw;
        let Some(source) = dd.textures.get(&texture).copied().and_then(|s| dd.surface(s)).map(|t| crate::direct3d::TextureSource {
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
        if dd.metal.as_mut().is_some_and(|r| r.precache_font(&source)) {
            eprintln!("gorky17: text edges: font texture {name} ({number}): fields started ahead");
        }
    }
    (c.eax, c.ecx, c.edx, c.ebx, c.esi, c.edi, c.ebp) = saved;
}

/// `draw_menu_char` (f_0047abe0; thiscall, the font object in ecx; x, y floats, the character,
/// scale, colour, flag; `ret 18h`, the advance in ST0).
pub const DRAW_MENU_CHAR: u32 = 0x0047_abe0;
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

/// Replacement hook for `draw_menu_char`: runs the original with `DRAWING` set. The original's
/// result (ST0) and registers stay as it left them.
pub fn draw_char(c: &mut Cpu) -> bool {
    if crate::state().original_text_edges || !crate::state().direct3d || DRAWING.load(Ordering::Relaxed) {
        return false;
    }
    let args: Vec<u32> = (1..=6).map(|i| bridge::raw::rd32(c.esp + 4 * i)).collect();
    DRAWING.store(true, Ordering::Relaxed);
    bridge::raw::call_guest(c, DRAW_MENU_CHAR, &args);
    DRAWING.store(false, Ordering::Relaxed);
    c.esp += 4 + 4 * 6; // ret 18h
    true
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

/// A font texture's fields from its texels (`argb`, 0xAARRGGBB, width × height).
pub fn font_fields(argb: &[u32], width: usize, height: usize) -> FontFields {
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
    // The two fields are independent: worked out side by side (each also splits into bands).
    let (shape, filled) = std::thread::scope(|s| {
        let shape = s.spawn(|| {
            utility_priority();
            distance_field(&alpha, width, height)
        });
        let filled = distance_field(&fillness, width, height);
        (shape.join().expect("distance field thread"), filled)
    });
    let w = width * SCALE;
    let mut depths: Vec<f32> = (0..filled.len() - 1)
        .filter(|&i| (i + 1) % w != 0 && (filled[i] >= 0.0) != (filled[i + 1] >= 0.0))
        .map(|i| (shape[i] + shape[i + 1]) / 2.0)
        .collect();
    depths.sort_by(f32::total_cmp);
    let outline_width = if outlined { depths.get(depths.len() / 2).copied().unwrap_or(0.0).max(0.0) } else { 0.0 };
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
    let (fw, fh) = (width * FINE, height * FINE);
    let fine = catmull_rom(value, width, height, FINE);
    let inside: Vec<bool> = fine.iter().map(|&v| v >= 0.5).collect();
    drop(fine);
    let (to_outside, to_inside) = std::thread::scope(|s| {
        let to_outside = s.spawn(|| {
            utility_priority();
            distances(&inside, fw, fh, true)
        });
        let to_inside = distances(&inside, fw, fh, false);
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
    gaussian(&mut field, fw, fh, SMOOTHING * FINE as f32);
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
        let f = font_fields(&argb, n, n);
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

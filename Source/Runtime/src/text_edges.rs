//! The 3D text's letters with sharp edges at any size (Direct3D on Metal; `--original-text-edges`
//! for the game's own). The game draws its "3D" fonts (the battle's floating texts and turn
//! texts, `3d_msg`; the menus, `3d_menu`) one character at a time as a textured square
//! (`draw_menu_char`, f_0047abe0, through `draw_sprite`). A font with alpha (ARGB 4444, letters
//! about 25 texels tall, white with an antialiased edge one texel wide) gets its shape from that
//! alpha, which MetalFX doesn't upscale (texture_upscale.rs): magnified (a turn text at scale 1.5
//! on a 4x window is about 6 screen pixels a texel) the edge showed as blurred steps.
//!
//! **The change:** while `draw_menu_char` runs (a replacement hook around the original), the
//! texture the renderer draws with is marked a font (direct3d.rs, `TextureCopies::font`). A font
//! texture's alpha is interpolated smoothly (Catmull-Rom) into a texture `SCALE` times as large
//! (`smooth_alpha`), and the shader (`fragment_3d`, `texture_alpha` 3) turns its 0.5 level into an
//! edge one screen pixel wide, whatever the magnification: the letter's outline is where the
//! game's antialiasing puts it, without the texel steps. At 1:1 (an edge one texel = one pixel
//! wide) that is the game's own ramp.

use crate::cpu::Cpu;
use std::sync::atomic::{AtomicBool, Ordering};

/// `draw_menu_char` (f_0047abe0; thiscall, the font object in ecx; x, y floats, the character,
/// scale, colour, flag; `ret 18h`, the advance in ST0).
pub const DRAW_MENU_CHAR: u32 = 0x0047_abe0;
/// How many times larger the smoothed alpha is than the font's texture.
pub const SCALE: usize = 4;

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
    let args: Vec<u32> = (1..=6).map(|i| crate::cpu::rd32(c.esp + 4 * i)).collect();
    DRAWING.store(true, Ordering::Relaxed);
    crate::call_guest(c, DRAW_MENU_CHAR, &args);
    DRAWING.store(false, Ordering::Relaxed);
    c.esp += 4 + 4 * 6; // ret 18h
    true
}

/// A font texture's alpha (`alpha`, width × height, 0-255) interpolated `SCALE` times larger by
/// Catmull-Rom splines (clamped at the borders, the result clamped to 0-255), as BGRA words
/// with the value in alpha and white colour. The spline passes through the texels' values, so
/// its 0.5 level runs through the same places as bilinear's, but bends smoothly between them.
pub fn smooth_alpha(alpha: &[u8], width: usize, height: usize) -> Vec<u32> {
    let (ow, oh) = (width * SCALE, height * SCALE);
    // The four weights of each output column (and row) and the texel they start at.
    let taps = |out: usize| -> Vec<(isize, [f32; 4])> {
        (0..out)
            .map(|o| {
                // Output pixel centres on the texture: (o + 0.5) / SCALE - 0.5 in texel units.
                let p = (o as f32 + 0.5) / SCALE as f32 - 0.5;
                let i = p.floor();
                let t = p - i;
                let (t2, t3) = (t * t, t * t * t);
                let w = [(-t3 + 2.0 * t2 - t) / 2.0, (3.0 * t3 - 5.0 * t2 + 2.0) / 2.0, (-3.0 * t3 + 4.0 * t2 + t) / 2.0, (t3 - t2) / 2.0];
                (i as isize - 1, w)
            })
            .collect()
    };
    let at = |v: isize, n: usize| v.clamp(0, n as isize - 1) as usize;
    let (cols, rows) = (taps(ow), taps(oh));
    // Rows first: each input row interpolated across to the output width.
    let mut across = vec![0f32; ow * height];
    for y in 0..height {
        let row = &alpha[y * width..(y + 1) * width];
        for (x, (start, w)) in cols.iter().enumerate() {
            across[y * ow + x] = (0..4).map(|k| w[k] * row[at(start + k as isize, width)] as f32).sum();
        }
    }
    let mut out = vec![0u32; ow * oh];
    for (y, (start, w)) in rows.iter().enumerate() {
        for x in 0..ow {
            let v: f32 = (0..4).map(|k| w[k] * across[at(start + k as isize, height) * ow + x]).sum();
            let a = v.round().clamp(0.0, 255.0) as u32;
            out[y * ow + x] = a << 24 | 0x00ff_ffff;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The smoothed alpha keeps a flat area's value and puts a hard edge's 0.5 level where
    /// bilinear puts it (between the two texels), with a smooth rise around it.
    #[test]
    fn smoothed_font_alpha_keeps_the_edge_in_place() {
        // 4×1: two clear texels, two opaque ones.
        let alpha = [0u8, 0, 255, 255];
        let out = smooth_alpha(&alpha, 4, 1);
        assert_eq!(out.len(), 16 * 4);
        let a: Vec<u32> = out[..16].iter().map(|p| p >> 24).collect();
        assert_eq!(a[0], 0);
        assert_eq!(a[15], 255);
        // The edge lies at texel coordinate 2.0, output pixels 7 | 8: below and above half.
        assert!(a[7] < 128 && a[8] > 127, "{a:?}");
        assert!(a.windows(2).all(|w| w[0] <= w[1]), "rises monotonically: {a:?}");
        // White colour.
        assert_eq!(out[0] & 0x00ff_ffff, 0x00ff_ffff);
    }
}

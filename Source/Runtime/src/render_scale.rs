//! Render scale: Direct3D's drawing (the location's 3D, its shadows, the background painted
//! into the twins) at a lower internal resolution than the window's picture, then upscaled by
//! the window's present pass (display.rs, `fragment_upscale`). Most of the GPU's work follows the
//! twins' pixel count (about 60% of a Trabant battle frame's busy time at 4K-high, measured:
//! `PERFORMANCE.md`, "Render scale"; the rest is fixed cost), so fewer pixels is less GPU time,
//! power and memory; the CPU side works on the game's 640×480 and does not change.
//!
//! `--render-scale auto|off|RATIO|HEIGHTp` (default auto), `--upscale-filter bilinear|bicubic`
//! (default bicubic) and `--upscale-sharpness 0-1` (default 0.5) set it. `--metal-scale` still
//! means the twins' size when nothing else is asked: with auto the fixed scale is left as it is,
//! so the tests' pictures do not change; with an explicit ratio or height it is the output size
//! the ratio is taken of.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::OnceLock;

/// The game's picture height in pixels: the smallest internal height.
const GAME_HEIGHT: u32 = 480;
/// Auto: the internal height aimed for, and (battery) in Low Power Mode.
const AUTO_TARGET: u32 = 1440;
const AUTO_TARGET_LOW_POWER: u32 = 960;
/// Auto: never below this share of the output's height.
const AUTO_MIN_RATIO: f32 = 0.5;
/// Auto: a result at or above this share of the output is not worth the softer picture (the gain
/// is under about 30%): the output's own size is kept.
const AUTO_OFF_ABOVE: f32 = 0.8;

/// What `--render-scale` asked for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Policy {
    /// Chosen from the output's height (`auto_height`); left alone with `--metal-scale`.
    Auto,
    /// The output's own size: the twins are the picture's rectangle.
    Off,
    /// This share of the output's height.
    Ratio(f32),
    /// This many pixels high (at most the output's height).
    Height(u32),
}

impl Policy {
    /// `auto`, `off`, a ratio above 0 up to 1 (`0.667`), or a height (`1080p`, `1080`).
    pub fn parse(text: &str) -> Option<Policy> {
        let text = text.trim().to_ascii_lowercase();
        match text.as_str() {
            "auto" => return Some(Policy::Auto),
            "off" | "1" | "1.0" => return Some(Policy::Off),
            _ => {}
        }
        if let Some(h) = text.strip_suffix('p').unwrap_or(&text).parse::<u32>().ok().filter(|h| *h >= 2) {
            return (h >= GAME_HEIGHT).then_some(Policy::Height(h));
        }
        let ratio: f32 = text.parse().ok()?;
        (ratio > 0.0 && ratio < 1.0).then_some(Policy::Ratio(ratio))
    }
}

static POLICY: OnceLock<Policy> = OnceLock::new();
static BICUBIC: AtomicBool = AtomicBool::new(true);
static SHARPNESS: AtomicU32 = AtomicU32::new(0.5f32.to_bits());

/// Sets the options once at start-up (`main.rs`). `bicubic`: the final upscale's filter
/// (otherwise bilinear); `sharpness` 0-1: 0 is Catmull-Rom's, 1 the sharpest.
pub fn set(policy: Policy, bicubic: bool, sharpness: f32) {
    let _ = POLICY.set(policy);
    BICUBIC.store(bicubic, Ordering::Relaxed);
    SHARPNESS.store(sharpness.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
}

/// The final upscale uses a bicubic filter (else bilinear).
pub fn bicubic() -> bool {
    BICUBIC.load(Ordering::Relaxed)
}

/// The bicubic filter's `C` (Mitchell-Netravali with `B` = 0): 0.5 is Catmull-Rom, up to 0.8.
pub fn filter_c() -> f32 {
    0.5 + 0.3 * f32::from_bits(SHARPNESS.load(Ordering::Relaxed))
}

/// The twins' height for an output (the picture's rectangle, or the fixed `--metal-scale`)
/// `output` pixels high. `fixed`: the output is `--metal-scale`'s; `low_power`: Low Power Mode.
pub fn internal_height(output: u32, fixed: bool, low_power: bool) -> u32 {
    height_for(POLICY.get().copied().unwrap_or(Policy::Auto), output, fixed, low_power)
}

fn height_for(policy: Policy, output: u32, fixed: bool, low_power: bool) -> u32 {
    let floor = GAME_HEIGHT.min(output);
    match policy {
        Policy::Off => output,
        Policy::Auto if fixed => output,
        Policy::Auto => auto_height(output, low_power),
        Policy::Ratio(r) => ((output as f32 * r).round() as u32).clamp(floor, output),
        Policy::Height(h) => h.clamp(floor, output),
    }
}

/// Auto: `AUTO_TARGET` high (960 in Low Power Mode, whatever the output), at least
/// `AUTO_MIN_RATIO` of the output outside it, a whole number of game pixels (a multiple of 480)
/// where that is within 10%, and the output's own height where that would keep more than
/// `AUTO_OFF_ABOVE` of it.
fn auto_height(output: u32, low_power: bool) -> u32 {
    let minimum = if low_power { 0 } else { (output as f32 * AUTO_MIN_RATIO).ceil() as u32 };
    let mut h = if low_power { AUTO_TARGET_LOW_POWER } else { AUTO_TARGET.max(minimum) };
    let whole = ((h as f32 / GAME_HEIGHT as f32).round() as u32).max(1) * GAME_HEIGHT;
    if whole.abs_diff(h) * 10 <= h && whole >= minimum {
        h = whole;
    }
    if h as f32 >= output as f32 * AUTO_OFF_ABOVE {
        return output;
    }
    h
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_aims_for_1440_and_leaves_small_outputs() {
        let a = |o| height_for(Policy::Auto, o, false, false);
        assert_eq!(a(2160), 1440); // 4K
        assert_eq!(a(2880), 1440); // 5K
        assert_eq!(a(1898), 1440); // 14" full screen
        assert_eq!(a(1680), 1680); // 3.5x window: 1440 would keep 0.86
        assert_eq!(a(1440), 1440);
        assert_eq!(a(960), 960);
        assert_eq!(a(4320), 2160); // never below half of the output
        assert_eq!(a(3000), 1500); // 1440 would be 0.48 of it: not snapped below the minimum
    }

    #[test]
    fn low_power_aims_lower_and_fixed_scale_is_left_alone() {
        assert_eq!(height_for(Policy::Auto, 2160, false, true), 960);
        assert_eq!(height_for(Policy::Auto, 1440, false, true), 960);
        assert_eq!(height_for(Policy::Auto, 1080, false, true), 1080);
        assert_eq!(height_for(Policy::Auto, 2160, true, false), 2160);
        assert_eq!(height_for(Policy::Off, 2160, false, true), 2160);
    }

    #[test]
    fn explicit_asks_are_taken_and_clamped() {
        assert_eq!(height_for(Policy::Ratio(0.5), 2160, true, false), 1080);
        assert_eq!(height_for(Policy::Ratio(0.1), 2160, false, false), 480);
        assert_eq!(height_for(Policy::Height(1080), 2160, true, false), 1080);
        assert_eq!(height_for(Policy::Height(4000), 2160, false, false), 2160);
        assert_eq!(height_for(Policy::Height(1080), 480, false, false), 480);
    }

    #[test]
    fn parsing() {
        assert_eq!(Policy::parse("auto"), Some(Policy::Auto));
        assert_eq!(Policy::parse("OFF"), Some(Policy::Off));
        assert_eq!(Policy::parse("0.667"), Some(Policy::Ratio(0.667)));
        assert_eq!(Policy::parse("1080p"), Some(Policy::Height(1080)));
        assert_eq!(Policy::parse("960"), Some(Policy::Height(960)));
        assert_eq!(Policy::parse("300p"), None);
        assert_eq!(Policy::parse("1.5"), None);
        assert_eq!(Policy::parse("fast"), None);
    }
}

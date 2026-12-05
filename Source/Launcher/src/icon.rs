//! The launcher's icon (window and Dock): "G17" in our steel letters (lettering.rs) centred on a
//! dark rounded square, drawn in code so no picture file is needed.

/// The icon's side in pixels.
const SIZE: usize = 256;

/// The icon's background at its top: a dark charcoal (it darkens towards the bottom and the
/// edges).
const BACKGROUND: [f32; 3] = [50.0, 50.0, 53.0];

/// The icon as RGBA pixels, `SIZE` × `SIZE`.
pub fn icon() -> eframe::egui::IconData {
    let rgba = crate::lettering::badge("G17", SIZE, 0.6, BACKGROUND);
    eframe::egui::IconData { rgba, width: SIZE as u32, height: SIZE as u32 }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_icon_is_dark_with_steel_letters_in_the_middle() {
        let icon = super::icon();
        let size = super::SIZE;
        let pixel = |x: usize, y: usize| &icon.rgba[(y * size + x) * 4..][..4];
        assert_eq!(pixel(0, 0)[3], 0, "a rounded corner");
        let dark = pixel(size / 2, 30);
        assert!(dark[..3].iter().all(|&c| c < 60) && dark[3] == 255, "dark above the letters: {dark:?}");
        // The letters' box (steel is the only blue in the picture) is centred.
        let steel: Vec<(usize, usize)> = (0..size * size).map(|i| (i % size, i / size)).filter(|&(x, y)| pixel(x, y)[2] > 60).collect();
        let (left, right) = (steel.iter().map(|p| p.0).min().unwrap(), steel.iter().map(|p| p.0).max().unwrap());
        let (top, bottom) = (steel.iter().map(|p| p.1).min().unwrap(), steel.iter().map(|p| p.1).max().unwrap());
        assert!((left as i32 - (size - 1 - right) as i32).abs() <= 3 && (top as i32 - (size - 1 - bottom) as i32).abs() <= 3, "{left} {right} {top} {bottom}");
    }
}

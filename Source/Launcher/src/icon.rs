//! The launcher's icon (window and Dock): "G17" in our block letters (lettering.rs) centred on a
//! red rounded square, drawn in code so no picture file is needed.

/// The icon's side in pixels.
const SIZE: usize = 256;

/// The icon's red.
const RED: [f32; 3] = [168.0, 24.0, 28.0];

/// The icon as RGBA pixels, `SIZE` × `SIZE`.
pub fn icon() -> eframe::egui::IconData {
    let rgba = crate::lettering::badge("G17", SIZE, 0.58, RED);
    eframe::egui::IconData { rgba, width: SIZE as u32, height: SIZE as u32 }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_icon_is_red_with_light_letters_in_the_middle() {
        let icon = super::icon();
        let size = super::SIZE;
        let pixel = |x: usize, y: usize| &icon.rgba[(y * size + x) * 4..][..4];
        assert_eq!(pixel(0, 0)[3], 0, "a rounded corner");
        assert_eq!(pixel(size / 2, 20), [168, 24, 28, 255], "red above the letters");
        // The letters' box (fully covered pixels: light grey or white) is centred.
        let light: Vec<(usize, usize)> = (0..size * size).map(|i| (i % size, i / size)).filter(|&(x, y)| pixel(x, y)[1] > 200).collect();
        let (left, right) = (light.iter().map(|p| p.0).min().unwrap(), light.iter().map(|p| p.0).max().unwrap());
        let (top, bottom) = (light.iter().map(|p| p.1).min().unwrap(), light.iter().map(|p| p.1).max().unwrap());
        assert!((left as i32 - (size - 1 - right) as i32).abs() <= 2 && (top as i32 - (size - 1 - bottom) as i32).abs() <= 2, "{left} {right} {top} {bottom}");
    }
}

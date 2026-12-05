//! The launcher's icon (window and Dock): "G17" in white block letters on a red rounded square,
//! drawn in code from a 5 × 7 pixel font, so no picture file is needed.

/// The icon's side in pixels.
const SIZE: usize = 256;

/// The letters, 5 × 7, a row a string ('#': ink).
const LETTERS: [[&str; 7]; 3] = [
    [".###.", "#...#", "#....", "#.###", "#...#", "#...#", ".###."],
    ["..#..", ".##..", "..#..", "..#..", "..#..", "..#..", ".###."],
    ["#####", "....#", "...#.", "..#..", ".#...", ".#...", ".#..."],
];

/// The icon as RGBA pixels, `SIZE` × `SIZE`.
pub fn icon() -> eframe::egui::IconData {
    const RED: [u8; 4] = [176, 28, 32, 255];
    const WHITE: [u8; 4] = [255, 255, 255, 255];
    // A letter pixel's size, and where the text starts so it sits in the middle.
    const CELL: usize = 12;
    let (columns, rows) = (LETTERS.len() * 6 - 1, 7);
    let (left, top) = ((SIZE - columns * CELL) / 2, (SIZE - rows * CELL) / 2);
    let radius = SIZE as f32 * 0.18;
    let mut rgba = vec![0u8; SIZE * SIZE * 4];
    for y in 0..SIZE {
        for x in 0..SIZE {
            // The rounded square: outside a corner's circle stays transparent.
            let (cx, cy) = (x as f32 + 0.5, y as f32 + 0.5);
            let dx = (radius - cx).max(cx - (SIZE as f32 - radius)).max(0.0);
            let dy = (radius - cy).max(cy - (SIZE as f32 - radius)).max(0.0);
            if dx * dx + dy * dy > radius * radius {
                continue;
            }
            let ink = x >= left && y >= top && {
                let (column, row) = ((x - left) / CELL, (y - top) / CELL);
                let (letter, within) = (column / 6, column % 6);
                letter < LETTERS.len() && within < 5 && row < rows && LETTERS[letter][row].as_bytes()[within] == b'#'
            };
            rgba[(y * SIZE + x) * 4..][..4].copy_from_slice(if ink { &WHITE } else { &RED });
        }
    }
    eframe::egui::IconData { rgba, width: SIZE as u32, height: SIZE as u32 }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_icon_is_red_with_white_letters() {
        let icon = super::icon();
        let pixel = |x: usize, y: usize| &icon.rgba[(y * super::SIZE + x) * 4..][..4];
        assert_eq!(pixel(0, 0)[3], 0, "a rounded corner");
        assert_eq!(pixel(128, 20), [176, 28, 32, 255], "red above the letters");
        assert!(icon.rgba.chunks(4).any(|p| p == [255, 255, 255, 255]), "white letters");
    }
}

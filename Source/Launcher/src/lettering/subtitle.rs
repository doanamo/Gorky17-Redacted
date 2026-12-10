//! The title's subtitle: a word in stencilled capitals on a bar of black marker, laid at a slight
//! rise across the bottom right of the title, like a censor's pen over a line of a document. The
//! bar is a few passes of a broad felt marker, each a little longer or shorter than the others and
//! a touch askew, whose ends break up into dry fibres. The letters (our own, heavy and plain, cut
//! by a stencil's bridges) are printed on it in off-white, worn in specks. A point is either on a
//! pass or a letter or not: `Subtitle::cover` averages points for a pixel's smooth edges.

use super::{Point, Shape, inside, layered_noise, noise, ring};

/// Where the subtitle lies, in the title's letter units: the right end of its letters' baseline,
/// how many degrees it rises to the right, and its capitals' height.
const ANCHOR: Point = (338.0, 99.5);
const RISE: f32 = 2.0;
const CAP: f32 = 30.6;

/// The stencil letters, in their own units (100 high, y down): the gap between them, their stems'
/// and bars' widths and the width of the bridges cut through them.
const GAP: f32 = 7.3;
const STEM: f32 = 23.0;
const BAR: f32 = 17.0;
const BRIDGE: f32 = 6.5;

/// How far the marker's bar reaches past the letters sideways and above and below them, and the
/// length of a pass's dry end, in the title's letter units.
const PAD: Point = (11.1, 5.2);
const DRY: f32 = 11.3;

/// The marker's passes, top to bottom: how far each reaches past the bar's left and right end (in
/// the title's letter units), its top and its height as shares of the bar's height (they
/// overlap), and how many degrees it is turned.
const PASSES: [(f32, f32, f32, f32, f32); 4] = [(4.1, -0.9, -0.03, 0.33, -0.5), (8.6, 5.9, 0.22, 0.34, 0.3), (5.9, 2.0, 0.47, 0.34, -0.2), (2.3, 4.1, 0.72, 0.31, 0.3)];

/// How far the marker's edges wander, in the title's letter units.
const WANDER: f32 = 0.9;

/// The marker's and the letters' colours, and how opaque each is.
pub const INK: [f32; 3] = [8.0, 8.0, 8.0];
pub const PRINT: [f32; 3] = [233.0, 229.0, 216.0];
pub const INK_OPACITY: f32 = 0.75;
pub const PRINT_OPACITY: f32 = 0.9;

/// A stencil letter: its outline, the bridges cut out of it (each from `left` to `right`, from
/// above the letter down to `bottom`), its width and where it starts in the word.
struct Stencil {
    shape: Shape,
    bridges: Vec<(f32, f32, f32)>,
    width: f32,
    start: f32,
}

/// The stencil letter `letter` (none for a letter we have not drawn), starting at 0.
fn stencil(letter: char) -> Option<Stencil> {
    const S: f32 = STEM;
    const B: f32 = BAR;
    const FULL: f32 = 101.0;
    let shape = |rings: &[&[(f32, f32, f32)]]| -> Shape { rings.iter().map(|corners| ring(corners)).collect() };
    // A bridge down the middle of the opening between `left` and `right`.
    let middle = |left: f32, right: f32| ((left + right - BRIDGE) / 2.0, (left + right + BRIDGE) / 2.0, FULL);
    let (shape, bridges, width) = match letter {
        'R' => (
            shape(&[
                &[(0.0, 0.0, 0.0), (65.0, 0.0, 13.0), (65.0, 46.0, 6.0), (60.0, 52.0, 0.0), (65.0, 58.0, 6.0), (65.0, 100.0, 0.0), (42.0, 100.0, 0.0), (42.0, 60.0, 5.0), (S, 60.0, 0.0), (S, 100.0, 0.0), (0.0, 100.0, 0.0)],
                &[(S, B, 4.0), (42.0, B, 4.0), (42.0, 43.0, 4.0), (S, 43.0, 4.0)],
            ]),
            vec![middle(S, 42.0)],
            65.0,
        ),
        'E' => (
            shape(&[&[(0.0, 0.0, 0.0), (50.0, 0.0, 0.0), (50.0, B, 0.0), (S, B, 0.0), (S, 41.5, 0.0), (46.0, 41.5, 0.0), (46.0, 58.5, 0.0), (S, 58.5, 0.0), (S, 100.0 - B, 0.0), (50.0, 100.0 - B, 0.0), (50.0, 100.0, 0.0), (0.0, 100.0, 0.0)]]),
            vec![(S, S + BRIDGE, FULL)],
            50.0,
        ),
        'D' => (
            shape(&[&[(0.0, 0.0, 0.0), (66.0, 0.0, 17.0), (66.0, 100.0, 17.0), (0.0, 100.0, 0.0)], &[(S, B, 4.0), (43.0, B, 8.0), (43.0, 100.0 - B, 8.0), (S, 100.0 - B, 4.0)]]),
            vec![middle(S, 43.0)],
            66.0,
        ),
        'A' => (
            shape(&[&[(21.0, 0.0, 0.0), (47.0, 0.0, 0.0), (68.0, 100.0, 0.0), (45.0, 100.0, 0.0), (42.0, 81.0, 0.0), (26.0, 81.0, 0.0), (S, 100.0, 0.0), (0.0, 100.0, 0.0)], &[(34.0, 24.0, 0.0), (38.5, 64.0, 0.0), (29.5, 64.0, 0.0)]]),
            vec![middle(0.0, 68.0)],
            68.0,
        ),
        'C' => (
            shape(&[&[(0.0, 0.0, 15.0), (66.0, 0.0, 15.0), (66.0, 37.0, 0.0), (43.0, 37.0, 0.0), (43.0, B, 4.0), (S, B, 4.0), (S, 100.0 - B, 4.0), (43.0, 100.0 - B, 4.0), (43.0, 63.0, 0.0), (66.0, 63.0, 0.0), (66.0, 100.0, 15.0), (0.0, 100.0, 15.0)]]),
            vec![middle(S, 43.0)],
            66.0,
        ),
        // The T's bar is cut on both sides of its stem.
        'T' => (
            shape(&[&[(0.0, 0.0, 0.0), (60.0, 0.0, 0.0), (60.0, 18.0, 0.0), (41.5, 18.0, 0.0), (41.5, 100.0, 0.0), (18.5, 100.0, 0.0), (18.5, 18.0, 0.0), (0.0, 18.0, 0.0)]]),
            vec![(18.5 - BRIDGE, 18.5, 19.0), (41.5, 41.5 + BRIDGE, 19.0)],
            60.0,
        ),
        _ => return None,
    };
    Some(Stencil { shape, bridges, width, start: 0.0 })
}

/// A subtitle laid out over the title.
pub struct Subtitle {
    letters: Vec<Stencil>,
    /// The word's width, in the title's letter units.
    width: f32,
}

impl Subtitle {
    /// `text` in stencil letters (letters we have not drawn are left out).
    pub fn new(text: &str) -> Subtitle {
        let (mut letters, mut x) = (Vec::new(), 0.0);
        for stencil in text.chars().filter_map(stencil) {
            x += if letters.is_empty() { 0.0 } else { GAP };
            let width = stencil.width;
            letters.push(Stencil { start: x, ..stencil });
            x += width;
        }
        Subtitle { letters, width: x * CAP / 100.0 }
    }

    /// The directions of the subtitle's baseline (to the right) and of its letters' feet (down), in
    /// the title's letter units.
    fn axes() -> (Point, Point) {
        let (sin, cos) = RISE.to_radians().sin_cos();
        ((cos, -sin), (sin, cos))
    }

    /// The marker's bar around the letters, in the subtitle's own frame (the title's letter units
    /// from `ANCHOR`, x along the baseline, y down from it): left, top, right, bottom.
    fn bar(&self) -> (f32, f32, f32, f32) {
        (-self.width - PAD.0, -CAP - PAD.1, PAD.0, PAD.1)
    }

    /// The box in the title's letter units that holds everything the subtitle draws: its top left
    /// and bottom right corners.
    pub fn bounds(&self) -> (Point, Point) {
        let (along, down) = Self::axes();
        let (left, top, right, bottom) = self.bar();
        // The longest passes, the passes' turns and the wandering edges reach past the bar.
        let reach = |pick: fn(&(f32, f32, f32, f32, f32)) -> f32| PASSES.iter().map(pick).fold(0.0, f32::max) + WANDER;
        let (left, right) = (left - reach(|pass| pass.0), right + reach(|pass| pass.1));
        let (top, bottom) = (top - 2.0 * WANDER, bottom + 2.0 * WANDER);
        let corners = [(left, top), (right, top), (left, bottom), (right, bottom)].map(|(x, y)| (ANCHOR.0 + along.0 * x + down.0 * y, ANCHOR.1 + along.1 * x + down.1 * y));
        let fold = |pick: fn(&Point) -> f32, choose: fn(f32, f32) -> f32| corners.iter().map(pick).reduce(choose).unwrap_or(0.0);
        ((fold(|p| p.0, f32::min), fold(|p| p.1, f32::min)), (fold(|p| p.0, f32::max), fold(|p| p.1, f32::max)))
    }

    /// Whether the marker and whether a letter covers the point `p` (the title's letter units).
    fn at(&self, p: Point) -> (bool, bool) {
        let (along, down) = Self::axes();
        let d = (p.0 - ANCHOR.0, p.1 - ANCHOR.1);
        let local = (d.0 * along.0 + d.1 * along.1, d.0 * down.0 + d.1 * down.1);
        (self.marker_at(local), self.letter_at(local))
    }

    /// Whether a pass of the marker covers `local` (the subtitle's own frame). A pass is solid
    /// along its middle. Towards an end it is combed into fibres, each row of them ending at its
    /// own point, fewer the nearer the end.
    fn marker_at(&self, local: Point) -> bool {
        let (left, top, right, bottom) = self.bar();
        let centre = ((left + right) / 2.0, (top + bottom) / 2.0);
        // The felt's edge wanders a little, more along the pass than across it.
        let q = (
            local.0 + WANDER * (noise(local.0 * 0.06 + 3.0, local.1 * 0.33 + 41.0) - 0.5),
            local.1 + WANDER * (noise(local.0 * 0.06 + 57.0, local.1 * 0.33 + 9.0) - 0.5),
        );
        PASSES.iter().enumerate().any(|(i, &(past_left, past_right, from, height, turn))| {
            let (sin, cos) = (-turn).to_radians().sin_cos();
            let (dx, dy) = (q.0 - centre.0, q.1 - centre.1);
            let (x, y) = (centre.0 + dx * cos - dy * sin, centre.1 + dx * sin + dy * cos);
            let (start, end) = (left - past_left, right + past_right);
            let pass_top = top + from * (bottom - top);
            if x < start || x > end || y < pass_top || y > pass_top + height * (bottom - top) {
                return false;
            }
            let solid = ((x - start).min(end - x) / DRY).min(1.0);
            // Where this row's fibre ends, as a share of the dry end: rows much finer than long.
            let row = i as f32 * 37.0 + y * 2.4;
            let fibre = 0.7 * noise(x * 0.04, row) + 0.3 * noise(x * 0.35 + 9.0, row * 2.3 + 5.0);
            solid >= 1.0 || solid > ((fibre - 0.12) / 0.7).clamp(0.0, 1.0)
        })
    }

    /// Whether a letter's print covers `local` (the subtitle's own frame): inside a stencil
    /// letter and none of its bridges, its edge a little ragged, less what is worn off it.
    fn letter_at(&self, local: Point) -> bool {
        let scale = 100.0 / CAP;
        let (x, y) = ((local.0 + self.width) * scale, (local.1 + CAP) * scale);
        let (x, y) = (x + 1.4 * (noise(x * 0.3 + 3.0, y * 0.3 + 11.0) - 0.5), y + 1.4 * (noise(x * 0.3 + 71.0, y * 0.3 + 29.0) - 0.5));
        if !(0.0..=100.0).contains(&y) {
            return false;
        }
        let printed = self.letters.iter().any(|letter| {
            let x = x - letter.start;
            (0.0..=letter.width).contains(&x) && inside((x, y), &letter.shape) && !letter.bridges.iter().any(|&(left, right, bottom)| x > left && x < right && y < bottom)
        });
        // Worn off in a few patches and in many small specks.
        printed && layered_noise(x * 0.045 + 17.0, y * 0.06 + 5.0, 4) < WORN && layered_noise(x * 0.13 + 83.0, y * 0.13 + 47.0, 3) < WORN + 0.06
    }

    /// How much of the pixel (`x`, `y`) the marker and the letters cover (0 to 1 each), in a
    /// picture drawn `scale` pixels to a title's letter unit from `origin` (the title's top left
    /// in pixels): the share of 4 × 4 points in the pixel that are on them.
    pub fn cover(&self, scale: f32, origin: Point, x: usize, y: usize) -> (f32, f32) {
        let (mut marker, mut letters) = (0, 0);
        for i in 0..16 {
            let (px, py) = (x as f32 + ((i % 4) as f32 + 0.5) / 4.0, y as f32 + ((i / 4) as f32 + 0.5) / 4.0);
            let (on_marker, on_letter) = self.at(((px - origin.0) / scale, (py - origin.1) / scale));
            marker += on_marker as u32;
            letters += on_letter as u32;
        }
        (marker as f32 / 16.0, letters as f32 / 16.0)
    }
}

/// How much of the letters' print is left: it is worn off where the wear's noise (around 0.5) is
/// above this.
const WORN: f32 = 0.7;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_subtitle_is_stencilled_on_a_marker_bar() {
        let subtitle = Subtitle::new("REDACTED");
        assert_eq!(subtitle.letters.len(), 8);
        // In the subtitle's own frame: the stem of the first letter is print on marker, the
        // bridge beside the E's stem and the room around the letters are bare marker, and
        // there is nothing well above the bar.
        let x = |letter: usize, inside: f32| -subtitle.width + (subtitle.letters[letter].start + inside) * CAP / 100.0;
        let middle = -CAP / 2.0;
        assert!((0..40).filter(|&i| subtitle.letter_at((x(0, 4.0 + 0.4 * i as f32), middle))).count() > 30, "the R's stem");
        assert!(!subtitle.letter_at((x(1, STEM + BRIDGE / 2.0), -CAP * 0.9)), "the E's bridge");
        assert!(subtitle.marker_at((x(1, STEM + BRIDGE / 2.0), -CAP * 0.9)) && subtitle.marker_at((-subtitle.width - 4.0, middle)));
        assert!(!subtitle.marker_at((x(3, 30.0), -CAP - 3.0 * PAD.1)) && !subtitle.letter_at((x(3, 30.0), -CAP - 3.0 * PAD.1)));
        // Everything it draws is inside its bounds.
        let (from, to) = subtitle.bounds();
        assert!(from.0 < ANCHOR.0 - subtitle.width && to.0 > ANCHOR.0 && from.1 < ANCHOR.1 - CAP && to.1 > ANCHOR.1, "{from:?} {to:?}");
    }
}

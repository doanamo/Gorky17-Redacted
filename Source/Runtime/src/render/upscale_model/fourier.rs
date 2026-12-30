//! The Fourier transform of 64×64 pixels, several channel pairs at once: a large convolution becomes a
//! multiplication per frequency.

use std::sync::LazyLock;

/// The transform's side.
pub const SIDE: usize = 64;
/// The transforms made at once.
pub const LANES: usize = 8;

/// A complex number per lane.
#[derive(Clone, Copy)]
pub struct Complex {
    pub re: [f32; LANES],
    pub im: [f32; LANES],
}

impl Complex {
    pub const ZERO: Complex = Complex { re: [0.0; LANES], im: [0.0; LANES] };

    #[inline(always)]
    fn plus(&self, o: &Complex) -> Complex {
        let mut r = *self;
        for i in 0..LANES {
            r.re[i] += o.re[i];
            r.im[i] += o.im[i];
        }
        r
    }

    #[inline(always)]
    fn minus(&self, o: &Complex) -> Complex {
        let mut r = *self;
        for i in 0..LANES {
            r.re[i] -= o.re[i];
            r.im[i] -= o.im[i];
        }
        r
    }

    /// Times i.
    #[inline(always)]
    fn turned(&self) -> Complex {
        let mut r = Complex { re: self.im, im: self.re };
        for i in 0..LANES {
            r.re[i] = -r.re[i];
        }
        r
    }

    #[inline(always)]
    fn times(&self, (re, im): (f32, f32)) -> Complex {
        let mut r = Complex::ZERO;
        for i in 0..LANES {
            r.re[i] = self.re[i] * re - self.im[i] * im;
            r.im[i] = self.re[i] * im + self.im[i] * re;
        }
        r
    }
}

/// exp(−2πi k / 64).
static ROOTS: LazyLock<[(f32, f32); SIDE]> = LazyLock::new(|| {
    std::array::from_fn(|k| {
        let angle = -std::f64::consts::TAU * k as f64 / SIDE as f64;
        (angle.cos() as f32, angle.sin() as f32)
    })
});

/// One of the three steps of a transform of 64 (Stockham's, four parts at a time): `apart` is 1, 4, 16.
#[inline(always)]
fn step<const BACK: bool>(roots: &[(f32, f32); SIDE], from: &[Complex; SIDE], to: &mut [Complex; SIDE], apart: usize) {
    let quarter = SIDE / apart / 4;
    for p in 0..quarter {
        let mut roots = [roots[p * apart], roots[2 * p * apart % SIDE], roots[3 * p * apart % SIDE]];
        if BACK {
            roots.iter_mut().for_each(|r| r.1 = -r.1);
        }
        for q in 0..apart {
            let at = |i: usize| q + apart * (p + i * quarter);
            let (a, b, c, d) = (&from[at(0)], &from[at(1)], &from[at(2)], &from[at(3)]);
            let (ac, a_c) = (a.plus(c), a.minus(c));
            let (bd, b_d) = (b.plus(d), b.minus(d).turned());
            let (one, three) = if BACK { (a_c.plus(&b_d), a_c.minus(&b_d)) } else { (a_c.minus(&b_d), a_c.plus(&b_d)) };
            let at = q + apart * 4 * p;
            to[at] = ac.plus(&bd);
            to[at + apart] = one.times(roots[0]);
            to[at + 2 * apart] = ac.minus(&bd).times(roots[1]);
            to[at + 3 * apart] = three.times(roots[2]);
        }
    }
}

/// Transforms 64 values; `BACK` with the opposite sign, not divided by 64.
#[inline(always)]
fn transform<const BACK: bool>(line: &mut [Complex; SIDE]) {
    let (mut a, mut b) = ([Complex::ZERO; SIDE], [Complex::ZERO; SIDE]);
    step::<BACK>(&ROOTS, line, &mut a, 1);
    step::<BACK>(&ROOTS, &a, &mut b, 4);
    step::<BACK>(&ROOTS, &b, line, 16);
}

/// Transforms a square of `SIDE` rows of `SIDE`.
pub fn transform_square<const BACK: bool>(square: &mut [Complex]) {
    let rows = square.as_chunks_mut::<SIDE>().0;
    rows.iter_mut().for_each(transform::<BACK>);
    for x in 0..SIDE {
        let mut column = std::array::from_fn(|y| rows[y][x]);
        transform::<BACK>(&mut column);
        rows.iter_mut().zip(column).for_each(|(row, v)| row[x] = v);
    }
}

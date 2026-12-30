//! Four numbers in one vector register, for the CPU engine's hottest loops (cpu.rs): the compiler
//! turns those into vector instructions only by luck. Elsewhere than on ARM, plain numbers.

/// The numbers in a `Lanes`.
pub const COUNT: usize = 4;

#[cfg(target_arch = "aarch64")]
mod kind {
    use std::arch::aarch64::*;

    #[derive(Clone, Copy)]
    pub struct Lanes(float32x4_t);

    // SAFETY (all): every ARM processor of 64 bits has these instructions; the pointers are to arrays of four.
    impl Lanes {
        #[inline(always)]
        pub fn all(v: f32) -> Lanes {
            Lanes(unsafe { vdupq_n_f32(v) })
        }

        #[inline(always)]
        pub fn of(v: &[f32; 4]) -> Lanes {
            Lanes(unsafe { vld1q_f32(v.as_ptr()) })
        }

        #[inline(always)]
        pub fn put(self, v: &mut [f32; 4]) {
            unsafe { vst1q_f32(v.as_mut_ptr(), self.0) }
        }

        #[inline(always)]
        pub fn plus(self, o: Lanes) -> Lanes {
            Lanes(unsafe { vaddq_f32(self.0, o.0) })
        }

        #[inline(always)]
        pub fn minus(self, o: Lanes) -> Lanes {
            Lanes(unsafe { vsubq_f32(self.0, o.0) })
        }

        /// This + a × b.
        #[inline(always)]
        pub fn plus_product(self, a: Lanes, b: Lanes) -> Lanes {
            Lanes(unsafe { vfmaq_f32(self.0, a.0, b.0) })
        }
    }
}

#[cfg(not(target_arch = "aarch64"))]
mod kind {
    #[derive(Clone, Copy)]
    pub struct Lanes([f32; 4]);

    impl Lanes {
        #[inline(always)]
        pub fn all(v: f32) -> Lanes {
            Lanes([v; 4])
        }

        #[inline(always)]
        pub fn of(v: &[f32; 4]) -> Lanes {
            Lanes(*v)
        }

        #[inline(always)]
        pub fn put(self, v: &mut [f32; 4]) {
            *v = self.0;
        }

        #[inline(always)]
        pub fn plus(self, o: Lanes) -> Lanes {
            Lanes(std::array::from_fn(|i| self.0[i] + o.0[i]))
        }

        #[inline(always)]
        pub fn minus(self, o: Lanes) -> Lanes {
            Lanes(std::array::from_fn(|i| self.0[i] - o.0[i]))
        }

        /// This + a × b.
        #[inline(always)]
        pub fn plus_product(self, a: Lanes, b: Lanes) -> Lanes {
            Lanes(std::array::from_fn(|i| self.0[i] + a.0[i] * b.0[i]))
        }
    }
}

pub use kind::Lanes;

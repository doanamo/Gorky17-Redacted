//! spray.rs: a hit's blood in flight, as a liquid of particles (`Runtime/Blood.md`, "In flight").
//!
//! Each particle is pushed away from neighbours that are too near and drawn to those a little
//! further off (double density relaxation: Clavet, Beaudoin and Poulin, "Particle-based
//! Viscoelastic Fluid Simulation", 2005), so what leaves the wound together flies as threads and
//! sheets, which tear into drops where they are stretched. Lengths are metres, x and y along the
//! ground, z up; volumes are cubic centimetres.

use crate::render::fire_burst::{Dice, FALLS};

pub type Vector = [f32; 3];

/// How far two particles feel each other.
const REACH: f32 = 0.0235;
/// The density the liquid keeps to, how hard it is drawn to that, and how hard two particles
/// push each other apart when close. (`VOLUME` of liquid each, evenly spread, have a density of 4.4;
/// the push takes some of that.)
const DENSITY: f32 = 5.0;
const DRAWN: f32 = 6.5;
const APART: f32 = 14.0;
/// How soon two particles near each other fly on together (1 / s). Also those that fly apart: damped only as
/// they met, a drop shook itself to pieces as it drew together.
const VISCOUS: f32 = 45.0;
/// How much the air slows a particle in the liquid, and one alone (1 / s).
const SLOWS: f32 = 0.35;
const SLOWS_ALONE: f32 = 2.2;

/// A particle of the liquid, a drip from the wound and a fine speck of blood, in cubic centimetres.
const VOLUME: f32 = 1.25;
const SPECK: [f32; 2] = [0.02, 0.30];
/// How many particles a hit of the usual size throws, how many specks fly beside them, and how
/// many drops fall from the wound afterwards, over how long (seconds).
const PARTICLES: f32 = 320.0;
const SPECKS: f32 = 260.0;
const DRIPS: f32 = 16.0;
const DRIPS_FOR: f32 = 1.3;
/// The jets the liquid leaves the wound in, and how many of ten particles go back toward the attacker.
const JETS: usize = 8;
const BACKWARD: usize = 3;
const BACK: f32 = 0.38;
/// The wound's radius, and a jet's.
const WOUND: f32 = 0.045;
const JET: f32 = 0.013;
/// How far from the wound's middle a jet starts.
const OUT: f32 = 0.09;

/// How many of the particles that land hard throw up specks; for how long one goes on along the
/// ground at most (seconds), and how far to the sides (metres).
const SHATTERS: f32 = 0.6;
const SLIDES: f32 = 0.045;
const SCATTERS: f32 = 0.045;

/// A particle: where it is, how it flies, and how much blood it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Drop {
    pub at: Vector,
    pub way: Vector,
    pub volume: f32,
    /// A fine speck, which the others don't feel.
    pub alone: bool,
}

/// A particle that has reached the ground: where, how it flew, and its volume.
#[derive(Clone, Copy, Debug)]
pub struct Landed {
    pub at: [f32; 2],
    pub way: Vector,
    pub volume: f32,
}

/// The blood of one hit.
pub struct Spray {
    /// What has not left the wound yet, by when it does (the last first).
    coming: Vec<(f32, Drop)>,
    pub drops: Vec<Drop>,
    age: f32,
    dice: Dice,
}

/// One of the jets: its way, its speed, when it starts and for how long, and how wide it fans out.
struct Jet {
    from: Vector,
    way: Vector,
    speed: f32,
    start: f32,
    lasts: f32,
    /// How its way turns while it lasts, and how much it frays.
    turns: Vector,
    fan: f32,
}

impl Spray {
    /// The blood of a wound at `wound`; `away` is the way the hit went (a unit vector over the
    /// ground), `much` how much blood there is, 1 for the usual.
    pub fn new(seed: u32, wound: Vector, away: [f32; 2], much: f32) -> Spray {
        let mut dice = Dice(seed.wrapping_mul(0x9e37_79b1) ^ 0x51d3_a7c9);
        let around = away[1].atan2(away[0]);
        let way = |turn: f32, up: f32| [up.cos() * turn.cos(), up.cos() * turn.sin(), up.sin()];
        // Roughly normal: dense in the middle.
        fn near(dice: &mut Dice, width: f32) -> f32 {
            (dice.roll() + dice.roll() + dice.roll() - 1.5) * width
        }
        let mut coming = Vec::new();
        let jets: Vec<Jet> = (0..JETS).map(|i| {
            // The last ones go back toward the attacker, slower.
            let back = i + BACKWARD >= JETS;
            let turn = around + if back { std::f32::consts::PI } else { 0.0 } + near(&mut dice, if back { 1.5 } else { 1.1 });
            let up = dice.between(-0.05, 0.95);
            // The first of each side are the slow, thick ones.
            let first = i == 0 || i + 1 == JETS;
            let way = way(turn, up);
            Jet {
                // Out of the body on its own side: started in one place, jets to both sides stopped each other.
                from: std::array::from_fn(|k| wound[k] + OUT * way[k] + near(&mut dice, WOUND)),
                way,
                speed: if first { dice.between(1.3, 2.4) } else if back { dice.between(1.6, 3.2) } else { dice.between(1.8, 4.2) },
                start: dice.between(0.0, 0.05),
                lasts: dice.between(0.10, 0.22),
                turns: std::array::from_fn(|_| near(&mut dice, 0.7)),
                fan: if first { 0.02 } else { dice.between(0.03, 0.15) },
            }
        }).collect();
        let from = |dice: &mut Dice, radius: f32| -> Vector { std::array::from_fn(|k| wound[k] + near(dice, radius)) };
        for _ in 0..(PARTICLES * much) as usize {
            let jet = if dice.roll() < BACK { &jets[JETS - 1 - (dice.roll().powf(1.8) * BACKWARD as f32 * 0.999) as usize] } else { &jets[(dice.roll().powf(1.8) * (JETS - BACKWARD) as f32 * 0.999) as usize] };
            // A jet starts hard and dies down: its last blood is slow and falls near the wound.
            let share = dice.roll();
            let speed = jet.speed * (1.0 - 0.75 * share * share) * dice.between(0.97, 1.03);
            let sent: Vector = std::array::from_fn(|k| speed * (jet.way[k] + (share - 0.5) * jet.turns[k] + near(&mut dice, jet.fan)));
            coming.push((jet.start + jet.lasts * share, Drop { at: std::array::from_fn(|k| jet.from[k] + near(&mut dice, JET)), way: sent, volume: VOLUME, alone: false }));
        }
        for _ in 0..(SPECKS * much) as usize {
            let back = dice.roll() < 0.3;
            let turn = around + if back { std::f32::consts::PI } else { 0.0 } + near(&mut dice, 1.5);
            let sent = way(turn, dice.between(-0.1, 1.0)).map(|v| v * dice.between(1.2, 5.2));
            let volume = SPECK[0] + (SPECK[1] - SPECK[0]) * dice.roll().powi(3);
            coming.push((dice.between(0.0, 0.05), Drop { at: from(&mut dice, WOUND), way: sent, volume, alone: true }));
        }
        for i in 0..(DRIPS * much) as usize {
            // More and more seldom.
            let when = 0.12 + DRIPS_FOR * ((i as f32 + dice.roll()) / (DRIPS * much)).powf(1.6);
            let sent = way(dice.between(0.0, std::f32::consts::TAU), 0.0).map(|v| v * dice.between(0.0, 0.35));
            coming.push((when, Drop { at: from(&mut dice, WOUND), way: sent, volume: dice.between(0.3, 1.1), alone: false }));
        }
        coming.sort_by(|a, b| b.0.total_cmp(&a.0));
        Spray { coming, drops: Vec::new(), age: 0.0, dice }
    }

    /// Whether all of it has landed.
    pub fn over(&self) -> bool {
        self.coming.is_empty() && self.drops.is_empty()
    }

    /// `step` seconds further on, over the ground at the height `ground` gives; what lands goes to `landed`.
    pub fn step(&mut self, step: f32, ground: impl Fn([f32; 2]) -> f32, landed: &mut Vec<Landed>) {
        self.age += step;
        while self.coming.last().is_some_and(|c| c.0 <= self.age) {
            self.drops.extend(self.coming.pop().map(|c| c.1));
        }
        for d in &mut self.drops {
            d.way[2] -= FALLS * step;
            let slower = (-step * if d.alone { SLOWS_ALONE } else { SLOWS }).exp();
            d.way = d.way.map(|v| v * slower);
        }
        let pairs = self.pairs();
        // Neighbours take on some of each other's speed.
        for &(i, j) in &pairs {
            let (near, _) = nearness(&self.drops[i], &self.drops[j]);
            let share = 0.5 * (step * near * VISCOUS).min(1.0);
            for k in 0..3 {
                let push = share * (self.drops[i].way[k] - self.drops[j].way[k]);
                self.drops[i].way[k] -= push;
                self.drops[j].way[k] += push;
            }
        }
        let before: Vec<Vector> = self.drops.iter().map(|d| d.at).collect();
        for d in &mut self.drops {
            d.at = std::array::from_fn(|k| d.at[k] + d.way[k] * step);
        }
        self.settle(step, &pairs);
        for (d, before) in self.drops.iter_mut().zip(&before) {
            d.way = std::array::from_fn(|k| (d.at[k] - before[k]) / step);
        }
        self.land(ground, landed);
    }

    /// The particles near enough to feel each other in this step.
    fn pairs(&self) -> Vec<(usize, usize)> {
        // By their places along x: a hit's few hundred need no grid.
        let mut order: Vec<usize> = (0..self.drops.len()).filter(|&i| !self.drops[i].alone).collect();
        order.sort_by(|&a, &b| self.drops[a].at[0].total_cmp(&self.drops[b].at[0]));
        let mut pairs = Vec::new();
        for (n, &i) in order.iter().enumerate() {
            let a = &self.drops[i].at;
            for &j in &order[n + 1..] {
                let b = &self.drops[j].at;
                if b[0] - a[0] > REACH {
                    break;
                }
                if (0..3).map(|k| (b[k] - a[k]) * (b[k] - a[k])).sum::<f32>() < REACH * REACH {
                    pairs.push((i, j));
                }
            }
        }
        pairs
    }

    /// The double density relaxation: neighbours moved toward the density the liquid keeps to.
    fn settle(&mut self, step: f32, pairs: &[(usize, usize)]) {
        let mut density = vec![[0.0f32; 2]; self.drops.len()];
        for &(i, j) in pairs {
            let near = nearness(&self.drops[i], &self.drops[j]).0;
            for n in [i, j] {
                density[n][0] += near * near;
                density[n][1] += near * near * near;
            }
        }
        for &(i, j) in pairs {
            let (near, way) = nearness(&self.drops[i], &self.drops[j]);
            if near <= 0.0 {
                continue;
            }
            let pressure = 0.5 * DRAWN * (density[i][0] + density[j][0] - 2.0 * DENSITY);
            let close = 0.5 * APART * (density[i][1] + density[j][1]);
            // (Never further than a tenth of the reach at once.)
            let push = (0.5 * step * step * (pressure * near + close * near * near)).clamp(-0.1 * REACH, 0.1 * REACH);
            for k in 0..3 {
                self.drops[i].at[k] -= push * way[k];
                self.drops[j].at[k] += push * way[k];
            }
        }
    }

    /// Takes out what has reached the ground; a hard landing throws up a few specks.
    fn land(&mut self, ground: impl Fn([f32; 2]) -> f32, landed: &mut Vec<Landed>) {
        let mut thrown = Vec::new();
        let dice = &mut self.dice;
        self.drops.retain(|d| {
            let at = [d.at[0], d.at[1]];
            let floor = ground(at);
            if d.at[2] > floor {
                return true;
            }
            let mut left = d.volume;
            let hard = !d.alone && d.way[2] < -1.6;
            if hard && dice.roll() < SHATTERS {
                for _ in 0..1 + (dice.roll() * 3.5) as usize {
                    let volume = d.volume * dice.between(0.015, 0.11);
                    let (turn, speed) = (dice.between(0.0, std::f32::consts::TAU), dice.between(0.2, 0.9));
                    let way = [0.55 * d.way[0] + speed * turn.cos(), 0.55 * d.way[1] + speed * turn.sin(), dice.between(0.5, 1.4)];
                    thrown.push(Drop { at: [at[0], at[1], floor + 1e-3], way, volume, alone: true });
                    left -= volume;
                }
            }
            // It bursts on along its way and to the sides: laid down where they touched, the
            // particles of one drop made a round disc.
            let slid = if hard { dice.between(0.0, SLIDES) } else { 0.0 };
            let wide = if hard { SCATTERS } else { 0.0 };
            let at = std::array::from_fn(|k| at[k] + slid * d.way[k] + wide * (dice.roll() + dice.roll() - 1.0));
            landed.push(Landed { at, way: d.way, volume: left });
            false
        });
        self.drops.extend(thrown);
    }
}

/// How near two particles are, 1 at the same place and 0 out of reach, and the way from the first to the second.
fn nearness(a: &Drop, b: &Drop) -> (f32, Vector) {
    let off: Vector = std::array::from_fn(|k| b.at[k] - a.at[k]);
    let far = off.iter().map(|v| v * v).sum::<f32>().sqrt();
    if far < 1e-6 {
        return (1.0, [0.0, 0.0, 1.0]);
    }
    ((1.0 - far / REACH).max(0.0), off.map(|v| v / far))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::blood::STEP;

    fn whole(seed: u32) -> (Vec<Landed>, f32) {
        let mut spray = Spray::new(seed, [0.0, 0.0, 0.8], [1.0, 0.0], 1.0);
        let (mut landed, mut time) = (Vec::new(), 0.0);
        while !spray.over() {
            spray.step(STEP, |_| 0.0, &mut landed);
            time += STEP;
            assert!(time < 6.0, "it all lands");
            assert!(spray.drops.iter().all(|d| d.at.iter().chain(&d.way).all(|v| v.is_finite() && v.abs() < 20.0)));
        }
        (landed, time)
    }

    #[test]
    fn all_of_the_blood_lands_near_and_most_of_it_beyond_the_wound() {
        for seed in 0..12 {
            let thrown: f32 = Spray::new(seed, [0.0, 0.0, 0.8], [1.0, 0.0], 1.0).coming.iter().map(|c| c.1.volume).sum();
            let (landed, time) = whole(seed);
            let all: f32 = landed.iter().map(|l| l.volume).sum();
            assert!((all - thrown).abs() < 0.01 * thrown, "{all} of {thrown}");
            assert!((1.0..3.5).contains(&time), "{time} s");
            let far = landed.iter().map(|l| l.at[0].hypot(l.at[1])).fold(0.0, f32::max);
            assert!((0.8..5.0).contains(&far), "{far} m");
            let beyond: f32 = landed.iter().filter(|l| l.at[0] > 0.0).map(|l| l.volume).sum();
            assert!(beyond > 0.5 * all, "{beyond} of {all}");
        }
    }

    #[test]
    fn a_drop_of_the_liquid_holds_together() {
        // Particles at rest as far apart as their volume gives, falling: they don't fly apart.
        let mut spray = Spray::new(1, [0.0; 3], [1.0, 0.0], 0.0);
        spray.drops = (0..27).map(|i| Drop { at: [0, 1, 2].map(|k| 0.0108 * (i / [1, 3, 9][k] % 3) as f32), way: [0.0; 3], volume: VOLUME, alone: false }).collect();
        for _ in 0..240 {
            spray.step(STEP, |_| -1e9, &mut Vec::new());
        }
        let middle: Vector = std::array::from_fn(|k| spray.drops.iter().map(|d| d.at[k]).sum::<f32>() / 27.0);
        let wide = spray.drops.iter().map(|d| (0..3).map(|k| (d.at[k] - middle[k]).powi(2)).sum::<f32>().sqrt()).fold(0.0, f32::max);
        assert!((0.012..0.05).contains(&wide), "{wide} m");
    }

    #[test]
    fn the_same_hit_bleeds_the_same() {
        let places = |seed| whole(seed).0.iter().map(|l| l.at).collect::<Vec<_>>();
        assert_eq!(places(3), places(3));
        assert_ne!(places(3), places(4));
    }
}

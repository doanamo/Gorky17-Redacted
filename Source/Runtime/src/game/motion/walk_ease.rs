//! walk_ease.rs: characters gather speed as they set off and slow down as they arrive.
//!
//! **The original** (`Runtime/Motion.md`, "Walking"): a walk moves by the same step every tick, from
//! the first to the last, and stops at once while the legs still blend into the standing pose. In
//! a battle each square on the way is a walk of its own: near enough to it the character is put
//! onto it and takes the next walk's first step in the same tick, so it jerks forward there.
//!
//! **How:** a walking fighter is drawn at the mean of its places at the last `TICKS` ticks
//! (characters.rs blends these between ticks): its speed grows and falls evenly over that many
//! ticks, a longer step is spread over them, a corner is rounded, and it ends exactly on its
//! place. On the way it is drawn (`TICKS` - 1) / 2 ticks behind. The game's own place is
//! untouched. A character moved by anything but a walk is drawn where it is.
//!
//! `--no-smooth-walking` turns this off (the original).

use bridge::battle::{ACTION_WALK, ACTION_WALK_FREELY};
use bridge::characters::Character;

/// Over how many ticks a walk's speed grows and falls. The game blends the legs into the standing
/// pose over 9.
const TICKS: usize = 6;

/// A character's places at the last ticks.
#[derive(Clone, Copy)]
pub struct Places {
    tick: u32,
    /// The newest first.
    last: [[f32; 3]; TICKS],
    /// It was walking at the end of the newest tick.
    walked: bool,
}

/// True while the character's current step is a walk.
pub fn walks(character: Character) -> bool {
    character.action().get().is_some_and(|step| matches!(step.kind().get(), ACTION_WALK | ACTION_WALK_FREELY))
}

impl Places {
    pub fn new(tick: u32, now: [f32; 3]) -> Self {
        Places { tick, last: [now; TICKS], walked: false }
    }

    /// The place to draw at on `tick`, when the game has the character at `now`. `most` is the
    /// longest move, and the most ticks since the last call, that can still be walking.
    pub fn eased(&mut self, tick: u32, now: [f32; 3], walks: bool, most: (f32, u32)) -> [f32; 3] {
        let gap = tick.wrapping_sub(self.tick);
        let before = self.last[0];
        // The walk's last step ends it, so it counts by the tick before.
        let walked = now == before || walks || self.walked;
        if gap > most.1 || !walked || (gap == 0 && now != before) || (0..3).any(|i| (now[i] - before[i]).abs() > most.0) {
            *self = Places { walked: walks, ..Places::new(tick, now) };
            return now;
        }
        for k in 1..=gap {
            let share = k as f32 / gap as f32;
            self.last.rotate_right(1);
            self.last[0] = if k == gap { now } else { std::array::from_fn(|i| before[i] + (now[i] - before[i]) * share) };
        }
        (self.tick, self.walked) = (tick, walks);
        // As a way from `now`, so that a character that stands is exactly at its place.
        std::array::from_fn(|i| now[i] + self.last.iter().map(|place| place[i] - now[i]).sum::<f32>() / TICKS as f32)
    }
}

#[cfg(test)]
mod tests {
    use super::{Places, TICKS};

    const MOST: (f32, u32) = (64.0, 8);

    #[test]
    fn a_walk_starts_and_stops_gently() {
        // Two squares as the game walks them in a battle, the longer step between them.
        let mut steps = vec![3.2; 10];
        steps.push(5.9);
        steps.extend([3.2; 9]);
        steps.push(2.8);
        let mut places = Places::new(0, [0.0; 3]);
        let (mut x, mut drawn, mut moves) = (0.0, 0.0, Vec::new());
        for tick in 1..=steps.len() + TICKS {
            let step = steps.get(tick - 1);
            x += step.unwrap_or(&0.0);
            let at = places.eased(tick as u32, [x, 0.0, 0.0], tick < steps.len(), MOST)[0];
            moves.push(at - drawn);
            drawn = at;
        }
        assert_eq!(drawn, x);
        assert!(moves[0] < 0.6 && moves[steps.len() + TICKS - 2] < 0.6, "{moves:?}");
        assert!(moves.windows(2).all(|m| (m[1] - m[0]).abs() < 0.6), "{moves:?}");
    }

    #[test]
    fn other_moves_are_not_eased() {
        let mut places = Places::new(0, [0.0; 3]);
        // Carried or pushed, placed far off, moved without a tick.
        assert_eq!(places.eased(1, [3.0, 0.0, 0.0], false, MOST), [3.0, 0.0, 0.0]);
        assert_eq!(places.eased(2, [300.0, 0.0, 0.0], true, MOST), [300.0, 0.0, 0.0]);
        assert_eq!(places.eased(2, [303.0, 0.0, 0.0], true, MOST), [303.0, 0.0, 0.0]);
        assert_eq!(places.eased(20, [306.0, 0.0, 0.0], true, MOST), [306.0, 0.0, 0.0]);
    }

    #[test]
    fn a_slow_frame_goes_on_as_the_ticks_would() {
        let (mut each, mut slow) = (Places::new(0, [0.0; 3]), Places::new(0, [0.0; 3]));
        let mut at = [0.0; 3];
        for tick in 1..=4 {
            at = each.eased(tick, [3.0 * tick as f32, 0.0, 0.0], true, MOST);
        }
        assert!((slow.eased(4, [12.0, 0.0, 0.0], true, MOST)[0] - at[0]).abs() < 1e-4);
    }
}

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
//! **Ahead:** the rest of a walk is in the character's action queue, so where it will be drawn is
//! known up to its end (`Places::ahead`, `Way`): the feet are placed by it (feet.rs).
//!
//! `--no-smooth-walking` turns this off (the original).

use crate::game::battle::turn_speed::Ahead;
use bridge::battle::{ACTION_TURN, ACTION_WALK, ACTION_WALK_FREELY};
use bridge::characters::{ACTION_QUEUE_LENGTH, Character, QueuedAction};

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

/// The most ticks a walk is worked out ahead.
const FAR: usize = 90;
/// How near a point the game takes for reached, in steps (squared).
const REACHED: f32 = 1.5;

/// The character's current step and those queued behind it.
pub fn steps_ahead(character: Character) -> impl Iterator<Item = QueuedAction> {
    let (next, end) = (character.queue_read().get(), character.queue_write().get());
    let queued = (0..ACTION_QUEUE_LENGTH).map(move |i| (next + i) % ACTION_QUEUE_LENGTH).take_while(move |&i| i != end);
    character.action().get().into_iter().chain(queued.map(move |i| character.queued(i)))
}

/// A step of a walk that is still to come.
#[derive(Clone, Copy, Debug)]
pub enum Next {
    /// To a point, and whether it is put onto it.
    Walk([f32; 3], bool),
    /// A turn at a corner: some characters stand until it is done.
    Turn(f32),
}

/// What is left of the walk the character is on, up to its last point.
pub fn walk_ahead(character: Character) -> Vec<Next> {
    let steps = steps_ahead(character).map_while(|step| match step.kind().get() {
        kind @ (ACTION_WALK | ACTION_WALK_FREELY) => Some(Next::Walk(step.walk_point(), kind == ACTION_WALK)),
        ACTION_TURN => Some(Next::Turn(step.turn_angle())),
        _ => None,
    });
    let mut steps: Vec<Next> = steps.collect();
    let walks = steps.iter().rposition(|step| matches!(step, Next::Walk(..))).map_or(0, |last| last + 1);
    steps.truncate(walks);
    steps
}

/// Where a character is drawn from now on: a place on the ground for each tick, from the one the
/// drawing blends from.
#[derive(Clone, Debug)]
pub struct Way {
    places: Vec<[f32; 2]>,
    /// How far the drawing is past the first.
    now: f32,
    /// It stops at the last place.
    ends: bool,
}

impl Way {
    pub fn new(places: Vec<[f32; 2]>, now: f32, ends: bool) -> Self {
        Way { places, now, ends }
    }
    /// The way as it is `ticks` later.
    pub fn later(&self, ticks: f32) -> Self {
        Way { now: self.now + ticks, ..self.clone() }
    }
    pub fn ends(&self) -> bool {
        self.ends
    }
    pub fn end(&self) -> [f32; 2] {
        self.places[self.places.len() - 1]
    }
    /// The place `ticks` from now.
    pub fn at(&self, ticks: f32) -> [f32; 2] {
        let last = self.places.len() - 1;
        let time = (self.now + ticks).clamp(0.0, last as f32);
        let (a, b) = (self.places[time as usize], self.places[(time as usize + 1).min(last)]);
        std::array::from_fn(|i| a[i] + (b[i] - a[i]) * time.fract())
    }
    /// How far it goes from `ticks` from now to its end.
    pub fn left(&self, ticks: f32) -> f32 {
        let next = ((self.now + ticks).max(0.0) as usize + 1).min(self.places.len());
        let mut at = self.at(ticks);
        self.places[next..].iter().fold(0.0, |way, &place| {
            let more = (place[0] - at[0]).hypot(place[1] - at[1]);
            at = place;
            way + more
        })
    }
    /// How many ticks from now it has only `way` left.
    pub fn ticks_to(&self, way: f32) -> f32 {
        let mut before = self.left(0.0);
        if before <= way {
            return 0.0;
        }
        let mut ticks = 0.0;
        for i in self.now as usize + 1..self.places.len() {
            let next = i as f32 - self.now;
            let left = self.left(next);
            if left <= way {
                return ticks + (next - ticks) * (before - way) / (before - left).max(1e-6);
            }
            (before, ticks) = (left, next);
        }
        ticks
    }
    /// How many ticks from now the body stops.
    pub fn ticks(&self) -> f32 {
        self.ticks_to(0.01)
    }
    /// The way it goes `ticks` from now, or went last (radians); none when it doesn't move.
    pub fn heading(&self, ticks: f32) -> Option<f32> {
        let from = ((self.now + ticks).max(0.0) as usize).min(self.places.len().saturating_sub(2));
        (0..=from).rev().chain(from..self.places.len()).find_map(|i| {
            let (a, b) = (self.places[i], self.places.get(i + 1)?);
            let way = [b[0] - a[0], b[1] - a[1]];
            (way[0].hypot(way[1]) > 0.05).then(|| way[1].atan2(way[0]))
        })
    }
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
        self.mean()
    }

    fn mean(&self) -> [f32; 3] {
        let now = self.last[0];
        std::array::from_fn(|i| now[i] + self.last.iter().map(|place| place[i] - now[i]).sum::<f32>() / TICKS as f32)
    }

    /// The places it will be drawn at on the ticks after this one, on the walk `steps` by `step` a
    /// tick and turning as `turn` does, by the game's own rule, and whether they reach its end.
    pub fn ahead(&self, steps: &[Next], step: f32, mut turn: Ahead) -> (Vec<[f32; 2]>, bool) {
        let (mut last, mut places) = (*self, Vec::new());
        let (mut steps, mut still) = (steps.iter().peekable(), 0);
        while still < TICKS && places.len() < FAR {
            let mut now = last.last[0];
            // A step that is done sets off the next one in the same tick.
            loop {
                match steps.peek() {
                    Some(&&Next::Walk(to, onto)) if step > 0.0 => {
                        let far = (0..3).map(|i| (to[i] - now[i]).powi(2)).sum::<f32>();
                        if far <= step * step * REACHED {
                            now = if onto { to } else { now };
                            steps.next();
                            continue;
                        }
                        turn.step((to[1] - now[1]).atan2(to[0] - now[0]), true);
                        now = std::array::from_fn(|i| now[i] + (to[i] - now[i]) * step / far.sqrt());
                    }
                    Some(&&Next::Turn(angle)) => {
                        if turn.step(angle, false) {
                            steps.next();
                            continue;
                        }
                    }
                    _ => still += 1,
                }
                break;
            }
            last.last.rotate_right(1);
            last.last[0] = now;
            let at = last.mean();
            places.push([at[0], at[1]]);
        }
        (places, still >= TICKS)
    }
}

#[cfg(test)]
mod tests {
    use super::{Next, Places, TICKS, Way};
    use crate::game::battle::turn_speed::Ahead;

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
    fn the_way_ahead_is_the_one_walked() {
        // Two squares on, round a corner: the game's rule, a tick at a time.
        let (points, step) = ([[10.0, 0.0, 0.0], [20.0, 0.0, 0.0], [28.0, 8.0, 0.0]], 1.2);
        let mut places = Places::new(0, [0.0; 3]);
        let first = places.ahead(&points.map(|to| Next::Walk(to, true)), step, Ahead::at_once());
        assert!(first.1);
        let (mut at, mut left, mut drawn) = ([0.0f32; 3], &points[..], Vec::new());
        for tick in 1..=first.0.len() as u32 {
            let far = |at: [f32; 3], to: [f32; 3]| (to[0] - at[0]).hypot(to[1] - at[1]);
            if left.first().is_some_and(|p| far(at, *p) <= step * 1.5f32.sqrt()) {
                at = left[0];
                left = &left[1..];
            }
            if let Some(to) = left.first() {
                let away = far(at, *to);
                at = [at[0] + (to[0] - at[0]) * step / away, at[1] + (to[1] - at[1]) * step / away, 0.0];
            }
            let now = places.eased(tick, at, !left.is_empty(), MOST);
            drawn.push([now[0], now[1]]);
        }
        assert!(first.0.iter().zip(&drawn).all(|(a, b)| (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-3), "{:?}\n{drawn:?}", first.0);
        let way = Way::new(first.0, 0.0, true);
        assert!((way.left(0.0) - way.left(5.5) - (0..11).map(|i| (way.at(i as f32 / 2.0 + 0.5)[0] - way.at(i as f32 / 2.0)[0]).abs()).sum::<f32>()).abs() < 1e-3);
        assert!((way.left(way.ticks_to(5.0)) - 5.0).abs() < 1e-3);
        assert_eq!(way.at(way.ticks() + 9.0), way.end());
        assert!((way.heading(1.0).unwrap()).abs() < 1e-3 && (way.heading(80.0).unwrap() - std::f32::consts::FRAC_PI_4).abs() < 1e-3);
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

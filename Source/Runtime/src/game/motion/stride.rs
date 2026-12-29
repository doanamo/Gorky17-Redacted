//! stride.rs: a walking character's legs step as far as its body is drawn moving.
//!
//! **The original** (`Runtime/Motion.md`, "Walking"): the walk's animation goes on by a frame a
//! tick, but only after the 9 ticks that blend the pose before into its first frame, so the feet
//! slide for about a square as a walk starts; when it ends, the legs mostly jump from mid-stride
//! to standing. With the body drawn slowing down (walk_ease.rs) the feet slid there too.
//!
//! **How:** for each drawing the pose is worked out here and given to the game as the
//! animation's own. The walk's animation goes on by the share of a full step the body is drawn
//! moving, from the first tick to the last; its share of the pose (`Stride::share`) grows and
//! falls with that speed, over `SETTLE` ticks at least when it falls. The rest is the pose the
//! character stood in before the walk or, after it, the one the game now plays. The body and its
//! animated attachments go together. The game's own players go on as they were: they decide the
//! sounds, whose steps `start` keeps the legs in time with.
//!
//! Part of `--smooth-walking`. With `--log-camera` a line per character and drawing.

use super::feet::turning::{self, Instant, Turning};
use super::feet::{self, Arrival, Feet, Gait, Moment, Stand};
use super::walk_ease::Way;
use bridge::characters::Character;
use bridge::models::{Animation, AnimationPlayer, BLEND_INTO_NEW, Pose};
use std::cell::RefCell;
use std::rc::Rc;

/// The fewest ticks from the full stride to standing.
const SETTLE: f32 = 9.0;
/// The walk's frame as it starts, at `rate` frames a tick: the game's own starts 10 frames late,
/// ours is drawn 2.5 ticks behind.
fn start(rate: f32) -> f32 {
    2.5 * rate - 10.0
}

/// How quickly the body follows what its legs need out of the ordinary step (a tick).
const EASED: f32 = 1.5;
/// A dip this small is none (model units).
const GONE: f32 = 0.005;

/// A model's (the body's or an attachment's) part in the stride.
#[derive(Clone, Default)]
struct Part {
    /// The walk's animation: none before the first walk.
    walk: Option<Animation>,
    /// The animation the game played at the last drawing.
    played: Option<Animation>,
    /// The pose without the walk, as last drawn.
    standing: Vec<f32>,
}

/// A character's stride over the ticks, each value on the last tick and the one before.
#[derive(Clone)]
pub struct Stride {
    tick: u32,
    /// The walk animation's frame, counted from its first and not wrapped.
    frame: [f32; 2],
    /// The walk's share of the pose.
    share: [f32; 2],
    /// World units the walk moves in a tick at its full speed. The game shortens the last step of
    /// each straight, before a corner too, to what is left of it: the longest one counts.
    full: f32,
    /// The game plays the walk.
    walking: bool,
    /// The game's own blend into the standing pose, from the walk's last, still runs.
    leaving: bool,
    /// The game blended the body into a new animation at the last drawing.
    blending: bool,
    parts: [Part; 5],
    /// How the model walks on its feet (feet.rs), for the walk's animation it was worked out for.
    gait: Option<(Animation, Option<Rc<Gait>>)>,
    feet: Option<Feet>,
    /// The feet while it turns on the spot.
    turning: Option<Turning>,
    /// The body doesn't move on: the walk is over, or plays on where the character has arrived.
    stopped: bool,
    /// Ticks since it stopped.
    ended: [f32; 2],
    /// How the walk ends, once its last steps are near.
    arrival: Option<Arrival>,
    /// How far the body comes down over its feet.
    dip: Dip,
}

/// How far the body is lowered for the legs to keep their length (model units).
#[derive(Clone, Default)]
struct Dip {
    /// At each frame of a walk straight ahead (`Gait::dips`), by the step (model units a frame) it was
    /// worked out for.
    steady: Option<(f32, Rc<Vec<f32>>)>,
    /// What the legs need past that as the walk sets off, ends or changes its way, eased: how far, how
    /// fast it changes (a tick), and when that was (`Moment::time`).
    more: f32,
    speed: f32,
    time: f32,
    /// In all.
    down: f32,
    /// It was a walk's at the last drawing, not a turn's on the spot.
    walks: bool,
}

impl Dip {
    /// Goes on to `time`, the legs needing `needed`, at the walk's frame and share of the pose; none
    /// without a walk.
    fn go_on(&mut self, walk: Option<(f32, f32)>, needed: f32, time: f32) {
        let steady = self.steady.as_ref().zip(walk).map_or(0.0, |((_, dips), (frame, share))| {
            let (a, b, way) = around(frame, dips.len() as i32);
            (dips[a as usize] + (dips[b as usize] - dips[a as usize]) * way) * share
        });
        // From a walk into a turn and back it goes on from where it is.
        if self.walks != walk.is_some() {
            (self.walks, self.more) = (walk.is_some(), self.down - steady);
        }
        let ticks = (time - self.time).clamp(0.0, 2.0);
        // A spring that doesn't swing past.
        let (off, left) = (self.more - (needed - steady).max(0.0), (-EASED * ticks).exp());
        let turned = (self.speed + EASED * off) * ticks;
        self.more += (off + turned) * left - off;
        self.speed = (self.speed - EASED * turned) * left;
        self.time = time;
        self.down = steady + self.more;
        if needed == 0.0 && self.down < GONE {
            (self.more, self.speed, self.down) = (0.0, 0.0, 0.0);
        }
    }
}

/// Where a character is for a drawing: x, y, z and the angle.
pub struct Places<'a> {
    pub drawn: [f32; 4],
    pub game: [f32; 4],
    /// What it has still to turn, by the turn it does now, as it is drawn (radians, signed).
    pub to_turn: f32,
    /// Where it is drawn from the last tick on, while it is known.
    pub way: Option<&'a Way>,
    /// It comes round a corner.
    pub corner: bool,
}

thread_local! {
    /// How much quicker the walking characters' steps are (`Gait::cadence`).
    static CADENCE: RefCell<Vec<(Character, f32)>> = const { RefCell::new(Vec::new()) };
    /// The players given a pose for the drawing in progress, with their own pose and blending.
    static GIVEN: RefCell<Vec<(AnimationPlayer, Option<Pose>, u8)>> = const { RefCell::new(Vec::new()) };
}

/// The body's animation player and its animated attachments', by their place.
fn players(character: Character) -> impl Iterator<Item = (usize, AnimationPlayer)> {
    let attached = (0..4).filter_map(move |i| {
        let attachment = character.attachment(i);
        attachment.animated().then(|| (i as usize + 1, attachment.animation()))
    });
    std::iter::once((0, character.animation())).chain(attached)
}

/// How much quicker the character's steps are than its walk's animation has them.
pub fn cadence(character: Character) -> f32 {
    CADENCE.with(|c| c.borrow().iter().find(|c| c.0 == character).map_or(1.0, |c| c.1))
}

fn set_cadence(character: Character, cadence: f32) {
    CADENCE.with(|c| {
        let mut c = c.borrow_mut();
        c.retain(|c| c.0 != character);
        if cadence != 1.0 {
            c.push((character, cadence));
        }
    });
}

fn mix(from: &[f32], to: &[f32], share: f32) -> Vec<f32> {
    from.iter().zip(to).map(|(a, b)| a + (b - a) * share).collect()
}

/// The two frames of a loop of `count` around `frame`, and how far it is between them.
fn around(frame: f32, count: i32) -> (i32, i32, f32) {
    let whole = frame.floor();
    let first = (whole as i32).rem_euclid(count);
    (first, (first + 1) % count, frame - whole)
}

/// The next share of the walk, `ticks` after `last`, at `speed` (of the full one).
fn next_share(last: f32, speed: f32, ticks: f32) -> f32 {
    speed.max(last - ticks / SETTLE).clamp(0.0, 1.0)
}

/// Gentle at both ends.
fn smooth(share: f32) -> f32 {
    share * share * (3.0 - 2.0 * share)
}

impl Stride {
    pub fn new(tick: u32) -> Self {
        Stride { tick, frame: [0.0; 2], share: [0.0; 2], full: 0.0, walking: false, leaving: false, blending: false, parts: Default::default(), gait: None, feet: None, turning: None, stopped: false, ended: [0.0; 2], arrival: None, dip: Dip::default() }
    }

    /// Before the location's drawing: goes on to `tick`, the body drawn moving `way` world units
    /// each tick up to it, and gives the character's models their poses.
    pub fn before_draw(&mut self, character: Character, tick: u32, fraction: f32, way: f32, places: &Places) {
        let body = character.animation();
        let playing = body.animation().get_checked();
        if body.held().get() != 0 || playing.is_none() {
            *self = Stride::new(tick);
            return;
        }
        let walking = character.walk_playing().get() != 0;
        if walking {
            let step = character.walk_velocity().coordinates().map(|v| v.get().powi(2)).iter().sum::<f32>().sqrt();
            self.full = if self.walking { self.full.max(step) } else { step };
        }
        let full = self.full;
        let gap = tick.wrapping_sub(self.tick);
        let blending = body.blending().get() == BLEND_INTO_NEW;
        let changed = playing != self.parts[0].played;
        if gap > super::characters::MAX_GAP {
            *self = Stride { full, walking, ..Stride::new(tick) };
        } else if self.walking && !walking {
            self.leaving = true;
        } else if walking {
            self.leaving = false;
        } else if changed {
            // Out of a blend, the game blends on from the pose last drawn, stride, lowered body and
            // all; else from the last animation's own pose, so the stride goes on falling.
            if self.blending && blending {
                self.share = [0.0; 2];
                (self.dip.more, self.dip.speed, self.dip.down) = (0.0, 0.0, 0.0);
            }
            self.leaving = false;
        }
        self.blending = blending;
        self.walking = walking;
        let share = crate::game::battle::walk_speed::share();
        // World units moved in a frame of the walk at the original's speed.
        let moved = full / share;
        if walking && self.gait.as_ref().map(|g| Some(g.0)) != Some(playing) {
            let gait = playing.zip(body.set().get_checked()).filter(|_| crate::state().planted_feet);
            self.gait = gait.map(|(walk, set)| (walk, Gait::of(character, set, walk).map(Rc::new)));
            (self.feet, self.dip.steady) = (None, None);
        }
        // One that hasn't walked yet turns on the spot.
        let turns = !walking && turning::turns(places.to_turn);
        if turns && self.gait.is_none() && crate::state().planted_feet {
            let walk = character.usual_walk().zip(body.set().get_checked());
            self.gait = walk.map(|(walk, set)| (walk, Gait::of(character, set, walk).map(Rc::new)));
        }
        let gait = self.gait.as_ref().and_then(|g| g.1.clone());
        if walking {
            set_cadence(character, gait.as_ref().map_or(1.0, |g| g.cadence(moved, Stand::new(character, places.game).scale)));
        }
        let quicker = cadence(character);
        let rate = share * quicker;
        if gap > 0 {
            let (ticks, speed) = (gap as f32, if full > 0.0 { (way / full).clamp(0.0, 1.0) } else { 0.0 });
            if walking && self.share[1] == 0.0 {
                self.frame[1] = start(rate);
            }
            let mut frames = speed * ticks * rate;
            self.arrival = gait.as_ref().zip(places.way).filter(|_| walking || self.arrival.is_some()).and_then(|(gait, way)| {
                let scale = Stand::new(character, places.game).scale;
                Arrival::of(self.arrival, gait, &self.parts[0].standing, self.frame[1], way, moved / quicker, scale)
            });
            if let Some((arrival, way)) = self.arrival.zip(places.way) && frames > 0.0 {
                frames = arrival.frames(self.frame[1], frames, way, ticks);
            }
            self.share = [self.share[1], next_share(self.share[1], speed, ticks)];
            self.frame = [self.frame[1], self.frame[1] + frames];
            // The game can play the walk on for a while where the character has arrived.
            // Its last step ends as the body stops, some ticks after the game's walk.
            self.stopped = speed < 0.01 || !walking && self.arrival.is_none();
            if self.stopped {
                self.arrival = None;
            }
            self.ended = if !self.stopped { [0.0; 2] } else { [self.ended[1], self.ended[1] + ticks] };
            self.tick = tick;
        }
        if self.leaving && self.share == [0.0; 2] && !blending {
            self.leaving = false;
        }
        let f = if fraction.is_finite() { fraction.clamp(0.0, 1.0) } else { 1.0 };
        let between = |v: [f32; 2]| v[0] + (v[1] - v[0]) * f;
        let (share, frame) = (smooth(between(self.share)), between(self.frame));
        if crate::state().log_camera
            && (walking || self.leaving || changed || self.share[0] > 0.0)
            && let Some(x) = character.x().get_checked()
        {
            let (name, own) = playing.map_or(Default::default(), |a| (a.name().to_string_lossy(), body.frame().get() - a.first_frame().get()));
            eprintln!("gorky17: stride: tick {tick} obj {:#x} game frame {own} drawn {frame:.2} share {share:.3} walking {walking} {name} blending {}{}", x.place(), body.blending().get(), self.arrival.map_or_else(String::new, |a| a.told(frame)));
        }
        for (i, player) in players(character) {
            let part = &mut self.parts[i];
            let Some(set) = player.set().get_checked() else { continue };
            part.stand(player, set.bone_count().get(), walking, self.leaving, f);
            let mut pose = part.pose(player, walking, frame, share).filter(|_| walking || self.leaving || share > 0.0);
            if i == 0 && let Some(gait) = &gait {
                let ended = self.stopped.then(|| between(self.ended));
                let (drawn, game) = (Stand::new(character, places.drawn), Stand::new(character, places.game));
                // Exact for days of play.
                let time = (tick & 0xf_ffff) as f32 + f;
                let (mut sinks, mut walked, mut bones) = (0.0, None, [None; 2]);
                if part.standing.is_empty() {
                    (self.feet, self.turning) = (None, None);
                } else if !walking && (turns || self.turning.is_some()) {
                    let now = Instant { drawn, game, to_turn: places.to_turn, time, standing: &part.standing };
                    let pose = pose.get_or_insert_with(|| part.standing.clone());
                    let (feet, turning) = (self.feet.take(), &mut self.turning);
                    let turning = turning.get_or_insert_with(|| match &feet {
                        Some(feet) => Turning::after_walk(gait, feet, pose, &now),
                        None => Turning::new(gait, pose, drawn),
                    });
                    let before = turning.clone();
                    turning.pose(gait, pose, &now);
                    if crate::state().log_camera && let Some(x) = character.x().get_checked() {
                        eprintln!("gorky17: feet: tick {tick} obj {:#x} to turn {:.2} {}", x.place(), places.to_turn, turning.moved(&before, gait, drawn.angle, pose));
                    }
                    if turning.done(time) {
                        self.turning = None;
                    }
                } else if ended.is_some_and(Feet::settled) {
                    self.feet = None;
                } else if walking || self.feet.is_some() {
                    let turning = self.turning.take();
                    let feet = self.feet.get_or_insert_with(|| match turning {
                        Some(turning) => Feet::after_turn(gait, turning, &part.standing, drawn, time),
                        None => Feet::new(gait, &part.standing, drawn),
                    });
                    let pose = pose.get_or_insert_with(|| part.standing.clone());
                    let before = feet.clone();
                    bones = gait.bones(pose);
                    feet.pose(gait, pose, &Moment { drawn, game, frame, step: moved / quicker, ended, time, standing: &part.standing, arrival: self.arrival, corner: places.corner, left: places.way.map_or(0.0, |way| (way.ticks() - f).max(0.0)) });
                    (sinks, walked) = (feet.sinks, Some(before));
                }
                let step = moved / quicker / drawn.scale;
                if walking && step > 0.0 && self.dip.steady.as_ref().is_none_or(|(of, _)| (step / of - 1.0).abs() > 0.02) {
                    self.dip.steady = Some((step, Rc::new(gait.dips(step))));
                }
                self.dip.go_on(walked.is_some().then_some((frame, share)), sinks, time);
                if (self.dip.down > 0.0 || walked.is_some()) && !part.standing.is_empty() {
                    let pose = pose.get_or_insert_with(|| part.standing.clone());
                    if walked.is_none() {
                        bones = gait.bones(pose);
                    }
                    feet::lower(pose, gait, self.dip.down, bones);
                }
                if crate::state().log_camera
                    && let (Some(before), Some(feet), Some(pose), Some(x)) = (walked, &self.feet, &pose, character.x().get_checked())
                {
                    eprintln!("gorky17: feet: tick {tick} obj {:#x} {}, sunk {:.3} of {:.3}", x.place(), feet.moved(&before, gait, drawn, pose, bones), self.dip.down, sinks);
                }
            } else if self.dip.down > 0.0 && !part.standing.is_empty() {
                // An attachment comes along with the body.
                feet::sink(pose.get_or_insert_with(|| part.standing.clone()), self.dip.down);
            }
            if let Some(pose) = pose {
                give(player, &pose);
            }
        }
    }
}

impl Part {
    /// Notes the pose without the walk, `fraction` of the tick on.
    fn stand(&mut self, player: AnimationPlayer, bones: u32, walking: bool, leaving: bool, fraction: f32) {
        self.played = player.animation().get_checked();
        if walking {
            self.walk = self.played;
            return;
        }
        let Some(next) = player.next_pose().get_checked() else { return };
        // Leaving the walk, the game blends from its last pose: only where that leads.
        let into_new = player.blending().get() == BLEND_INTO_NEW;
        let next = next.numbers(bones);
        self.standing = match player.from_pose().get_checked().filter(|_| player.blending().get() != 0 && !(into_new && leaving)) {
            Some(from) => mix(&from.numbers(bones), &next, if into_new { player.blend(fraction) } else { fraction }),
            None => next,
        };
    }

    /// The pose with `share` of the walk's at `frame`; none before the first walk.
    fn pose(&self, player: AnimationPlayer, walking: bool, frame: f32, share: f32) -> Option<Vec<f32>> {
        let (set, walk) = (player.set().get_checked()?, self.walk?);
        let bones = set.bone_count().get();
        let (first, count) = (walk.first_frame().get(), walk.last_frame().get() - walk.first_frame().get() + 1);
        if count < 1 {
            return None;
        }
        // Backwards the frames come in the other order.
        let frame = if walking && player.backwards().get() != 0 { -frame } else { frame };
        let (a, b, way) = around(frame, count);
        let stride = mix(&set.frame(first + a)?.numbers(bones), &set.frame(first + b)?.numbers(bones), way);
        Some(if self.standing.len() == stride.len() { mix(&self.standing, &stride, share) } else { stride })
    }
}

/// Has the player draw `pose` in the drawing in progress.
fn give(player: AnimationPlayer, pose: &[f32]) {
    let Some(free) = player.free_pose() else { return };
    free.set_numbers(pose);
    GIVEN.with(|given| given.borrow_mut().push((player, player.next_pose().get(), player.blending().get())));
    player.next_pose().set(Some(free));
    player.blending().set(0);
}

/// After the drawing: the players' own poses back.
pub fn after_draw() {
    GIVEN.with(|given| {
        for (player, next, blending) in given.borrow_mut().drain(..) {
            player.next_pose().set(next);
            player.blending().set(blending);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::{Dip, SETTLE, around, next_share, smooth};

    #[test]
    fn frames_go_round() {
        assert_eq!(around(-7.5, 20), (12, 13, 0.5));
        assert_eq!(around(19.25, 20), (19, 0, 0.25));
        assert_eq!(around(20.0, 20), (0, 1, 0.0));
    }

    #[test]
    fn the_stride_settles_slowly() {
        assert_eq!(next_share(0.0, 0.5, 1.0), 0.5);
        assert_eq!(next_share(1.0, 0.0, 1.0), 1.0 - 1.0 / SETTLE);
        assert_eq!(next_share(0.05, 0.0, 1.0), 0.0);
        assert_eq!((smooth(0.0), smooth(0.5), smooth(1.0)), (0.0, 0.5, 1.0));
    }

    #[test]
    fn the_body_follows_a_sudden_need_evenly() {
        let mut dip = Dip::default();
        let mut last = 0.0;
        for i in 1..=40 {
            let needed = if i <= 20 { 1.0 } else { 0.0 };
            dip.go_on(None, needed, i as f32 / 2.0);
            assert!((dip.down - last).abs() < 0.35 && (0.0..=1.0).contains(&dip.down), "{last} to {} at {i}", dip.down);
            last = dip.down;
            if i == 20 {
                assert!(last > 0.99);
            }
        }
        assert_eq!(last, 0.0);
        // A walk that goes over into a turn on the spot, and back.
        let mut dip = Dip { steady: Some((1.0, vec![1.0; 20].into())), ..Dip::default() };
        for i in 1..=60 {
            let walk = (!(21..=22).contains(&i) && i <= 40).then_some((i as f32, (i as f32 / 10.0).min(1.0)));
            let last = dip.down;
            dip.go_on(walk, 0.0, i as f32 / 2.0);
            assert!((dip.down - last).abs() < 0.35, "{last} to {} at {i}", dip.down);
        }
        assert_eq!(dip.down, 0.0);
    }
}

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
//! A path can change the walk on the way (the balancing one on the port's plank): the new one has
//! its own full speed, and blends in from the pose last drawn (`Change`).
//!
//! Part of `--smooth-walking`. With `--log-camera` a line per character and drawing.

use super::feet::turning::{self, Instant, Turning};
use super::feet::{self, Arrival, Feet, Gait, Moment, Stand};
use super::walk_ease::Way;
use crate::game::battle::turn_speed::signed;
use bridge::characters::Character;
use bridge::models::{Animation, AnimationPlayer, BLEND_INTO_NEW, Pose};
use std::cell::RefCell;
use std::rc::Rc;

/// The fewest ticks from the full stride to standing.
const SETTLE: f32 = 9.0;
/// How many ticks a walk takes to blend into another on the way.
const CHANGE: f32 = 9.0;
/// The walk's frame as it starts, at `rate` frames a tick: the game's own starts 10 frames late,
/// ours is drawn 2.5 ticks behind.
fn start(rate: f32) -> f32 {
    2.5 * rate - 10.0
}

/// How quickly the body follows what its legs need (a tick).
const EASED: f32 = 1.5;
/// How many ticks ahead it looks at what they will need, and how many of them count in full: the
/// rest less and less, so that a need comes up gently.
const LOOKS: f32 = 4.0;
const NEARLY: f32 = 1.0;
/// How far the body as drawn turns in a tick at most (radians; turn_speed.rs).
const TURNS: f32 = 0.25;
/// How many ticks before the body as drawn the game's own stops.
const GAME_STOPS: f32 = 5.0;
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
    /// The pose the walk was last drawn in.
    drawn: Vec<f32>,
    /// The change from another walk under way.
    change: Option<Change>,
}

/// A walk's animation changed for another on the way.
#[derive(Clone)]
struct Change {
    /// The pose last drawn before, and when it was (`Moment::time`).
    from: Vec<f32>,
    time: f32,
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

/// How far the body is lowered for the legs to keep their length (model units), how fast that changes
/// (a tick) and when it was so (`Moment::time`).
#[derive(Clone, Default)]
struct Dip {
    down: f32,
    speed: f32,
    time: f32,
}

impl Dip {
    /// Goes on to `time`, toward `needed`: as a spring that doesn't swing past.
    fn go_on(&mut self, needed: f32, time: f32) {
        let ticks = (time - self.time).clamp(0.0, 2.0);
        let (off, left) = (self.down - needed, (-EASED * ticks).exp());
        let turned = (self.speed + EASED * off) * ticks;
        self.down = needed + (off + turned) * left;
        self.speed = (self.speed - EASED * turned) * left;
        self.time = time;
        if needed == 0.0 && self.down < GONE {
            (self.down, self.speed) = (0.0, 0.0);
        }
    }
}

/// What a walk goes on with from tick to tick.
struct Pace<'a> {
    gait: Option<&'a Gait>,
    way: Option<&'a Way>,
    /// World units it moves in a tick.
    moves: f32,
    /// Frames of the walk a tick at full speed, and the world units moved in each.
    rate: f32,
    step: f32,
    /// As in `Stand`.
    scale: f32,
    walking: bool,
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
    /// Goes on by `ticks`.
    fn go_on(&mut self, ticks: f32, pace: &Pace) {
        let speed = if self.full > 0.0 { (pace.moves / self.full).clamp(0.0, 1.0) } else { 0.0 };
        if pace.walking && self.share[1] == 0.0 {
            self.frame[1] = start(pace.rate);
        }
        let mut frames = speed * ticks * pace.rate;
        self.arrival = pace.gait.zip(pace.way).filter(|_| pace.walking || self.arrival.is_some()).and_then(|(gait, way)| {
            Arrival::of(self.arrival, gait, &self.parts[0].standing, self.frame[1], way, pace.step, pace.scale)
        });
        if let Some((arrival, way)) = self.arrival.zip(pace.way) && frames > 0.0 {
            frames = arrival.frames(self.frame[1], frames, way, ticks);
        }
        self.share = [self.share[1], next_share(self.share[1], speed, ticks)];
        self.frame = [self.frame[1], self.frame[1] + frames];
        // The game can play the walk on for a while where the character has arrived.
        // Its last step ends as the body stops, some ticks after the game's walk.
        self.stopped = speed < 0.01 || !pace.walking && self.arrival.is_none();
        if self.stopped {
            self.arrival = None;
        }
        self.ended = if !self.stopped { [0.0; 2] } else { [self.ended[1], self.ended[1] + ticks] };
    }

    /// How far the legs will need the body down on the next ticks of its way, the farther ahead the
    /// less it counts: the walk goes on there as it will, two drawings a tick.
    fn needs_ahead(&self, player: AnimationPlayer, pace: &Pace, now: &Moment, fraction: f32) -> f32 {
        let (Some(gait), Some(way)) = (pace.gait, pace.way) else { return 0.0 };
        // A way it hasn't set off on yet is another walk's.
        if self.stopped && !pace.walking {
            return 0.0;
        }
        let (mut later, mut gone, mut angle, mut most) = (self.clone(), 0.0, now.drawn.angle, 0.0f32);
        for ahead in (1..(2.0 * LOOKS) as i32).map(|i| i as f32 / 2.0) {
            let at = fraction + ahead;
            while gone + 1.0 <= at {
                gone += 1.0;
                let way = way.later(gone);
                let (from, to) = (way.at(0.0), way.at(1.0));
                let walking = pace.walking && !(way.ends() && way.ticks() < GAME_STOPS);
                later.go_on(1.0, &Pace { way: Some(&way), moves: (to[0] - from[0]).hypot(to[1] - from[1]), walking, ..*pace });
            }
            let between = |v: [f32; 2]| v[0] + (v[1] - v[0]) * (at - gone);
            let (share, frame) = (smooth(between(later.share)), between(later.frame));
            let ended = later.stopped.then(|| between(later.ended));
            if ended.is_some_and(Feet::settled) {
                break;
            }
            let part = &later.parts[0];
            let Some(mut pose) = part.pose(player, pace.walking, frame, share) else { break };
            if let Some(to) = way.heading(at) {
                angle += signed(angle, to).clamp(-TURNS / 2.0, TURNS / 2.0);
            }
            let drawn = Stand { at: way.at(at), angle, ..now.drawn };
            let game = if way.ends() { Stand { at: way.end(), ..drawn } } else { drawn };
            let Some(feet) = &mut later.feet else { break };
            feet.pose(gait, &mut pose, &Moment { drawn, game, frame, ended, time: now.time + ahead, standing: &part.standing, arrival: later.arrival, left: (way.ticks() - at).max(0.0), ..*now });
            most = most.max(feet.sinks * (1.0 - smooth(((ahead - NEARLY) / (LOOKS - NEARLY)).clamp(0.0, 1.0))));
        }
        most
    }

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
            self.full = if self.walking && playing == self.parts[0].played { self.full.max(step) } else { step };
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
                (self.dip.down, self.dip.speed) = (0.0, 0.0);
            }
            self.leaving = false;
        }
        self.blending = blending;
        self.walking = walking;
        let share = crate::game::battle::walk_speed::share();
        // World units moved in a frame of the walk at the original's speed.
        let moved = full / share;
        if walking && self.gait.as_ref().map(|g| Some(g.0)) != Some(playing) {
            let gait = playing.zip(body.set().get_checked()).filter(|_| crate::state().planted_feet && !character.balances());
            self.gait = gait.map(|(walk, set)| (walk, Gait::of(character, set, walk).map(Rc::new)));
            self.feet = None;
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
        let pace = Pace { gait: None, way: None, moves: 0.0, rate, step: moved / quicker, scale: Stand::new(character, places.game).scale, walking };
        if gap > 0 {
            self.go_on(gap as f32, &Pace { gait: gait.as_deref(), way: places.way, moves: way, ..pace });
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
            eprintln!("gorky17: stride: tick {tick} obj {:#x} game frame {own} drawn {frame:.2} share {share:.3} walking {walking} {name} kind {} full {:.2} moves {way:.2} blending {}{}", x.place(), character.walk_kind().get(), self.full, body.blending().get(), self.arrival.map_or_else(String::new, |a| a.told(frame)));
        }
        for (i, player) in players(character) {
            let part = &mut self.parts[i];
            let Some(set) = player.set().get_checked() else { continue };
            // Exact for days of play.
            let time = (tick & 0xf_ffff) as f32 + f;
            part.change(player, walking, time);
            part.stand(player, set.bone_count().get(), walking, self.leaving, f);
            let mut pose = part.pose(player, walking, frame, share).filter(|_| walking || self.leaving || share > 0.0);
            if i == 0 && let Some(gait) = &gait {
                let ended = self.stopped.then(|| between(self.ended));
                let (drawn, game) = (Stand::new(character, places.drawn), Stand::new(character, places.game));
                // What the legs need now and will need, the feet before a walk's drawing, and the log's line.
                let (mut sinks, mut ahead, mut walked, mut told) = (0.0, 0.0, None, None);
                let log = crate::state().log_camera;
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
                    sinks = turning.sinks;
                    told = log.then(|| format!("to turn {:.2} {}", places.to_turn, turning.moved(&before, gait, drawn.angle, pose)));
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
                    let standing = part.standing.clone();
                    let now = Moment { drawn, game, frame, step: pace.step, ended, time, standing: &standing, arrival: self.arrival, corner: places.corner, left: places.way.map_or(0.0, |way| (way.ticks() - f).max(0.0)) };
                    feet.pose(gait, pose, &now);
                    sinks = feet.sinks;
                    ahead = self.needs_ahead(player, &Pace { gait: Some(gait), way: places.way, ..pace }, &now, f);
                    walked = Some(before);
                }
                self.dip.go_on(sinks.max(ahead), time);
                if self.dip.down > 0.0 && !self.parts[0].standing.is_empty() {
                    let pose = pose.get_or_insert_with(|| self.parts[0].standing.clone());
                    feet::lower(pose, gait, self.dip.down);
                }
                if log && let (Some(before), Some(feet), Some(pose)) = (walked, &self.feet, &pose) {
                    told = Some(feet.moved(&before, gait, drawn, pose));
                }
                if let Some((told, x)) = told.zip(character.x().get_checked()) {
                    eprintln!("gorky17: feet: tick {tick} obj {:#x} {told}, sunk {:.3} of {sinks:.3}", x.place(), self.dip.down);
                }
            } else if self.dip.down > 0.0 && !self.parts[i].standing.is_empty() {
                // An attachment comes along with the body.
                feet::sink(pose.get_or_insert_with(|| self.parts[i].standing.clone()), self.dip.down);
            }
            if let Some(mut pose) = pose {
                let part = &mut self.parts[i];
                part.blend_in(&mut pose, time);
                give(player, &pose);
                part.drawn = if walking { pose } else { Vec::new() };
            }
        }
    }
}

impl Part {
    /// Notes that the game plays another walk than at the last drawing, itself a walk's.
    fn change(&mut self, player: AnimationPlayer, walking: bool, time: f32) {
        if !walking {
            self.change = None;
            self.drawn.clear();
        } else if player.animation().get_checked() != self.played && !self.drawn.is_empty() {
            self.change = Some(Change { from: std::mem::take(&mut self.drawn), time });
        }
    }

    /// Blends `pose` in from the walk before.
    fn blend_in(&mut self, pose: &mut Vec<f32>, time: f32) {
        let Some(change) = &self.change else { return };
        let share = (time - change.time) / CHANGE;
        if !(0.0..1.0).contains(&share) || change.from.len() != pose.len() {
            self.change = None;
            return;
        }
        *pose = mix(&change.from, pose, smooth(share));
    }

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
            dip.go_on(needed, i as f32 / 2.0);
            assert!((dip.down - last).abs() < 0.35 && (0.0..=1.0).contains(&dip.down), "{last} to {} at {i}", dip.down);
            last = dip.down;
            if i == 20 {
                assert!(last > 0.99);
            }
        }
        assert_eq!(last, 0.0);
    }
}

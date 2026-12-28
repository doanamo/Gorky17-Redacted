//! group_camera.rs: while several enemies move at the same time (enemy_moves.rs), the camera
//! shows the middle of them and moves there gently. Off: `--no-group-camera`.
//!
//! Without it the camera follows one enemy, the first still walking, a sixth of the way a tick
//! (`camera_follow`): each time that one stops or an attack starts it leaves for another place
//! at once at full speed, so it swings back and forth across the enemies.
//!
//! **Where it looks** (`Group::goal`): the average of the enemies with something left to do, each
//! taken part of the way ahead to where its walk ends (so the average hardly moves while they
//! walk). An enemy's weight grows and fades over some ticks, so one that starts or is done
//! shifts the average little by little. An attack under way counts more, its target too, and
//! both always stay well inside the picture; once no other enemy has anything left to do, the
//! picture is centred between the two. When the enemies are too far apart for one picture, it shows
//! the part of them that holds the most, and stays with it until another holds clearly more.
//! The picture holds still while its middle is near enough to theirs (`SLACK`).
//!
//! **How it goes there** (`Spring`): a critically damped spring, which starts and stops gently
//! and never swings past; faster during an attack, which must be in the picture before it hits.
//!
//! When the enemies are done the camera stays where it is, instead of going to the last one
//! planned, until the game acts with someone else (an effect on a hero, a boss with a plan of its
//! own): then the game's own camera goes on.

use crate::game::motion::camera::{meant, within};
use bridge::battle::{self, Unit};
use bridge::camera::{CAMERA, CAMERA_CENTRE_X, camera_move_to};
use bridge::program::TICKS;
use std::sync::Mutex;

/// A place on the map, in pixels.
pub(super) type Place = (f64, f64);

/// The row of the picture the middle of the enemies' feet goes to: their bodies are then about
/// where `camera_follow` puts one's.
pub(super) const CENTRE_Y: f64 = 255.0;
/// How far from the picture's middle an enemy may stand to be seen well: the picture's half less
/// this at the sides, and this up and down (the panel covers the lowest rows).
const SIDE_MARGIN: f64 = 70.0;
const HALF_HEIGHT: f64 = 140.0;
/// How far ahead of an enemy, toward its walk's end, its place is taken: half the way, up to this.
const LEAD: f64 = 120.0;
/// How much a weight grows each tick (0.4 s from 0 to 1), and how much it fades once an enemy is
/// done (1 s): those still acting take the camera along later than those that join them.
const GROW: f64 = 1.0 / 12.0;
const FADE: f64 = 1.0 / 30.0;
/// How far the enemies' middle may lie from the picture's before the camera moves.
const SLACK: Place = (110.0, 60.0);
/// The weight of the enemy whose attack plays, and of its target.
const ATTACK_WEIGHT: f64 = 2.0;
/// How much of the way from the picture's middle to where one is still seen well an attack may lie
/// while others act too.
const ATTACK_PART: f64 = 0.6;
/// How much more another part of the enemies must weigh for the camera to leave for it.
const CLEARLY_MORE: f64 = 0.9;
/// The spring's pull (per tick): nine tenths of a way takes 3.9 / pull ticks.
pub(super) const PULL: f64 = 0.14;
const ATTACK_PULL: f64 = 0.24;
/// The fastest it goes, in map pixels a tick (below camera.rs's `JUMP`, a cut).
const FASTEST: f64 = 45.0;
/// How far the camera's whole pixels may lie from where the spring put it (truncated, kept on the
/// map); further, something else moved it.
const OWN: f64 = 2.0;

/// What a weight belongs to: an enemy, or the target of an enemy's attack.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Who<U> {
    Enemy(U),
    TargetOf(U),
}

impl<U: Copy + PartialEq> Who<U> {
    /// Whether it is the attack of `unit`: the enemy itself or its target.
    fn attack_of(self, unit: U) -> bool {
        self == Who::Enemy(unit) || self == Who::TargetOf(unit)
    }
}

#[derive(Clone, Copy, Debug)]
struct Member<U> {
    who: Who<U>,
    at: Place,
    weight: f64,
}

/// The enemies the camera shows, and where it goes for them.
struct Group<U> {
    members: Vec<Member<U>>,
    /// The middle of the enemies shown, and of the picture on them.
    middle: Option<Place>,
    goal: Option<Place>,
}

/// The average place of the members within `half` of `around`, and their weight together.
fn average<U>(members: &[Member<U>], around: Place, half: Place) -> (Place, f64) {
    let seen = members.iter().filter(|m| (m.at.0 - around.0).abs() <= half.0 && (m.at.1 - around.1).abs() <= half.1);
    let (x, y, weight) = seen.fold((0.0, 0.0, 0.0), |(x, y, w), m| (x + m.at.0 * m.weight, y + m.at.1 * m.weight, w + m.weight));
    if weight > 0.0 { ((x / weight, y / weight), weight) } else { (around, 0.0) }
}

/// `at` moved as little as puts all `places` within `half` of it (their middle when they are too
/// far apart), on one axis.
fn keeping(at: f64, places: impl Iterator<Item = f64> + Clone, half: f64) -> f64 {
    let first = places.clone().fold(f64::INFINITY, f64::min);
    let last = places.fold(f64::NEG_INFINITY, f64::max);
    if last - first > 2.0 * half { (first + last) / 2.0 } else { at.clamp(last - half, first + half) }
}

impl<U: Copy + PartialEq> Group<U> {
    const fn new() -> Group<U> {
        Group { members: Vec::new(), middle: None, goal: None }
    }

    /// A tick: `enemies` with something left to do, and the `attack` under way (the attacker, its
    /// place and its target's); `half`: how far from the picture's middle one is seen well.
    fn update(&mut self, enemies: &[(U, Place)], attack: Option<(U, Place, Place)>, half: Place) {
        let mut now: Vec<(Who<U>, Place, f64)> = enemies.iter().map(|&(unit, at)| (Who::Enemy(unit), at, 1.0)).collect();
        if let Some((unit, from, target)) = attack {
            now.retain(|n| n.0 != Who::Enemy(unit));
            now.extend([(Who::Enemy(unit), from, ATTACK_WEIGHT), (Who::TargetOf(unit), target, ATTACK_WEIGHT)]);
        }
        // The attack is all that is left: the ones that are done no longer hold the camera, nor
        // draw it back once the attack is over.
        if let Some((unit, ..)) = attack.filter(|a| now.iter().all(|n| n.0.attack_of(a.0))) {
            self.members.retain(|m| m.who.attack_of(unit));
        }
        let first = self.members.is_empty();
        // The ones that are done keep their weights while all the others are seen, so the camera
        // doesn't go after the last ones acting in the picture.
        let seen = self.goal.is_some_and(|goal| now.iter().all(|n| (n.1.0 - goal.0).abs() <= half.0 && (n.1.1 - goal.1).abs() <= half.1));
        for member in &mut self.members {
            let done = if seen { member.weight } else { 0.0 };
            let goes_to = now.iter().find(|n| n.0 == member.who).map_or(done, |&(_, at, weight)| {
                member.at = at;
                weight
            });
            member.weight += (goes_to - member.weight).clamp(-FADE, GROW);
        }
        for (who, at, weight) in now {
            if !self.members.iter().any(|m| m.who == who) {
                self.members.push(Member { who, at, weight: if first { weight } else { GROW } });
            }
        }
        self.members.retain(|m| m.weight > 1e-9);
    }

    /// Where the picture's middle goes; `half`: how far from it an enemy is still seen well.
    fn goal(&mut self, attack: Option<(U, Place, Place)>, half: Place) -> Option<Place> {
        if let Some((_, from, target)) = attack.filter(|a| self.members.iter().all(|m| m.who.attack_of(a.0))) {
            self.middle = Some(((from.0 + target.0) / 2.0, (from.1 + target.1) / 2.0));
            self.goal = self.middle;
            return self.goal;
        }
        // The average, and again of those seen from there: it settles on one part of them.
        let settle = |from: Place| (0..4).fold((from, 0.0), |(at, _), _| average(&self.members, at, half));
        let everywhere = (f64::INFINITY, f64::INFINITY);
        let (middle, all) = average(&self.members, (0.0, 0.0), everywhere);
        if all <= 0.0 {
            return self.goal;
        }
        let xs = self.members.iter().map(|m| m.at.0);
        let ys = self.members.iter().map(|m| m.at.1);
        let kept = (keeping(middle.0, xs, half.0), keeping(middle.1, ys, half.1));
        let mut goal = if average(&self.members, kept, (half.0 + 0.5, half.1 + 0.5)).1 >= all - 1e-6 {
            kept
        } else {
            let best = self.members.iter().map(|m| settle(m.at)).fold((middle, 0.0), |best, one| if one.1 > best.1 + 1e-6 { one } else { best });
            match self.middle.map(settle) {
                Some(current) if current.1 > 0.0 && best.1 <= current.1 + CLEARLY_MORE => current.0,
                _ => best.0,
            }
        };
        self.middle = Some(goal);
        if let Some(last) = self.goal {
            goal = (last.0.clamp(goal.0 - SLACK.0, goal.0 + SLACK.0), last.1.clamp(goal.1 - SLACK.1, goal.1 + SLACK.1));
        }
        if let Some((_, from, target)) = attack {
            goal.0 = keeping(goal.0, [from.0, target.0].into_iter(), half.0 * ATTACK_PART);
            goal.1 = keeping(goal.1, [from.1, target.1].into_iter(), half.1 * ATTACK_PART);
        }
        self.goal = Some(goal);
        Some(goal)
    }
}

/// The camera between whole pixels, on its way.
#[derive(Clone, Copy, Debug)]
pub(super) struct Spring {
    pub at: Place,
    pub speed: Place,
}

impl Spring {
    /// A tick toward `goal`: the critically damped spring's exact step.
    pub fn step(&mut self, goal: Place, pull: f64) {
        let axis = |at: f64, speed: f64, goal: f64| {
            let (off, fade) = (at - goal, (-pull).exp());
            let turn = speed + pull * off;
            (goal + (off + turn) * fade, (speed - pull * turn) * fade)
        };
        let (x, vx) = axis(self.at.0, self.speed.0, goal.0);
        let (y, vy) = axis(self.at.1, self.speed.1, goal.1);
        let way = (x - self.at.0, y - self.at.1);
        let part = (FASTEST / way.0.hypot(way.1).max(1e-9)).min(1.0);
        self.at = (self.at.0 + way.0 * part, self.at.1 + way.1 * part);
        self.speed = (vx * part, vy * part);
    }
}

/// The camera in this enemies' turn.
struct Follow {
    /// The turn (the tick it started at) and the enemies shown in it.
    turn: Option<u32>,
    shown: Vec<Unit>,
    group: Group<Unit>,
    spring: Option<Spring>,
    /// The last tick, and where the camera was after it.
    tick: u32,
    camera: (i32, i32),
}

static FOLLOW: Mutex<Follow> =
    Mutex::new(Follow { turn: None, shown: Vec::new(), group: Group::new(), spring: None, tick: 0, camera: (0, 0) });

/// The place of an enemy at `at` whose walk ends at `end`: part of the way ahead.
pub fn ahead(at: Place, end: Place) -> Place {
    let way = (end.0 - at.0, end.1 - at.1);
    let part = (LEAD / way.0.hypot(way.1).max(1e-9)).min(0.5);
    (at.0 + way.0 * part, at.1 + way.1 * part)
}

/// A tick of `enemy_turn_camera` in the enemies' turn that started at `turn`: the enemies with
/// something left to do and their places on the map, and the attack under way (the attacker, its
/// place and its target's). Moves the camera and gives true, or leaves it to the game's own.
pub fn tick(turn: Option<u32>, enemies: &[(Unit, Place)], attack: Option<(Unit, Place, Place)>) -> bool {
    let mut guard = FOLLOW.lock().unwrap();
    let follow = &mut *guard;
    let now = TICKS.get();
    let at = (CAMERA.x().get(), CAMERA.y().get());
    // How the camera moved in the last tick, by whatever moved it.
    let moved = if now.wrapping_sub(follow.tick) <= 1 { ((at.0 - follow.camera.0) as f64, (at.1 - follow.camera.1) as f64) } else { (0.0, 0.0) };
    if follow.turn != turn {
        *follow = Follow { turn, shown: Vec::new(), group: Group::new(), spring: None, tick: now, camera: at };
    }
    for unit in enemies.iter().map(|e| e.0).chain(attack.map(|a| a.0)) {
        if !follow.shown.contains(&unit) {
            follow.shown.push(unit);
        }
    }
    let idle = enemies.is_empty() && attack.is_none();
    let other = battle::ENEMY_EFFECT_PHASE.get() != 0 || battle::ENEMY_TURN_EXPLOSIONS.get() == 2 || battle::ACTING_ENEMY.get().is_some_and(|unit| !follow.shown.contains(&unit));
    if idle && (other || follow.group.members.is_empty()) {
        follow.group = Group::new();
        follow.spring = None;
        (follow.tick, follow.camera) = (now, at);
        return false;
    }
    let zoom = (CAMERA.scale().get() as f64).max(0.1);
    let centre = (CAMERA_CENTRE_X.get() as f64, CENTRE_Y);
    let half = ((centre.0 / zoom - SIDE_MARGIN).max(SIDE_MARGIN), HALF_HEIGHT / zoom);
    follow.group.update(enemies, attack, half);
    let Some(middle) = follow.group.goal(attack, half) else { return false };
    let goal = within((middle.0 - centre.0, middle.1 - centre.1), zoom, true);
    let place = (at.0 as f64, at.1 as f64);
    let mut spring = follow
        .spring
        .filter(|s| (s.at.0 - place.0).abs() < OWN && (s.at.1 - place.1).abs() < OWN)
        .unwrap_or(Spring { at: place, speed: moved });
    spring.step(goal, if attack.is_some() { ATTACK_PULL } else { PULL });
    let to = (spring.at.0 as i32, spring.at.1 as i32);
    camera_move_to::original(CAMERA, to.0, to.1);
    follow.camera = (CAMERA.x().get(), CAMERA.y().get());
    if follow.camera == to {
        meant(spring.at);
    }
    (follow.spring, follow.tick) = (Some(spring), now);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    const HALF: Place = (250.0, 140.0);

    fn goal(group: &mut Group<u32>, enemies: &[(u32, Place)], attack: Option<(u32, Place, Place)>) -> Place {
        group.update(enemies, attack, HALF);
        group.goal(attack, HALF).unwrap()
    }

    fn middle(group: &mut Group<u32>, enemies: &[(u32, Place)]) -> Place {
        goal(group, enemies, None);
        group.middle.unwrap()
    }

    #[test]
    fn it_holds_still_while_they_are_near_its_middle() {
        let mut group = Group::new();
        assert_eq!(goal(&mut group, &[(1, (300.0, 300.0))], None), (300.0, 300.0));
        assert_eq!(goal(&mut group, &[(1, (400.0, 250.0))], None), (300.0, 300.0));
        assert_eq!(goal(&mut group, &[(1, (450.0, 200.0))], None), (450.0 - SLACK.0, 200.0 + SLACK.1));
    }

    #[test]
    fn it_shows_the_middle_of_the_enemies() {
        let mut group = Group::new();
        assert_eq!(goal(&mut group, &[(1, (100.0, 100.0)), (2, (300.0, 100.0)), (3, (200.0, 250.0))], None), (200.0, 150.0));
    }

    #[test]
    fn one_that_starts_shifts_it_little_by_little() {
        let mut group = Group::new();
        let two = [(1, (100.0, 100.0)), (2, (300.0, 100.0))];
        let mut last = middle(&mut group, &two[..1]);
        for _ in 0..40 {
            let next = middle(&mut group, &two);
            assert!((next.0 - last.0).abs() < 20.0, "{last:?} {next:?}");
            last = next;
        }
        assert!((last.0 - 200.0).abs() < 1e-6, "{last:?}");
    }

    #[test]
    fn it_stays_when_others_are_done_and_leaves_for_one_out_of_the_picture() {
        let mut group = Group::new();
        let two = [(1, (100.0, 100.0)), (2, (300.0, 100.0))];
        let at = goal(&mut group, &two, None);
        for enemies in [&two[..1], &two[1..], &[]] {
            for _ in 0..40 {
                assert_eq!(goal(&mut group, enemies, None), at);
            }
        }
        let far = [(3, (900.0, 100.0))];
        for _ in 0..60 {
            goal(&mut group, &far, None);
        }
        assert!((group.goal.unwrap().0 - 900.0).abs() <= HALF.0, "{:?}", group.goal);
    }

    #[test]
    fn enemies_too_far_apart_show_the_most_of_them() {
        let mut group = Group::new();
        let far = [(1, (100.0, 100.0)), (2, (1500.0, 100.0)), (3, (1600.0, 100.0))];
        assert_eq!(middle(&mut group, &far), (1550.0, 100.0));
        // As many on the other side: it stays; clearly more: it leaves.
        let even = [far[0], (4, (200.0, 100.0)), far[1], far[2]];
        for _ in 0..40 {
            let at = middle(&mut group, &even);
            assert!((at.0 - 1550.0).abs() < 1e-6, "{at:?}");
        }
        let more = [far[0], even[1], (5, (150.0, 100.0)), far[1], far[2]];
        for _ in 0..40 {
            middle(&mut group, &more);
        }
        let at = group.middle.unwrap();
        assert!((at.0 - 150.0).abs() < 1e-6, "{at:?}");
    }

    #[test]
    fn an_attack_stays_well_inside_the_picture() {
        let mut group = Group::new();
        let pack = [(1, (100.0, 100.0)), (2, (150.0, 100.0)), (3, (120.0, 100.0))];
        goal(&mut group, &pack, None);
        let (from, target) = ((700.0, 300.0), (900.0, 400.0));
        let at = goal(&mut group, &pack, Some((4, from, target)));
        for place in [from, target] {
            assert!((place.0 - at.0).abs() <= HALF.0 * ATTACK_PART + 1e-6 && (place.1 - at.1).abs() <= HALF.1 * ATTACK_PART + 1e-6, "{at:?}");
        }
        // Alone, it is shown between the two.
        assert_eq!(goal(&mut Group::new(), &[(4, from)], Some((4, from, target))), (800.0, 350.0));
    }

    #[test]
    fn an_attack_after_the_others_are_done_is_centred_and_stays_so() {
        let mut group = Group::new();
        let (from, target) = ((300.0, 300.0), (240.0, 340.0));
        for _ in 0..40 {
            goal(&mut group, &[(1, (700.0, 200.0)), (2, (800.0, 200.0)), (3, from)], None);
        }
        // The last one attacks: at the middle at once, not at the picture's edge.
        assert_eq!(goal(&mut group, &[(3, from)], Some((3, from, target))), (270.0, 320.0));
        // Its attack over, the others don't draw the camera back.
        for enemies in [&[(3, from)][..], &[]] {
            for _ in 0..40 {
                assert_eq!(goal(&mut group, enemies, None), (270.0, 320.0));
            }
        }
    }

    #[test]
    fn the_camera_starts_and_stops_gently_and_does_not_swing_past() {
        let mut spring = Spring { at: (0.0, 0.0), speed: (0.0, 0.0) };
        let (mut last, mut step) = (0.0, 0.0);
        for _ in 0..80 {
            spring.step((400.0, 0.0), PULL);
            let next = spring.at.0 - last;
            assert!((-1e-9..=FASTEST).contains(&next) && (next - step).abs() < 6.0, "{step} {next}");
            (last, step) = (spring.at.0, next);
        }
        assert!((last - 400.0).abs() < 0.5, "{last}");
    }
}

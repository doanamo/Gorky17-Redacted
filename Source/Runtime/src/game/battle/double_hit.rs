//! double_hit.rs: the attacks whose animation strikes twice deal their damage in two blows, one
//! at each strike: Garcia's Short Attack (two slashes), the Sphinx's (two bites) and the Squeaker's
//! attack. Off: `--no-split-double-hits`.
//!
//! **The original** (`Runtime/Attacks.md`, "Double attacks"): an attack deals its damage in one impact
//! (`weapon_hit`) when its effect starts, `attackEffectDelay` ticks into the animation. Garcia's
//! second slash and the Sphinx's second bite make a second impact 19 ticks later that only shows
//! the hit (`apply` 0, no damage); the Squeaker's second strike makes none.
//!
//! **The hook** (`replace` on `weapon_hit`): for these attacks' classes, the first impact deals
//! the rolled damage's larger half. The rest lands at the second strike: at the attack's own
//! second impact, made a damaging one (Garcia, the Sphinx), or, when none comes, from the location's tick a
//! fixed number of ticks after the first (the Squeaker: from its animation's second strike
//! sound). The second blow lists the units in the hit area again and deals each the rest; a unit
//! the first killed is away and takes nothing. A level made in between drops it. Its damage
//! numbers go a line below the first blow's, which have risen only a little by then and would
//! be covered, and rise on away from them. Prints `gorky17: double hit: CLASS FIRST + SECOND` at
//! the first blow and `gorky17: double hit: CLASS second blow SECOND` at the second.

use std::sync::Mutex;

use bridge::battle::{ScreenMessage, weapon_hit};
use bridge::items::Item;
use bridge::{Flow, Var, place};

/// The attacks that strike twice: their class (`Item::attack_kind`, the template's
/// `classType`) and the most ticks from the first strike to the second.
const DOUBLE_ATTACKS: [(i32, u32); 3] = [
    // Garcia's Short Attack (`wp_garciashort.ss`): its own second impact comes after 19, with
    // the second slash's sound.
    (0x65, 25),
    // The Sphinx's bites (`wp_sphinxshort.ss`): its own second impact comes after
    // 19, as the jaws close again.
    (0x6d, 25),
    // The Squeaker's attack (`wp_squeaker.ss`): no second impact. `squeaker.ani` plays its
    // strike sound at frames 422 and 449 of `atakL`, a frame a tick, and the first impact comes
    // 2 ticks after the first sound, so the second strike lands 27 ticks after the first.
    (0x6f, 27),
];

/// A second blow to come: the weapon and `weapon_hit`'s arguments, its damage and the ticks
/// left.
#[derive(Clone, Copy)]
struct Blow {
    weapon: Item,
    class: i32,
    attacker: u32,
    from: (i32, i32),
    to: (i32, i32),
    damage: i32,
    ticks: u32,
}

/// The second blow to come, if any (one enemy attacks at a time).
static NEXT: Mutex<Option<Blow>> = Mutex::new(None);

/// The class of the attack and its most ticks between the strikes, when it strikes twice.
fn double_attack(weapon: Item) -> Option<(i32, u32)> {
    let class = weapon.attack_kind().get_checked().map(Var::get)?;
    DOUBLE_ATTACKS.iter().copied().find(|&(c, _)| c == class)
}

/// The rolled damage split into the first blow (the larger half) and the second.
fn split(damage: i32) -> (i32, i32) {
    let first = (damage + 1) / 2;
    (first, damage - first)
}

/// Hook on `weapon_hit`: a double attack deals half its damage at its first strike and the
/// rest at its second.
pub fn hit(weapon: Item, attacker: u32, x: i32, y: i32, to_x: i32, to_y: i32, apply: u32) -> Flow<u32> {
    if !crate::state().double_hits {
        return Flow::RunOriginal;
    }
    let Some((class, ticks)) = double_attack(weapon) else {
        return Flow::RunOriginal;
    };
    let waiting = next().take();
    if let Some(blow) = waiting {
        if apply == 0 && place(blow.weapon) == place(weapon) {
            // The attack's own second impact, which deals no damage: the second blow.
            return Flow::Done(land(blow));
        }
        land(blow);
    }
    let rolled = weapon.rolled_damage().get();
    if apply == 0 || rolled < 2 {
        return Flow::RunOriginal;
    }
    let (first, second) = split(rolled);
    weapon.rolled_damage().set(first);
    let result = weapon_hit::original(weapon, attacker, x, y, to_x, to_y, apply);
    eprintln!("gorky17: double hit: {class:#x} {first} + {second}");
    *next() = Some(Blow { weapon, class, attacker, from: (x, y), to: (to_x, to_y), damage: second, ticks });
    Flow::Done(result)
}

/// In the location's tick: a second blow whose time has come without the attack's own impact.
pub fn tick() {
    let due = {
        let mut next = next();
        match next.as_mut() {
            Some(blow) if blow.ticks > 1 => {
                blow.ticks -= 1;
                None
            }
            _ => next.take(),
        }
    };
    if let Some(blow) = due {
        land(blow);
    }
}

/// A level is being made: a blow from the last one is dropped.
pub fn level_made() {
    *next() = None;
}

/// The second blow: an impact with the rest of the damage. Its damage numbers go a line below
/// the first blow's when they would cover them.
fn land(blow: Blow) -> u32 {
    blow.weapon.rolled_damage().set(blow.damage);
    eprintln!("gorky17: double hit: {:#x} second blow {}", blow.class, blow.damage);
    below_earlier(|| weapon_hit::original(blow.weapon, blow.attacker, blow.from.0, blow.from.1, blow.to.0, blow.to.1, 1))
}

/// Runs a further blow: the damage numbers it floats go a line below those already up over the
/// same unit when they would cover them.
pub(super) fn below_earlier<R>(blow: impl FnOnce() -> R) -> R {
    let before = messages_up();
    let result = blow();
    lower_new(&before);
    result
}

/// The battle messages up now, for `lower_new`.
pub(super) fn messages_up() -> Vec<ScreenMessage> {
    messages().take(MOST_MESSAGES).collect()
}

/// Puts each message made since `before` a line below those of `before` it would cover.
pub(super) fn lower_new(before: &[ScreenMessage]) {
    // One that has gone since is no longer in the list, and its memory not to be read.
    let earlier: Vec<(i32, i32)> = messages().filter(|m| is_in(before, *m)).map(|m| (m.x().get(), m.y().get())).collect();
    for message in messages().filter(|m| !is_in(before, *m)) {
        if let Some(lowered) = lowered_y((message.x().get(), message.y().get()), earlier.iter().copied()) {
            message.y().set(lowered);
        }
    }
}

fn is_in(list: &[ScreenMessage], message: ScreenMessage) -> bool {
    list.iter().any(|m| place(*m) == place(message))
}

/// The most battle messages noted before a further blow (a battle has a few at a time).
const MOST_MESSAGES: usize = 64;
/// How far a damage number goes below another it would cover, in pixels: its digits are 23 high.
const LINE: i32 = 26;
/// How far apart in x two numbers are still over the same unit, in pixels.
const SAME_UNIT: i32 = 24;

/// The battle messages at map points (damage numbers and the like).
fn messages() -> impl Iterator<Item = ScreenMessage> {
    bridge::world::objects(10_000).filter_map(|o| o.as_screen_message()).filter(|m| m.pinned().get() == 0)
}

/// How far an earlier number below a new one may rise into it, in pixels, before the new one
/// starts to rise too.
const RISE: i32 = 20;

/// The y a new number at `at` gets so that it is a line below every earlier one over the same
/// unit (`earlier`: their x, y) that it would meet; None when it meets none.
fn lowered_y(at: (i32, i32), earlier: impl Iterator<Item = (i32, i32)> + Clone) -> Option<i32> {
    let mut lowered = at.1;
    while let Some((_, y)) = earlier.clone().find(|&(x, y)| (x - at.0).abs() < SAME_UNIT && y + LINE > lowered && y - LINE - RISE < lowered) {
        lowered = y + LINE;
    }
    (lowered != at.1).then_some(lowered)
}

fn next() -> std::sync::MutexGuard<'static, Option<Blow>> {
    NEXT.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(test)]
mod tests {
    use super::{lowered_y, split};

    #[test]
    fn puts_a_number_below_an_earlier_one() {
        // The first blow's number has risen 10 pixels: the second goes a line below it.
        assert_eq!(lowered_y((300, 200), [(302, 190)].into_iter()), Some(216));
        // Far enough above already, or over another unit: left where it is.
        assert_eq!(lowered_y((300, 200), [(300, 170)].into_iter()), None);
        assert_eq!(lowered_y((300, 200), [(400, 195)].into_iter()), None);
        // Two earlier ones: below both, in whatever order they come.
        assert_eq!(lowered_y((300, 200), [(300, 216), (300, 190)].into_iter()), Some(242));
        // Far below, over a unit nearer the camera: left where it is.
        assert_eq!(lowered_y((300, 200), [(300, 270)].into_iter()), None);
    }

    #[test]
    fn splits_with_the_larger_half_first() {
        assert_eq!(split(30), (15, 15));
        assert_eq!(split(15), (8, 7));
        assert_eq!(split(2), (1, 1));
    }
}

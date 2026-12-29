//! attack_focus.rs: who attacks whom right now, for the depth of field (render/depth_of_field.rs):
//! the heroes' and the enemies' attacks alike, also on empty ground.
//!
//! **An attack** is the steps `attack_start` queues for the attacker (attack_cards.rs), and an enemy's two
//! waits before them, in which the camera goes there and the squares it reaches are shown. It is under
//! way from the first of these steps the attacker takes until its hit: the end of the first `ACTION_WAIT` among
//! them. The steps after it (the rest of the animation, the camera's zoom out) take up to some seconds more. What it
//! fired may still fly then, but the focus leaves so slowly (render/depth_of_field.rs, `EASES`) that it is seen in it.
//! An enemy's is queued long before it plays, with its walk; until then it does not count, nor while the enemy
//! already aims but waits for others' attacks to be over (enemy_moves.rs).

use super::attack_cards::{covered, hit_wait, steps};
use super::enemy_moves::{attack_held, pending};
use bridge::battle::{ACTION_WAIT_BEFORE_ATTACK, ACTION_WAIT_SHOWING_TARGET, GRID, Unit};
use bridge::characters::{ACTION_QUEUE_LENGTH, Character};
use bridge::items::Item;
use bridge::world::WorldObject;
use std::cell::RefCell;

struct Attack {
    attacker: Unit,
    /// Its steps up to the hit in the attacker's action queue: the first, and one past the last.
    first: u32,
    end: u32,
    targets: Vec<Unit>,
    /// The square it is aimed at.
    square: (i32, i32),
    begun: bool,
}

thread_local! {
    static ATTACKS: RefCell<Vec<Attack>> = const { RefCell::new(Vec::new()) };
}

/// An attack under way, as the depth of field needs it.
pub struct Fight<W = WorldObject> {
    /// The attacker and whom it hits.
    pub who: Vec<W>,
    pub square: (i32, i32),
}

/// `attack_start` queued the steps from `first` to `end` for `attacker` (attack_cards.rs).
pub fn queued(attacker: Unit, first: u32, end: u32, from: (i32, i32), to: (i32, i32), weapon: Item) {
    if !crate::render::depth_of_field::wanted() || first == end {
        return;
    }
    let character = attacker.character();
    let mut start = first;
    // Not further back than the two waits: the queue is a ring, and older steps stay in it.
    for _ in 0..2 {
        let before = (start + ACTION_QUEUE_LENGTH - 1) % ACTION_QUEUE_LENGTH;
        if ![ACTION_WAIT_BEFORE_ATTACK, ACTION_WAIT_SHOWING_TARGET].contains(&character.queued(before).kind().get()) || !pending(character, before) {
            break;
        }
        start = before;
    }
    let end = hit_wait(character, first, end).map_or(end, |wait| (wait + 1) % ACTION_QUEUE_LENGTH);
    let attack = Attack { attacker, first: start, end, targets: covered(weapon, from, to), square: to, begun: false };
    ATTACKS.with_borrow_mut(|a| a.push(attack));
}

/// Whether the attacker is on one of the attack's steps.
fn on_a_step(character: Character, attack: &Attack) -> bool {
    character.action().get().is_some_and(|current| steps(attack.first, attack.end).any(|index| character.queued(index) == current))
}

/// The attacks under way; those that are over are dropped.
pub fn under_way() -> Vec<Fight> {
    ATTACKS.with_borrow_mut(|attacks| {
        if GRID.get().is_none() {
            attacks.clear();
        }
        attacks.retain_mut(|attack| {
            let character = attack.attacker.character();
            let hit = (attack.end + ACTION_QUEUE_LENGTH - 1) % ACTION_QUEUE_LENGTH;
            attack.begun |= on_a_step(character, attack) && !attack_held(attack.attacker, hit);
            pending(character, hit)
        });
        let fights = attacks.iter().filter(|a| a.begun);
        fights.map(|a| Fight { who: std::iter::once(a.attacker).chain(a.targets.iter().copied()).map(|u| u.object()).collect(), square: a.square }).collect()
    })
}

/// Another location's background was loaded: its units are gone.
pub fn forget() {
    ATTACKS.with_borrow_mut(Vec::clear);
}

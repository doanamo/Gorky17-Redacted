//! attack_cards.rs: while an attack plays, every unit it hits keeps a card (unit_cards.rs: its
//! name, health and known armour and immunities, without the attack preview's rows), so the
//! player sees the damage land on its health bar. Heroes' and enemies' attacks alike (an
//! addition; the original shows a unit's info only while the mouse is on it).
//!
//! **The attack:** `attack_start` returns 0 once it has started: it has rolled and queued the
//! attacker's actions (`attack_queue_steps`). A hero's, from the aiming mode's click, are a turn
//! toward the target, the attack's animation and a wait (`ACTION_WAIT`) from its start to the
//! hit, at once. An enemy's come from its plan, queued when the plan is made: its walk, the two
//! waits before an attack, the turn, the animation and that wait, and whatever follows. The hit
//! lands when the wait ends, or a projectile's after it (a rocket's about 0.6 s later); each
//! target then plays its own hit or death. After
//! the click the aiming mode puts the normal mode back, which draws no info then.
//! **The targets** are the fighters on the tiles the weapon's area covers at the target tile
//! (`Item::area`, the method the attack lists its targets with), as the attack preview counts
//! them, and the museum terminal (`03mm_monitor`, a class of its own: `WorldObject::as_terminal`),
//! which the enemies there attack; other scenery (obstacles) gets no card. The terminal's info
//! methods are the heroes', so its card has a hero's green health bar.
//! **How long:** from the first tick the attacker's current action is the attack's own wait to
//! the hit (the first `ACTION_WAIT` among the steps `attack_start` queued; the attack is dropped
//! once that step is no longer to come without having been seen: an enemy's undone plan, its
//! death) until the attacker is past the attack's waits (some classes queue more after the hit:
//! the spider's wind-down, the Invisible's poisoning), then while no target's health has changed
//! yet, for at most `FLIGHT_SECONDS` (a projectile on its way), and while a living target has an
//! action queued or is busy (`Unit::busy`); then `HOLD_SECONDS` more so the hit can be read, and
//! until no lost health is shrinking. What the attacker does afterwards does not count. At most
//! `MAX_SECONDS` from the animation's start, and `WAIT_SECONDS` from the call to it. A target
//! killed by the hit keeps its card (empty health bar) but does not hold the cards up with its
//! death and fade-out. The game takes a dead fighter off the grid at once, so its card's
//! size on the board comes from the tiles it last had.
//! **Several attacks** are followed at once: an enemy's attack starts when its plan is committed,
//! long before it plays, and with simultaneous enemies (enemy_moves.rs) the next enemies' plans
//! are committed meanwhile, their steps held back in the queue (so an attacker may have no
//! current action for a while before its attack plays). Each attack shows its targets' cards
//! while it plays; a unit two of them show has one card, its health bar from the latest.
//! **The lost health** (as in fighting games): when a target's health drops, the part of its
//! health bar the hit took stays, in the attack preview's dim colour (unit_cards.rs, `trail_bar`), for
//! `TRAIL_STAY`, then shrinks to the health left over `TRAIL_DRAIN`, quickly at first. Together
//! they end well within `HOLD_SECONDS` of the hit, and the cards never end before it is gone, so
//! the player always sees it end. A second hit while it shows starts it again from what it shows.
//! **Drawn** with the cards the modes draw (the aiming mode's preview, the hovered unit), so they
//! never overlap; in a frame where no mode draws cards, after the current mode's draw
//! (`location_mode_draw`).
//! **Under the screens and popups:** the cards belong to the board, so while a screen over it is
//! the current mode (the level-up, the victory, the battle summary, the game over) or one of the
//! panel's popups is open, every card is drawn before the mode's draw, which then covers it: the
//! targets' and the unit's under the mouse, whose info the normal mode draws after its panel. A
//! hit that raises a hero's level opens the level-up screen while its targets' cards still show.
//! `--no-unit-cards` turns them off with the cards.

use super::unit_cards;
use crate::game::motion::claw_lift;
use bridge::Flow;
use bridge::battle::{AIM_MODE, BATTLE_SUMMARY, CURRENT_MODE, GAME_OVER_MODE, GRID, NORMAL_MODE, Unit, VICTORY_MODE, attack_start};
use super::{attack_focus, enemy_moves};
use bridge::characters::{ACTION_QUEUE_LENGTH, ACTION_WAIT, Character};
use bridge::items::Item;
use bridge::location::location_mode_draw;
use bridge::panel::{ITEM_LIST_OPEN, STATS_OPEN, STATS_POPUP, WEAPON_SKILLS_OPEN};
use bridge::place;
use std::cell::{Cell, RefCell};

/// How long the cards stay once the attack is over, the longest they wait for a projectile's
/// hit after the attack's animation, the longest an attack keeps them, and the longest an attack
/// waits for its animation (an enemy's, committed long before it plays), in seconds.
const HOLD_SECONDS: f64 = 1.0;
const FLIGHT_SECONDS: f64 = 2.0;
const MAX_SECONDS: f64 = 15.0;
const WAIT_SECONDS: f64 = 60.0;
/// How long the health a hit took stays on the health bar, then how long it takes to shrink away.
const TRAIL_STAY: f64 = 0.35;
const TRAIL_DRAIN: f64 = 0.35;

/// The health a hit took, still shown on a target's health bar: the health the bar showed before
/// it, and when it landed.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Trail {
    top: i32,
    since: f64,
}

/// The share of a trail still shown `elapsed` seconds after its hit: all of it for `TRAIL_STAY`,
/// then less, fast at first and gently at the end, until it is gone (None).
fn trail_share(elapsed: f64) -> Option<f64> {
    let p = (elapsed - TRAIL_STAY).max(0.0) / TRAIL_DRAIN;
    (p < 1.0).then(|| (1.0 - p) * (1.0 - p))
}

/// A target's trail once its health went from `old` to `new` at time `t`: a drop shows the health
/// lost from the top of the trail it shows (or from `old`), anything else ends it.
fn trail_after(trail: Option<Trail>, old: Option<i32>, new: Option<i32>, t: f64) -> Option<Trail> {
    match (old, new) {
        _ if old == new => trail,
        (Some(old), Some(new)) if new < old => {
            let shown = trail.and_then(|tr| trail_share(t - tr.since).map(|share| old + ((tr.top - old) as f64 * share).round() as i32));
            Some(Trail { top: shown.unwrap_or(old).max(old), since: t })
        }
        _ => None,
    }
}

/// An attack started.
struct Attack {
    attacker: Unit,
    /// The indexes in the attacker's action queue of its wait from the attack's animation to the
    /// hit, and of the step after the attack's last.
    wait: u32,
    end: u32,
    targets: Vec<Unit>,
    /// The tiles each target last stood on (none if it never was on the grid).
    tiles: Vec<Option<unit_cards::Tiles>>,
    /// The targets' health as last seen (from its animation's start), and the health their last
    /// hits took, still shown.
    health: Vec<Option<i32>>,
    trails: Vec<Option<Trail>>,
    /// When `attack_start` started it, when its animation started (the cards shown from then)
    /// and ended, when a target's health last changed, and since when nothing has held the
    /// cards up (seconds on the runtime's clock).
    started: f64,
    shown: Option<f64>,
    ended: Option<f64>,
    hit: Option<f64>,
    idle_since: Option<f64>,
}

thread_local! {
    /// The attacks started and not over, oldest first.
    static ATTACKS: RefCell<Vec<Attack>> = const { RefCell::new(Vec::new()) };
    /// Set when the cards were drawn in this frame's mode draw.
    static DRAWN: Cell<bool> = const { Cell::new(false) };
    /// Set while a mode draws over this frame's cards, already drawn.
    static BENEATH: Cell<bool> = const { Cell::new(false) };
}

fn now() -> f64 {
    crate::state().clock.now().as_secs_f64()
}

fn trace(text: std::fmt::Arguments) {
    if crate::state().trace_game {
        eprintln!("gorky17: attack cards: {text}");
    }
}

/// Whether a unit the hit covers gets a card: a fighter or the museum terminal.
fn has_card(unit: Unit) -> bool {
    let object = unit.object();
    object.is_fighter() || object.as_terminal().is_some()
}

/// The units with a card on the tiles a hit at `to` from `from` covers, each once, without units
/// away.
pub(super) fn covered(weapon: Item, from: (i32, i32), to: (i32, i32)) -> Vec<Unit> {
    let Some(grid) = GRID.get() else { return Vec::new() };
    let mut units: Vec<Unit> = Vec::new();
    for (x, y) in weapon.hit_tiles(from, to) {
        if let Some(unit) = grid.cell(x, y).and_then(|c| c.battle_unit())
            && !units.contains(&unit)
            && unit.away().get() == 0
            && has_card(unit)
        {
            units.push(unit);
        }
    }
    units
}

fn health(unit: Unit) -> Option<i32> {
    unit.character().health().get().map(|h| h.get())
}

/// The indexes of an action queue's steps from `first` to `end` (not included).
pub(super) fn steps(first: u32, end: u32) -> impl Iterator<Item = u32> {
    let count = (end + ACTION_QUEUE_LENGTH - first) % ACTION_QUEUE_LENGTH;
    (0..count).map(move |k| (first + k) % ACTION_QUEUE_LENGTH)
}

/// The first `ACTION_WAIT` among the steps queued from `first` to `end`: the wait from an
/// attack's animation to its hit (some attacks queue more after it: the rest of the animation,
/// the Invisible's poisoning).
pub(super) fn hit_wait(character: Character, first: u32, end: u32) -> Option<u32> {
    steps(first, end).find(|&index| character.queued(index).kind().get() == ACTION_WAIT)
}

/// True while the attacker is on one of the attack's waits from the one to its hit on: its
/// animation plays.
fn playing(attack: &Attack) -> bool {
    let character = attack.attacker.character();
    character.action().get().is_some_and(|current| {
        steps(attack.wait, attack.end).any(|index| character.queued(index) == current && current.kind().get() == ACTION_WAIT)
    })
}

/// Hook on `attack_start`: the original, then, once the attack has started, its targets get
/// cards when its animation starts.
pub fn start(this: u32, attacker: Option<Unit>, from_x: i32, from_y: i32, to_x: i32, to_y: i32, weapon: Option<Item>, flag: u32) -> Flow<u32> {
    let first = attacker.map(|a| a.character().queue_write().get());
    // Its steps are those attack_start queues; an enemy's plan queues them in their place in it.
    let result = attack_start::original(this, attacker, from_x, from_y, to_x, to_y, weapon, flag);
    if result == 0
        && let (Some(attacker), Some(first)) = (attacker, first)
    {
        // Before anything reads the steps' waits.
        claw_lift::attack_queued(attacker.character(), first, attacker.character().queue_write().get());
        if let Some(weapon) = weapon {
            attack_focus::queued(attacker, first, attacker.character().queue_write().get(), (from_x, from_y), (to_x, to_y), weapon);
        }
    }
    if result == 0
        && unit_cards::enabled()
        && let (Some(attacker), Some(weapon), Some(first)) = (attacker, weapon, first)
    {
        let targets = covered(weapon, (from_x, from_y), (to_x, to_y));
        trace(format_args!("{} target(s) from {from_x},{from_y} at {to_x},{to_y}", targets.len()));
        let end = attacker.character().queue_write().get();
        let Some(wait) = hit_wait(attacker.character(), first, end).filter(|_| !targets.is_empty()) else {
            return Flow::Done(result);
        };
        let attack = Attack {
            attacker,
            wait,
            end,
            health: targets.iter().map(|&u| health(u)).collect(),
            tiles: targets.iter().map(|&u| unit_cards::footprint(u)).collect(),
            trails: vec![None; targets.len()],
            targets,
            started: now(),
            shown: None,
            ended: None,
            hit: None,
            idle_since: None,
        };
        ATTACKS.with(|a| a.borrow_mut().push(attack));
    }
    Flow::Done(result)
}

/// True while a living unit acts: an action queued or busy.
pub(super) fn acting(unit: Unit) -> bool {
    unit.away().get() == 0 && (unit.action().get().is_some() || unit.busy().get() > 0)
}

/// What an attack does this frame.
enum Step {
    /// Its cards not shown yet.
    Waiting,
    Show,
    Over,
}

/// Moves an attack on to time `t`: its animation starting and ending, its hit, its end.
fn step(attack: &mut Attack, t: f64) -> Step {
    if attack.shown.map_or(t - attack.started > WAIT_SECONDS, |shown| t - shown > MAX_SECONDS) {
        return Step::Over;
    }
    let character = attack.attacker.character();
    if attack.shown.is_none() {
        if character.action().get().is_some_and(|current| current == character.queued(attack.wait)) {
            attack.shown = Some(t);
            // Its targets' health from now: an earlier attack may have hit them since it started.
            attack.health = attack.targets.iter().map(|&u| health(u)).collect();
            trace(format_args!("shown after {:.2} s", t - attack.started));
        } else if enemy_moves::pending(character, attack.wait) {
            return Step::Waiting;
        } else {
            trace(format_args!("dropped after {:.2} s", t - attack.started));
            return Step::Over;
        }
    }
    let health: Vec<Option<i32>> = attack.targets.iter().map(|&u| health(u)).collect();
    if health != attack.health {
        for ((trail, &old), &new) in attack.trails.iter_mut().zip(&attack.health).zip(&health) {
            *trail = trail_after(*trail, old, new, t);
        }
        attack.health = health;
        attack.hit = Some(t);
    }
    if attack.ended.is_none() && !playing(attack) {
        attack.ended = Some(t);
    }
    let draining = attack.trails.iter().flatten().any(|tr| trail_share(t - tr.since).is_some());
    let held = match attack.ended {
        None => true,
        Some(ended) => (attack.hit.is_none() && t - ended < FLIGHT_SECONDS) || attack.targets.iter().any(|&u| acting(u)),
    };
    if held {
        attack.idle_since = None;
    } else if t - *attack.idle_since.get_or_insert(t) > HOLD_SECONDS && !draining {
        trace(format_args!("over after {:.2} s shown", t - attack.shown.unwrap_or(t)));
        return Step::Over;
    }
    Step::Show
}

/// The units the attacks under way show cards on (none before an attack's animation, and none
/// once it is over, which ends it), without those whose fade-out has started.
fn targets() -> Vec<Unit> {
    let t = now();
    ATTACKS.with(|a| {
        let mut attacks = a.borrow_mut();
        if !unit_cards::enabled() {
            attacks.clear();
        }
        let mut shown: Vec<Unit> = Vec::new();
        attacks.retain_mut(|attack| {
            for (tiles, &unit) in attack.tiles.iter_mut().zip(&attack.targets) {
                if let Some(standing) = unit_cards::footprint(unit) {
                    *tiles = Some(standing);
                }
            }
            match step(attack, t) {
                Step::Waiting => true,
                Step::Show => {
                    for &unit in &attack.targets {
                        if unit.character().fading().get() == 0 && !shown.contains(&unit) {
                            shown.push(unit);
                        }
                    }
                    true
                }
                Step::Over => false,
            }
        });
        shown
    })
}

/// The latest attack under way showing `unit`'s card: what `get` gives for it there.
fn latest<T>(unit: Unit, get: impl Fn(&Attack, usize) -> Option<T>) -> Option<T> {
    ATTACKS.with(|a| {
        let attacks = a.borrow();
        let attack = attacks.iter().rev().find(|attack| attack.shown.is_some() && attack.targets.contains(&unit))?;
        get(attack, attack.targets.iter().position(|&u| u == unit)?)
    })
}

/// The tiles a target of an attack under way last had, for a killed target's card
/// (unit_cards.rs, `feet`).
pub fn last_tiles(unit: Unit) -> Option<unit_cards::Tiles> {
    latest(unit, |attack, i| attack.tiles[i])
}

/// The health a hit took from a target of an attack under way that its health bar still shows:
/// the health the bar showed before the hit, and the share of the part between that and the
/// health left still shown (unit_cards.rs, `trail_bar`).
pub fn trail(unit: Unit) -> Option<(i32, f64)> {
    latest(unit, |attack, i| {
        let trail = attack.trails[i]?;
        Some((trail.top, trail_share(now() - trail.since)?))
    })
}

/// Adds a plain card for each target of the attacks under way that `cards` has none for
/// (unit_cards.rs, `draw_cards`).
pub fn add_targets(cards: &mut Vec<(Unit, Vec<unit_cards::Row>, Option<i32>)>) {
    DRAWN.with(|d| d.set(true));
    for unit in targets() {
        if !cards.iter().any(|c| c.0 == unit) {
            cards.push((unit, Vec::new(), None));
        }
    }
}

/// True when the mode about to draw covers the cards: a screen over the board, or an open popup
/// of the panel (not while aiming, whose preview is drawn with the targets' cards).
fn covered_by_mode() -> bool {
    let Some(mode) = CURRENT_MODE.get() else { return false };
    let screens = [place(STATS_POPUP), place(VICTORY_MODE), place(BATTLE_SUMMARY), place(GAME_OVER_MODE)];
    screens.contains(&place(mode)) || (mode != AIM_MODE && (ITEM_LIST_OPEN.get() || WEAPON_SKILLS_OPEN.get() || STATS_OPEN.get()))
}

/// The unit whose info the normal mode is about to draw, if it is the current mode.
fn pointed_unit() -> Option<Unit> {
    let mode = CURRENT_MODE.get().filter(|&mode| mode == NORMAL_MODE)?.as_normal_mode();
    mode.pointed().get().filter(|unit| !mode.info_off().get() && unit.object().shows_info())
}

/// True while a mode draws over this frame's cards: the unit's info it draws is already there
/// (unit_cards.rs, `hover_info`).
pub fn beneath() -> bool {
    BENEATH.with(|b| b.get())
}

/// Hook on `location_mode_draw`: the original (the current mode's draw), with the cards before it
/// when it covers them, else the attack's cards after it when the mode drew no cards. Only when
/// the cards are on (not in a drawing in the original's look, where drawing them would drop the
/// attack's cards: `targets`).
pub fn mode_draw() -> Flow {
    let beneath = unit_cards::enabled() && covered_by_mode();
    if beneath {
        unit_cards::draw_cards(pointed_unit().map(|unit| (unit, Vec::new(), None)).into_iter().collect());
    }
    DRAWN.with(|d| d.set(beneath));
    BENEATH.with(|b| b.set(beneath));
    location_mode_draw::original();
    BENEATH.with(|b| b.set(false));
    if unit_cards::enabled() && !DRAWN.with(|d| d.get()) && ATTACKS.with(|a| !a.borrow().is_empty()) {
        unit_cards::draw_cards(Vec::new());
    }
    Flow::Done(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trail_stays_then_shrinks_in_time() {
        assert_eq!(trail_share(0.0), Some(1.0));
        assert_eq!(trail_share(TRAIL_STAY), Some(1.0));
        assert!((trail_share(TRAIL_STAY + TRAIL_DRAIN / 2.0).unwrap() - 0.25).abs() < 1e-9);
        assert_eq!(trail_share(TRAIL_STAY + TRAIL_DRAIN), None);
        // It is gone well before the cards go.
        assert!(TRAIL_STAY + TRAIL_DRAIN < HOLD_SECONDS);
    }

    #[test]
    fn trail_follows_the_hits() {
        // A hit shows what it took; no change keeps the trail; healing ends it.
        let first = trail_after(None, Some(100), Some(70), 1.0);
        assert_eq!(first, Some(Trail { top: 100, since: 1.0 }));
        assert_eq!(trail_after(first, Some(70), Some(70), 1.2), first);
        assert_eq!(trail_after(first, Some(70), Some(80), 1.2), None);
        // A second hit while the first still shows all it took starts from its top.
        assert_eq!(trail_after(first, Some(70), Some(50), 1.1), Some(Trail { top: 100, since: 1.1 }));
        // Halfway through the shrink a quarter of what it took is still shown.
        let half = 1.0 + TRAIL_STAY + TRAIL_DRAIN / 2.0;
        let big = trail_after(None, Some(100), Some(60), 1.0);
        assert_eq!(trail_after(big, Some(60), Some(50), half), Some(Trail { top: 70, since: half }));
        // Once it is gone, from the health before the hit.
        assert_eq!(trail_after(first, Some(70), Some(50), 3.0), Some(Trail { top: 70, since: 3.0 }));
    }
}

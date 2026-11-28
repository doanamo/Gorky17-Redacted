//! attack_cards.rs: while an attack plays, every unit it hits keeps a card (unit_cards.rs: its
//! name, health and known armour and immunities, without the attack preview's rows), so the
//! player sees the damage land on its health bar. Heroes' and enemies' attacks alike (an
//! addition; the original shows a unit's info only while the mouse is on it).
//!
//! **The attack:** `attack_start` returns 0 once it has started: it has rolled and queued the
//! attacker's actions. A hero's, from the aiming mode's click, are a turn toward the target and
//! the attack's animation (`ACTION_ANIMATION`) at once. An enemy's come from its plan, queued
//! when the plan is made: its walk, the two waits before an attack, the turn, then the
//! animation, and whatever follows. The hit lands inside the animation, or a projectile's
//! after it (a rocket's about 0.6 s later); each target then plays its own hit or death. After
//! the click the aiming mode puts the normal mode back, which draws no info then.
//! **The targets** are the fighters on the tiles the weapon's area covers at the target tile
//! (`Item::area`, the method the attack lists its targets with), as the attack preview counts
//! them, and the museum terminal (`03mm_monitor`, a class of its own: `WorldObject::as_terminal`),
//! which the enemies there attack; other scenery (obstacles) gets no card. The terminal's info
//! methods are the heroes', so its card has a hero's green health bar.
//! **How long:** from the first tick the attacker's current action is the animation (the
//! attack is dropped if its queue empties before that) until the animation ends, then while no
//! target's health has changed yet, for at most `FLIGHT_SECONDS` (a projectile on its way),
//! and while a living target has an action queued or is busy (`Unit::busy`); then
//! `HOLD_SECONDS` more so the hit can be read. What the attacker does afterwards does not count.
//! At most `MAX_SECONDS` from the call. A target killed by the hit keeps its card (empty health
//! bar) but does not hold the cards up with its death and fade-out. The game takes a dead
//! fighter off the grid at once, so its card stays below the tiles it last stood on. A new
//! attack replaces the cards.
//! **Drawn** with the cards the modes draw (the aiming mode's preview, the hovered unit), so they
//! never overlap; in a frame where no mode draws cards, after the current mode's draw
//! (`location_mode_draw`). `--original-unit-info` turns them off with the cards.

use super::unit_cards;
use bridge::Flow;
use bridge::battle::{ACTION_ANIMATION, GRID, Unit, attack_start};
use bridge::items::Item;
use bridge::location::location_mode_draw;
use std::cell::{Cell, RefCell};

/// How long the cards stay once the attack is over, the longest they wait for a projectile's
/// hit after the attack's animation, and the longest an attack keeps them, in seconds.
const HOLD_SECONDS: f64 = 1.0;
const FLIGHT_SECONDS: f64 = 2.0;
const MAX_SECONDS: f64 = 15.0;

/// An attack started.
struct Attack {
    attacker: Unit,
    targets: Vec<Unit>,
    /// The tiles each target last stood on (none if it never was on the grid).
    tiles: Vec<Option<unit_cards::Tiles>>,
    /// The targets' health as last seen.
    health: Vec<Option<i32>>,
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
    static ATTACK: RefCell<Option<Attack>> = const { RefCell::new(None) };
    /// Set when the cards were drawn in this frame's mode draw.
    static DRAWN: Cell<bool> = const { Cell::new(false) };
}

fn now() -> f64 {
    crate::state().clock.now().as_secs_f64()
}

fn trace(text: std::fmt::Arguments) {
    if crate::state().trace {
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
fn covered(weapon: Item, from: (i32, i32), to: (i32, i32)) -> Vec<Unit> {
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

/// Hook on `attack_start`: the original, then, once the attack has started, its targets get
/// cards when its animation starts.
pub fn start(this: u32, attacker: Option<Unit>, from_x: i32, from_y: i32, to_x: i32, to_y: i32, weapon: Option<Item>, flag: u32) -> Flow<u32> {
    let result = attack_start::original(this, attacker, from_x, from_y, to_x, to_y, weapon, flag);
    if result == 0
        && unit_cards::enabled()
        && let (Some(attacker), Some(weapon)) = (attacker, weapon)
    {
        let targets = covered(weapon, (from_x, from_y), (to_x, to_y));
        trace(format_args!("{} target(s) from {from_x},{from_y} at {to_x},{to_y}", targets.len()));
        let attack = Attack {
            attacker,
            health: targets.iter().map(|&u| health(u)).collect(),
            tiles: targets.iter().map(|&u| unit_cards::footprint(u)).collect(),
            targets,
            started: now(),
            shown: None,
            ended: None,
            hit: None,
            idle_since: None,
        };
        ATTACK.with(|a| *a.borrow_mut() = (!attack.targets.is_empty()).then_some(attack));
    }
    Flow::Done(result)
}

/// True while a living unit acts: an action queued or busy.
fn acting(unit: Unit) -> bool {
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
    if t - attack.started > MAX_SECONDS {
        return Step::Over;
    }
    let animation = attack.attacker.action().get().map(|a| a.kind().get() == ACTION_ANIMATION);
    if attack.shown.is_none() {
        match animation {
            Some(true) => {
                attack.shown = Some(t);
                trace(format_args!("shown after {:.2} s", t - attack.started));
            }
            Some(false) => return Step::Waiting,
            None => return Step::Over,
        }
    }
    let health: Vec<Option<i32>> = attack.targets.iter().map(|&u| health(u)).collect();
    if health != attack.health {
        attack.health = health;
        attack.hit = Some(t);
    }
    if attack.ended.is_none() && animation != Some(true) {
        attack.ended = Some(t);
    }
    let held = match attack.ended {
        None => true,
        Some(ended) => (attack.hit.is_none() && t - ended < FLIGHT_SECONDS) || attack.targets.iter().any(|&u| acting(u)),
    };
    if held {
        attack.idle_since = None;
    } else if t - *attack.idle_since.get_or_insert(t) > HOLD_SECONDS {
        trace(format_args!("over after {:.2} s shown", t - attack.shown.unwrap_or(t)));
        return Step::Over;
    }
    Step::Show
}

/// The units the attack under way shows cards on (none before its animation and once it is
/// over, which ends it), without those whose fade-out has started.
fn targets() -> Vec<Unit> {
    ATTACK.with(|a| {
        let mut slot = a.borrow_mut();
        let Some(attack) = slot.as_mut() else { return Vec::new() };
        for (tiles, &unit) in attack.tiles.iter_mut().zip(&attack.targets) {
            if let Some(standing) = unit_cards::footprint(unit) {
                *tiles = Some(standing);
            }
        }
        let step = if unit_cards::enabled() { step(attack, now()) } else { Step::Over };
        match step {
            Step::Waiting => Vec::new(),
            Step::Show => attack.targets.iter().copied().filter(|u| u.character().fading().get() == 0).collect(),
            Step::Over => {
                *slot = None;
                Vec::new()
            }
        }
    })
}

/// The tiles a target of the attack under way last stood on: a killed target's card stays there
/// (unit_cards.rs, `feet`).
pub fn last_tiles(unit: Unit) -> Option<unit_cards::Tiles> {
    ATTACK.with(|a| {
        let slot = a.borrow();
        let attack = slot.as_ref()?;
        attack.targets.iter().position(|&u| u == unit).and_then(|i| attack.tiles[i])
    })
}

/// Adds a plain card for each target of the attack under way that `cards` has none for
/// (unit_cards.rs, `draw_cards`).
pub fn add_targets(cards: &mut Vec<(Unit, Vec<unit_cards::Row>, Option<i32>)>) {
    DRAWN.with(|d| d.set(true));
    for unit in targets() {
        if !cards.iter().any(|c| c.0 == unit) {
            cards.push((unit, Vec::new(), None));
        }
    }
}

/// Hook on `location_mode_draw`: the original (the current mode's draw), then the attack's cards
/// when the mode drew no cards.
pub fn mode_draw() -> Flow {
    DRAWN.with(|d| d.set(false));
    location_mode_draw::original();
    if !DRAWN.with(|d| d.get()) && ATTACK.with(|a| a.borrow().is_some()) {
        unit_cards::draw_cards(Vec::new());
    }
    Flow::Done(())
}

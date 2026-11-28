//! attack_cards.rs: while an attack plays, every unit it hits keeps a card (unit_cards.rs: its
//! name, health and known armour and immunities, without the attack preview's rows), so the
//! player sees the damage land on its health bar. Heroes' and enemies' attacks alike (an
//! addition; the original shows a unit's info only while the mouse is on it).
//!
//! **The attack:** `attack_start` (heroes' from the aiming mode's click, enemies' from their
//! turn) returns 0 once it has started: it has rolled and queued the attacker's animation, and
//! the hits land later, at the animation's impacts, each target then playing its own hit or
//! death. After the click the aiming mode puts the normal mode back, which draws no info then.
//! **The targets** are the fighters on the tiles the weapon's area covers at the target tile
//! (`Item::area`, the method the attack lists its targets with), as the attack preview counts
//! them; obstacles get no card.
//! **How long:** while the attacker or a living target has an action queued or is busy
//! (`Unit::busy`), then `HOLD_SECONDS` more so the last hit can be read; at most
//! `MAX_SECONDS`. A target killed by the hit keeps its card (empty health bar) but does not hold
//! the cards up with its death and fade-out. A new attack replaces the cards.
//! **Drawn** with the cards the modes draw (the aiming mode's preview, the hovered unit), so they
//! never overlap; in a frame where no mode draws cards, after the current mode's draw
//! (`location_mode_draw`). `--original-unit-info` turns them off with the cards.

use super::unit_cards;
use bridge::Flow;
use bridge::battle::{GRID, Unit, attack_start};
use bridge::items::Item;
use bridge::location::location_mode_draw;
use std::cell::{Cell, RefCell};

/// How long the cards stay once the attack has stopped acting, and the longest an attack keeps
/// them, in seconds.
const HOLD_SECONDS: f64 = 1.0;
const MAX_SECONDS: f64 = 15.0;

/// The attack under way.
struct Attack {
    attacker: Unit,
    targets: Vec<Unit>,
    /// When it started, and since when nobody has been acting (seconds on the runtime's clock).
    started: f64,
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

/// The fighters on the tiles a hit at `to` from `from` covers, each once, without units away.
fn covered(weapon: Item, from: (i32, i32), to: (i32, i32)) -> Vec<Unit> {
    let Some(grid) = GRID.get() else { return Vec::new() };
    let mut units: Vec<Unit> = Vec::new();
    for (x, y) in weapon.hit_tiles(from, to) {
        if let Some(unit) = grid.cell(x, y).and_then(|c| c.battle_unit())
            && !units.contains(&unit)
            && unit.away().get() == 0
            && unit.object().is_fighter()
        {
            units.push(unit);
        }
    }
    units
}

/// Hook on `attack_start`: the original, then, once the attack has started, its targets keep
/// cards.
pub fn start(this: u32, attacker: Option<Unit>, from_x: i32, from_y: i32, to_x: i32, to_y: i32, weapon: Option<Item>, flag: u32) -> Flow<u32> {
    let result = attack_start::original(this, attacker, from_x, from_y, to_x, to_y, weapon, flag);
    if result == 0
        && unit_cards::enabled()
        && let (Some(attacker), Some(weapon)) = (attacker, weapon)
    {
        let targets = covered(weapon, (from_x, from_y), (to_x, to_y));
        if crate::state().trace {
            eprintln!("gorky17: attack cards: {} target(s) from {from_x},{from_y} at {to_x},{to_y}", targets.len());
        }
        ATTACK.with(|a| *a.borrow_mut() = (!targets.is_empty()).then(|| Attack { attacker, targets, started: now(), idle_since: None }));
    }
    Flow::Done(result)
}

/// True while a living unit acts: an action queued or busy.
fn acting(unit: Unit) -> bool {
    unit.away().get() == 0 && (unit.action().get().is_some() || unit.busy().get() > 0)
}

/// The units the attack under way keeps cards on (none once it is over, which ends it), without
/// those whose fade-out has started.
fn targets() -> Vec<Unit> {
    ATTACK.with(|a| {
        let mut slot = a.borrow_mut();
        let Some(attack) = slot.as_mut() else { return Vec::new() };
        let t = now();
        if !unit_cards::enabled() || t - attack.started > MAX_SECONDS {
            *slot = None;
            return Vec::new();
        }
        if acting(attack.attacker) || attack.targets.iter().any(|&u| acting(u)) {
            attack.idle_since = None;
        } else if t - *attack.idle_since.get_or_insert(t) > HOLD_SECONDS {
            if crate::state().trace {
                eprintln!("gorky17: attack cards: over after {:.2} s", t - attack.started);
            }
            *slot = None;
            return Vec::new();
        }
        attack.targets.iter().copied().filter(|u| u.character().fading().get() == 0).collect()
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

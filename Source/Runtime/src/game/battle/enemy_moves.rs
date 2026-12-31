//! enemy_moves.rs: the enemies move at the same time. The turn plans the next enemy as soon as
//! the last one's plan is settled, not when its animations end; the walks of several enemies
//! play together when their ways do not cross, and the attacks one after the other, in the order
//! they were planned, but for the Incubus's mine throws, which hit nothing when they play and go
//! alongside the others. The enemies a battle's script adds walk in together too, the poison and
//! fire effects at the turn's start and end show together (the deaths they cause one shortly after
//! the other), and the Incubus's mines explode in quick succession.
//!
//! **The original** (`Runtime/EnemyTurns.md`, "Simultaneous enemy moves"): `enemy_turn_update` plans one
//! enemy (`enemy_plan`, `enemy_plan_commit`) and waits until its busy countdown (`unit_busy`)
//! ends before it plans the next. The commit settles the whole plan before any of it plays: the
//! path, the attack square and target, and the attack's roll (`attack_start`). The walk itself
//! is only drawn: the grid changes by queued steps (`ACTION_PLACE`: the attack square, then the
//! last square). Only a counter-attack is decided later, by a roll when the hit lands.
//!
//! **The hooks:**
//! - after `enemy_plan_commit`, the plan is noted (its path, its steps' places in the queue, the
//!   squares its attack needs: the attacker's, the hit area and the line between them) and the
//!   enemy is put on its last square at once (an attack before the walk's end has its queued
//!   step onto the attack square moved to the last square), so the next plan sees where it will
//!   stand. A barrier (below) keeps the original's places, so what the turn waits for finds it
//!   on the grid where it is drawn: a counter-attack aims at it there, and an enemy that would
//!   end on the squares of an earlier attack still to play is not hit there, nor in the way of
//!   its shot, before it has walked in. The counter-attack roll of each hero the attack
//!   hits that would roll (a weapon in hand, able to attack) is made now (`rand` in
//!   `fighter_take_hit` gets it back when the hit lands), so whether one comes is known;
//! - `unit_busy`, asked by `enemy_turn_update` about the acting enemy, answers "not busy" when
//!   its plan may go on by itself, so the turn plans the next enemy at once. A plan whose result
//!   could change the plans after it holds the turn until it is over (a barrier): an attack that
//!   may kill, that hits anything but heroes (other enemies, barrels), or that brings a
//!   counter-attack, an enemy that would end on the squares of an earlier attack still to play
//!   (its hit area or its line of fire: a shot passes no unit but a hero's Time Bomb), and an enemy that acts
//!   twice, but the Incubus (its second plan's steps follow its first's in its queue). A plan that would be a barrier only for what its attack or an earlier one may do is
//!   undone while other enemies are still to plan (its queued steps dropped, the enemy back on its square and not yet acted), and the
//!   enemy is planned again after them (`enemy_turn_update` sees it as done meanwhile), once a
//!   turn: the others walk at once instead of waiting for that attack, and its outcome changes
//!   no plan made before it;
//! - `unit_action_start` holds a queued step back: the first walk step until the way is clear
//!   (no earlier plan's or walking enemy's way crosses it, no attack under way covers it, and it
//!   does not end on an earlier attack's squares), then, while others walk, for a stagger of a
//!   few ticks (from the plan's order, so a run plays the same again); the attack's first wait
//!   until the earlier attacks are over (a mine throw neither waits for others nor is waited
//!   for) and no walking enemy crosses its squares (one stopped at its own attack does not
//!   count). A barrier attack waits until every other plan is over, so
//!   a counter-attack starts with everyone standing still. An enemy whose gun attack is held
//!   there turns and aims meanwhile, and an attack let through winds up during its waits
//!   (aim_ahead.rs);
//! - `enemy_turn_update`: the main phase stays open while plans play (its hand-over of
//!   counter-attacks runs only there); an enemy whose class commits its own way
//!   (`commits_own_way`) is planned only once the other plans are over, and played as the
//!   original does; while more enemies are to appear, the ones walking in are
//!   not waited for (their ways are kept apart as the plans' are); after a unit's start- or
//!   end-of-turn effect, the pause is cut to a tick while another unit has one due, or to
//!   `DEATH_GAP` ticks when it killed the unit (so the death sounds do not play all at once),
//!   and a unit it killed falls on its own while the turn goes on; at the turn's start, the Incubus's mines
//!   due to explode go off `BLAST_GAP` ticks apart (the game sets them off one by one, with a
//!   pause after each), the camera on the middle of them;
//! - `enemy_turn_camera` shows the middle of the enemies with something left to do and the
//!   attack under way (group_camera.rs), or with `--no-group-camera` the attack under way
//!   (attacker and target), else the first walking enemy;
//! - `battle_overlays_draw` draws the move ranges of all walking enemies together (each up to
//!   its attack) and the reach and area of the attack under way up to its hit, which go first
//!   where they meet, from the lists each commit made (the game keeps one of each, which the
//!   next plan overwrites).
//!
//! Each enemies' turn logs its length (`the enemies' turn took N ticks`), with the switch off
//! too. Off: `--no-simultaneous-enemies`.

use bridge::battle::{self, ACTION_AWAIT_COUNTERS, ACTION_WAIT_BEFORE_ATTACK, ACTION_WAIT_SHOWING_TARGET, ACTION_WALK, Overlay, SavedOverlay, Unit};
use super::aim_ahead;
use bridge::characters::{ACTION_PLACE, ACTION_PLAY, ACTION_QUEUE_LENGTH, ACTION_WAIT, Character};
use bridge::effects::IncubusMine;
use bridge::items::{GUN_ATTACK_KINDS, Item, INCUBUS_ATTACK_KIND};
use bridge::{Flow, crt};
use std::collections::HashSet;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

/// A square of the battle grid.
type Square = (i32, i32);

/// An attack a plan makes.
struct Attack {
    /// Where its first wait (`ACTION_WAIT_BEFORE_ATTACK`) is in the attacker's queue.
    start: u32,
    /// Where its last step (`ACTION_AWAIT_COUNTERS`) is: the attack is over once that is done.
    end: u32,
    /// The square it targets.
    target: Square,
    /// The path square it is made from.
    from: Square,
    /// The squares it needs while it plays: the attacker's, the hit area and the line between.
    squares: HashSet<Square>,
    /// Its first wait has been let through.
    started: bool,
    /// Fired from a gun (`GUN_ATTACK_KINDS`): it aims ahead while it waits (aim_ahead.rs).
    gun: bool,
    /// The Incubus throwing a mine (`INCUBUS_ATTACK_KIND`): it hits nothing when it plays (the mine
    /// explodes in a later turn), so it plays alongside the other attacks, neither waiting for
    /// them nor holding them up.
    throw: bool,
    /// Its turn and animation have been moved ahead of its waits, if its steps allow
    /// (aim_ahead.rs): when it was first held at its first wait (a gun's), else when it started.
    wound_up: bool,
    /// The counter-attack rolls made at the commit, per hero in the hit area.
    rolls: Vec<(Unit, i32)>,
    /// What it shows while it plays (the commit's lists): its reach, the attacker's squares and
    /// the hit area.
    reach: Vec<Square>,
    attacker: Vec<Square>,
    area: Vec<Square>,
}

/// An enemy's committed plan.
struct Plan {
    unit: Unit,
    /// The order of the commits.
    order: u32,
    /// The path's squares, the start first.
    path: Vec<Square>,
    /// The unit's size in squares per side.
    side: i32,
    /// Where the plan's steps start and end (one past the last) in the unit's queue.
    first: u32,
    end: u32,
    /// Its first walk step has been let through.
    walk_started: bool,
    /// Its walk is one step along the whole path (an enemy appearing), not one step a square.
    one_walk: bool,
    /// The squares it can walk to from where it started (the commit's move range), shown while
    /// it walks.
    range: Vec<Square>,
    /// The tick since which its way has been clear (its walk then starts after its stagger).
    clear_since: Option<u32>,
    attack: Option<Attack>,
    /// Why the turn waits for the plan to be over before planning the next enemy; none when it
    /// need not.
    barrier: Option<String>,
    /// What the plan waits for now (logged when it changes).
    waiting: Option<String>,
}

/// The plans of this enemies' turn that are not over, and the battle grid they belong to.
struct Plans {
    list: Vec<Plan>,
    next_order: u32,
    grid: Option<battle::BattleGrid>,
    /// The enemies whose first plan this turn would have held the turn: put back to be planned
    /// again after the others (once a turn each).
    put_back: Vec<Unit>,
}

static PLANS: Mutex<Plans> = Mutex::new(Plans { list: Vec::new(), next_order: 0, grid: None, put_back: Vec::new() });

/// True while `enemy_turn_update` runs (its own `unit_busy` questions).
static IN_TURN_UPDATE: AtomicBool = AtomicBool::new(false);

/// True while the turn holds its planning for an enemy with a commit of its own (logged once).
static HELD_FOR_OWN_COMMIT: AtomicBool = AtomicBool::new(false);

/// True while `enemy_turn_update` runs with more enemies to appear: the ones walking in need not
/// be waited for.
static MORE_TO_APPEAR: AtomicBool = AtomicBool::new(false);

/// The unit `fighter_take_hit` is hitting now, for the counter-attack roll.
static HIT_UNIT: Mutex<Option<Unit>> = Mutex::new(None);

/// The square lists `overlays_draw` replaces, kept here while the game draws them: a game
/// exception may jump over that hook, which holds nothing to drop meanwhile (Recompiler Design
/// section 15).
static SAVED_OVERLAYS: Mutex<Option<[SavedOverlay; 4]>> = Mutex::new(None);

fn enabled() -> bool {
    crate::state().simultaneous_enemies
}

/// The plans, emptied when the enemies' turn is not running or the battle has changed.
fn plans() -> std::sync::MutexGuard<'static, Plans> {
    let mut plans = PLANS.lock().unwrap();
    let grid = battle::GRID.get();
    if battle::ENEMY_TURN_RUNNING.get() == 0 || plans.grid != grid {
        plans.list.clear();
        plans.put_back.clear();
        plans.grid = grid;
        aim_ahead::clear();
    }
    plans
}

/// The queue places from `first` up to (not including) `end`, around the ring.
fn steps(first: u32, end: u32) -> impl Iterator<Item = u32> {
    let count = (end + ACTION_QUEUE_LENGTH - first) % ACTION_QUEUE_LENGTH;
    (0..count).map(move |k| (first + k) % ACTION_QUEUE_LENGTH)
}

/// Whether the queue step at `index` is still to come or is the current one.
pub(super) fn pending(character: Character, index: u32) -> bool {
    let index = index % ACTION_QUEUE_LENGTH;
    if character.action().get().is_some_and(|current| current == character.queued(index)) {
        return true;
    }
    let (read, write) = (character.queue_read().get(), character.queue_write().get());
    let ahead = (index + ACTION_QUEUE_LENGTH - read) % ACTION_QUEUE_LENGTH;
    ahead < (write + ACTION_QUEUE_LENGTH - read) % ACTION_QUEUE_LENGTH
}

impl Plan {
    fn character(&self) -> Character {
        self.unit.character()
    }
    /// All its steps are done (a death clears the queue, so a dead enemy's plan is over too).
    fn over(&self) -> bool {
        self.first == self.end || !pending(self.character(), self.end + ACTION_QUEUE_LENGTH - 1)
    }
    fn attack_over(&self) -> bool {
        self.attack.as_ref().is_none_or(|attack| !pending(self.character(), attack.end))
    }
    /// Its walk has come to its attack (the steps before the attack's first wait are done).
    fn at_attack(&self) -> bool {
        self.attack.as_ref().is_some_and(|attack| !pending(self.character(), attack.start + ACTION_QUEUE_LENGTH - 1))
    }
    /// At its attack, which is not over.
    fn at_attack_now(&self) -> bool {
        self.at_attack() && !self.attack_over()
    }
    /// Walking now: its walk under way and not stopped at its attack (after an attack in the
    /// middle of its walk, it walks on).
    fn moving(&self) -> bool {
        self.walk_started && self.walk_left() > 0 && !self.at_attack_now()
    }
    /// Its move range shows: while it walks up to its attack (the attack switches it off, as the
    /// game's own step 0x32 does).
    fn shows_range(&self) -> bool {
        self.moving() && !self.attack.as_ref().is_some_and(|attack| attack.started)
    }
    /// Its walk steps still to come, the current one included.
    fn walk_left(&self) -> usize {
        let character = self.character();
        steps(self.first, self.end).filter(|&index| pending(character, index) && character.queued(index).kind().get() == ACTION_WALK).count()
    }
    /// The squares it still crosses or stands on: its whole way before its walk starts, then
    /// from the square it is leaving to the last.
    fn way_left(&self) -> Way {
        Way::new(self.path_left(), self.side)
    }
    /// The part of its path still to walk, the square it is leaving first.
    fn path_left(&self) -> &[Square] {
        let steps = self.path.len() - 1;
        let left = match (self.walk_started, self.walk_left()) {
            (false, _) => steps,
            (true, 0) => 0,
            (true, _) if self.one_walk => steps,
            (true, left) => left.min(steps),
        };
        &self.path[steps - left..]
    }
    fn way(&self) -> Way {
        Way::new(&self.path, self.side)
    }
    fn last(&self) -> HashSet<Square> {
        body(self.path[self.path.len() - 1], self.side)
    }
    fn name(&self) -> String {
        self.unit.object().name_text()
    }
}

/// The squares a unit of `side` squares a side covers standing on `square` (its lowest corner).
fn body((x, y): Square, side: i32) -> HashSet<Square> {
    (0..side).flat_map(|dx| (0..side).map(move |dy| (x + dx, y + dy))).collect()
}

/// A one-square unit's diagonal step: the 2x2 block it crosses (its lowest corner) and whether
/// it goes along x = y.
type Diagonal = (Square, bool);

/// The half of a square that a bigger unit's body sweeps with a corner on a diagonal step: the
/// square, whether the line cutting it in two runs along x = y (as the step does), and whether
/// it is the half on the side of lower x.
type Half = (Square, bool, bool);

/// What a unit's body takes along a path.
struct Way {
    /// The squares it stands on at each square of the path.
    squares: HashSet<Square>,
    /// A bigger unit's diagonal steps: the halves of the two corner squares of the block it
    /// crosses that its body sweeps (the half towards the block's middle). A unit standing on
    /// such a square is in the way; another body sweeping the other half of it is not.
    halves: HashSet<Half>,
    /// A one-square unit's diagonal steps. It passes a unit standing on a corner, as the game's
    /// paths do; only two such steps crossing one block on its two diagonals meet, in the middle.
    diagonals: HashSet<Diagonal>,
}

impl Way {
    /// The way of a unit of `side` squares a side along `path`.
    fn new(path: &[Square], side: i32) -> Way {
        let mut way = Way { squares: HashSet::new(), halves: HashSet::new(), diagonals: HashSet::new() };
        for &square in path {
            way.squares.extend(body(square, side));
        }
        for step in path.windows(2) {
            let ((px, py), (x, y)) = (step[0], step[1]);
            if px == x || py == y {
                continue;
            }
            let (bx, by) = (px.min(x), py.min(y));
            let along = x - px == y - py;
            if side == 1 {
                way.diagonals.insert(((bx, by), along));
            } else if along {
                way.halves.insert(((bx + side, by), true, true));
                way.halves.insert(((bx, by + side), true, false));
            } else {
                way.halves.insert(((bx, by), false, false));
                way.halves.insert(((bx + side, by + side), false, true));
            }
        }
        way
    }

    /// Where two ways meet, if they do (" at" the squares, or where they cross diagonally).
    fn meets(&self, other: &Way) -> Option<String> {
        let mut shared: Vec<Square> = self.squares.intersection(&other.squares).copied().collect();
        let half_in = |halves: &HashSet<Half>, squares: &HashSet<Square>| halves.iter().map(|h| h.0).filter(|s| squares.contains(s)).collect::<Vec<_>>();
        shared.extend(half_in(&self.halves, &other.squares));
        shared.extend(half_in(&other.halves, &self.squares));
        // Two halves of one square overlap unless they are its two halves on the same line.
        shared.extend(self.halves.iter().filter(|a| other.halves.iter().any(|b| a.0 == b.0 && (a.1 != b.1 || a.2 == b.2))).map(|a| a.0));
        if !shared.is_empty() {
            shared.sort();
            shared.dedup();
            return Some(format!(" at {}", shared.iter().map(|(x, y)| format!("({x}, {y})")).collect::<Vec<_>>().join(" ")));
        }
        let crossing = self.diagonals.iter().find(|&&(block, along)| other.diagonals.contains(&(block, !along)));
        crossing.map(|((x, y), _)| format!(", crossing diagonally at ({x}, {y})"))
    }

    /// Every square it touches, the swept corner squares whole (for the attacks' squares).
    fn touched(&self) -> HashSet<Square> {
        self.squares.iter().copied().chain(self.halves.iter().map(|h| h.0)).collect()
    }
}

/// The squares on the straight line between the middles of two squares (every square it
/// touches).
fn line(from: Square, to: Square) -> Vec<Square> {
    let (dx, dy) = ((to.0 - from.0) as f32, (to.1 - from.1) as f32);
    let steps = (dx.abs().max(dy.abs()) * 4.0).ceil().max(1.0) as i32;
    (0..=steps)
        .map(|i| {
            let t = i as f32 / steps as f32;
            ((from.0 as f32 + 0.5 + dx * t).floor() as i32, (from.1 as f32 + 0.5 + dy * t).floor() as i32)
        })
        .collect()
}

/// The unit's size per side (its exposure is its square count: 1, 4 or 9).
pub(super) fn side(unit: Unit) -> i32 {
    match unit.exposed().get_checked().map_or(1, |size| size.get()) {
        4 => 2,
        9 => 3,
        _ => 1,
    }
}

/// Before `enemy_plan_commit`: where the plan's steps will start in the enemy's queue.
pub fn before_commit(unit: Unit) -> u32 {
    unit.character().queue_write().get()
}

/// After `enemy_plan_commit`: notes the plan, decides whether the turn must wait for it, and
/// puts the enemy on its last square.
pub fn committed(unit: Unit, first: u32) {
    if !enabled() {
        return;
    }
    let character = unit.character();
    let end = character.queue_write().get();
    let length = battle::PLAN_LENGTH.get().clamp(1, 32);
    let path: Vec<Square> = (0..length).map(battle::plan_square).collect();
    let side = side(unit);
    // Why the turn must wait for the plan: `barrier` for what planning it later would not
    // change, `outcome` for what its attack's hit may change (planned after the others, it
    // changes no plan).
    let mut barrier = None;
    let mut outcome = None;
    // An enemy that acts again is planned again at once, so its first plan must be over first,
    // but for the Incubus: its attack hits nothing when it plays (it throws a mine), and its
    // second plan's steps follow the first's in its queue (the commit appends them), planned
    // from the last square the first put it on.
    let incubus = unit.kind().get_checked().is_some_and(|kind| kind.get() == INCUBUS_KIND);
    if unit.acted().get() == 2 && !incubus {
        barrier = Some("it acts again".to_string());
    }
    let weapon = battle::PLAN_ATTACK.get();
    let mut attack = None;
    let mut attack_place = None;
    if let Some(weapon) = weapon {
        let step = battle::PLAN_ATTACK_STEP.get().clamp(0, length - 1);
        let find = |kind: u32| steps(first, end).find(|&index| character.queued(index).kind().get() == kind);
        if let (Some(start), Some(last)) = (find(ACTION_WAIT_BEFORE_ATTACK), find(ACTION_AWAIT_COUNTERS)) {
            let target = (battle::PLAN_TARGET_X.get(), battle::PLAN_TARGET_Y.get());
            let from = path[step as usize];
            let area: Vec<Square> = (0..battle::PLAN_AREA_COUNT.get().clamp(0, 1024)).map(battle::plan_area_square).collect();
            let kind = weapon.attack_kind().get().map(|kind| kind.get());
            let gun = kind.is_some_and(|kind| GUN_ATTACK_KINDS.contains(&kind));
            let throw = kind == Some(INCUBUS_ATTACK_KIND);
            // A mine throw needs only the thrower's squares: nothing is hit when it plays.
            let mut squares = body(from, side);
            let mut rolls = Vec::new();
            if !throw {
                squares.extend(area.iter().copied());
                squares.extend(line((from.0 + side / 2, from.1 + side / 2), target));
                let (hit_rolls, reason) = hit_outcome(unit, weapon, &area);
                rolls = hit_rolls;
                outcome = reason;
            }
            // An attack before the walk's end: its step that puts the enemy on the attack square.
            if step != length - 1 {
                let index = (start + ACTION_QUEUE_LENGTH - 1) % ACTION_QUEUE_LENGTH;
                if character.queued(index).kind().get() == ACTION_PLACE {
                    attack_place = Some(index);
                } else {
                    barrier = Some("it walks on after attacking".to_string());
                }
            }
            let (reach, attacker) = (Overlay::Reach.squares(), Overlay::Attacker.squares());
            attack = Some(Attack { start, end: last, target, from, squares, started: false, gun, throw, wound_up: false, rolls, reach, attacker, area });
        } else {
            barrier = Some("its attack steps are not where expected".to_string());
        }
    }
    let last = path[path.len() - 1];
    let mut plans = plans();
    // An enemy that ends on the squares of an earlier attack still to play would stand there on
    // the grid before it has walked in: in the hit area it would be hit (the hit takes whoever
    // stands on the grid then), on the line between it would stop the shot (the impact lists its
    // targets anew, along lines that end at the first unit but a hero's Time Bomb). It
    // stays on its first square until its queued steps move it, its walk waits for that attack
    // (`walk_wait`), and the turn waits for it.
    let ends = body(last, side);
    let ends_in_attack = plans
        .list
        .iter()
        .find(|other| other.unit != unit && !other.attack_over() && other.attack.as_ref().is_some_and(|attack| !attack.squares.is_disjoint(&ends)));
    if let Some(other) = ends_in_attack {
        outcome = Some(format!("it ends in the attack of plan {} {}", other.order, other.name()));
    }
    // A plan that would hold the turn only for its outcome is undone while other enemies are
    // still to plan: the enemy is planned again after them, so they need not wait for it.
    if let Some(why) = outcome.as_ref().filter(|_| barrier.is_none() && !plans.put_back.contains(&unit) && enemies_to_plan(&[unit]).0) {
        eprintln!("gorky17: enemy moves: {} would hold the turn ({why}), planned again after the others", unit.object().name_text());
        undo_commit(unit, first, path[0]);
        plans.put_back.push(unit);
        return;
    }
    let barrier = barrier.or(outcome);
    if ends_in_attack.is_some() {
        let first = path[0];
        if (unit.grid_x().get(), unit.grid_y().get()) != first {
            battle::unit_grid_move(unit, first.0, first.1, 0);
        }
    }
    // Put it on its last square now (an attack at the path's end already did), and an attack
    // before the walk's end puts it there too instead of on the attack square, where the next
    // plans see it. A barrier keeps the original's steps: what the turn waits for (a
    // counter-attack aimed at the enemy, say) finds it on the grid where it is drawn.
    if barrier.is_none() {
        if let Some(index) = attack_place {
            let place = character.queued(index);
            place.square_x().set(last.0);
            place.square_y().set(last.1);
        }
        if (unit.grid_x().get(), unit.grid_y().get()) != last {
            battle::unit_grid_move(unit, last.0, last.1, 0);
        }
    }
    let order = plans.next_order;
    plans.next_order += 1;
    let range = Overlay::MoveRange.squares();
    let plan = Plan { unit, order, path, side, first, end, walk_started: false, one_walk: false, range, clear_since: None, attack, barrier, waiting: None };
    eprintln!(
        "gorky17: enemy moves: plan {order} {}: {} steps to ({}, {}){}{}{}",
        plan.name(),
        plan.path.len() - 1,
        last.0,
        last.1,
        if side > 1 || plan.path.len() > 1 { format!(" by {}{}", if side > 1 { format!("{side}x{side} ") } else { String::new() }, plan.path.iter().map(|(x, y)| format!("({x}, {y})")).collect::<Vec<_>>().join(" ")) } else { String::new() },
        plan.attack.as_ref().map_or(String::new(), |a| format!(", attack at ({}, {}) over {} squares from ({}, {})", a.target.0, a.target.1, a.squares.len(), a.from.0, a.from.1)),
        plan.barrier.as_ref().map_or(String::new(), |why| format!("; the turn waits for it: {why}")),
    );
    plans.list.retain(|plan| plan.unit != unit || !plan.over());
    plans.list.push(plan);
}

/// The fighting kinds that act twice a turn (`enemy_turn_update` sets their `acted` to 2 after
/// the first action, 1 after the second).
const ACTS_TWICE_KINDS: [i32; 2] = [INCUBUS_KIND, 0xc];

/// The Incubus's fighting kind (`Unit::kind`).
const INCUBUS_KIND: i32 = 0xb;

/// Undoes a commit before any of it has played, as if the turn had not picked the enemy yet: its
/// queued steps dropped (the roll `attack_start` made is made again by the next commit), the
/// enemy back on the square it started from (the commit put it on its attack square), its
/// `acted` as before the pick, and no pause after it (`enemy_plan` sets one for a plan that
/// attacks).
fn undo_commit(unit: Unit, first: u32, start: Square) {
    unit.character().queue_write().set(first);
    if (unit.grid_x().get(), unit.grid_y().get()) != start {
        battle::unit_grid_move(unit, start.0, start.1, 0);
    }
    let twice = unit.kind().get_checked().is_some_and(|kind| ACTS_TWICE_KINDS.contains(&kind.get()));
    unit.acted().set(if twice && unit.acted().get() == 1 { 2 } else { 0 });
    battle::ENEMY_TURN_AFTER_ATTACK_WAIT.set(0);
}

/// What the attack's hit could change for the plans after it: the counter-attack rolls made
/// now for the heroes it hits, and why the turn must wait for it, if it must.
fn hit_outcome(attacker: Unit, weapon: Item, area: &[Square]) -> (Vec<(Unit, i32)>, Option<String>) {
    let mut rolls = Vec::new();
    let mut reason = None;
    let rolled = weapon.rolled_damage().get();
    let Some(grid) = battle::GRID.get() else { return (rolls, Some("no grid".into())) };
    let mut seen = HashSet::new();
    for &(x, y) in area {
        let Some(object) = grid.cell(x, y).and_then(|cell| cell.unit) else { continue };
        if !seen.insert(object) {
            continue;
        }
        let name = object.name_text();
        let Some(unit) = grid.cell(x, y).and_then(|cell| cell.battle_unit()) else { continue };
        if unit == attacker {
            reason.get_or_insert("it hits itself".to_string());
            continue;
        }
        if !object.is_hero() {
            reason.get_or_insert(format!("it hits {name}, not a hero"));
            continue;
        }
        if unit.away().get() != 0 || rolled < 0 {
            continue;
        }
        // The most one attack could take: the roll varied by up to 20% (a further impact's
        // variation), from behind (+4 for each of the double blows' two halves), on a frozen
        // target (×1.5); armour and defending left out.
        let frozen = if unit.frozen().get() > 0 { 1.5 } else { 1.0 };
        let most = ((rolled as f32 * 1.2 + 8.0) * frozen).ceil() as i32;
        let health = unit.character().health().get_checked().map_or(0, |h| h.get());
        if health <= most {
            reason.get_or_insert(format!("it may kill {name} ({health} health, up to {most})"));
        }
        let chance = unit.counter_attack().get_checked().map_or(0.0, |c| c.get());
        if chance > 0.0 && can_counter(unit) {
            let roll = crt::rand::original() % 1000;
            if roll <= (chance * 10.0) as i32 {
                reason.get_or_insert(format!("{name} may counter-attack (roll {roll})"));
            }
            rolls.push((unit, roll));
        }
    }
    (rolls, reason)
}

/// Item ids that never counter-attack, though held as weapons (`fighter_take_hit` leaves them
/// out before its roll).
const NO_COUNTER_ITEMS: [u32; 7] = [0x21, 0x22, 0x2d, 0x34, 0x37, 0x401, 0x407];

/// Whether `fighter_take_hit` would roll a counter-attack for the hero (its weapon in hand, not
/// one of `NO_COUNTER_ITEMS`, and able to attack: not frozen, tranquilized or attack-locked).
fn can_counter(unit: Unit) -> bool {
    let Some(weapon) = unit.hand().get() else { return false };
    weapon.weapon() != 0 && !NO_COUNTER_ITEMS.contains(&weapon.object().id().get()) && battle::unit_can_attack(unit)
}

/// Hook on `unit_busy`: in `enemy_turn_update`'s main phase, the acting enemy whose plan goes on
/// by itself is not busy, so the turn plans the next enemy.
pub fn busy(unit: Unit) -> Flow<bool> {
    if enabled() && IN_TURN_UPDATE.load(Ordering::Relaxed) && MORE_TO_APPEAR.load(Ordering::Relaxed) {
        let plans = plans();
        if let Some(plan) = plans.list.iter().find(|plan| plan.unit == unit && plan.one_walk && !plan.over()) {
            if plan.walk_started {
                eprintln!("gorky17: enemy moves: plan {} {} walks in by itself, the next enemy appears", plan.order, plan.name());
            }
            return Flow::Done(!plan.walk_started);
        }
        return Flow::RunOriginal;
    }
    if !enabled()
        || !IN_TURN_UPDATE.load(Ordering::Relaxed)
        || battle::ENEMY_MAIN_PHASE.get() == 0
        || battle::ACTING_ENEMY.get() != Some(unit)
        || battle::COUNTERS_DUE.get() != 0
    {
        return Flow::RunOriginal;
    }
    let plans = plans();
    // Its latest plan (the Incubus may have two).
    let Some(plan) = plans.list.iter().rev().find(|plan| plan.unit == unit && !plan.over()) else { return Flow::RunOriginal };
    let blocked = plans.list.iter().any(|other| other.barrier.is_some() && !other.over());
    if blocked {
        return Flow::RunOriginal;
    }
    eprintln!("gorky17: enemy moves: plan {} {} goes on by itself, the turn plans the next enemy", plan.order, plan.name());
    Flow::Done(false)
}

/// Hook on `enemy_turn_update`: marks its run (for `busy`) and forgets the plans that are over.
/// While plans still play and no enemy is left to plan, the main phase is kept open (the turn
/// would go on to its end, where a hit no longer rolls a counter-attack and a due one is never
/// handed over): only the hand-over of due counter-attacks runs.
pub fn turn_update() -> Flow<u32> {
    let result = if enabled() { turn_update_simultaneous() } else { battle::enemy_turn_update::original() };
    // Each turn's length, from its first update to its end (both ways, to compare them).
    let mut started = TURN_STARTED.lock().unwrap();
    let now = bridge::program::TICKS.get();
    let running = battle::ENEMY_TURN_RUNNING.get() != 0;
    match (*started, running) {
        (None, true) => *started = Some(now),
        (Some(start), false) => {
            eprintln!("gorky17: enemy moves: the enemies' turn took {} ticks", now.wrapping_sub(start));
            *started = None;
        }
        _ => {}
    }
    Flow::Done(result)
}

/// The tick at which the running enemies' turn started (its first update).
static TURN_STARTED: Mutex<Option<u32>> = Mutex::new(None);

fn turn_update_simultaneous() -> u32 {
    if blast_gap_running() || death_gap_running() {
        return 0;
    }
    let playing = {
        let mut plans = plans();
        plans.list.retain(|plan| !plan.over());
        !plans.list.is_empty()
    };
    let counters_due = battle::COUNTERS_DUE.get() != 0 && battle::COUNTER_REQUESTS.get() > 0;
    if playing && !counters_due && battle::ACTING_ENEMY.get().is_none() && main_phase_open() {
        let (any, own) = enemies_to_plan(&[]);
        if !any || own {
            if own && !HELD_FOR_OWN_COMMIT.swap(true, Ordering::Relaxed) {
                eprintln!("gorky17: enemy moves: an enemy with a commit of its own is to plan, the turn waits for the plans to be over");
            }
            battle::ENEMY_MAIN_PHASE.set(1);
            return 0;
        }
    }
    HELD_FOR_OWN_COMMIT.store(false, Ordering::Relaxed);
    let appearing: Vec<(Unit, u32)> = if battle::ENEMIES_APPEARING.get() != 0 && battle::ENEMY_EFFECT_PHASE.get() == 0 {
        to_appear().map(|unit| (unit, unit.character().queue_write().get())).collect()
    } else {
        Vec::new()
    };
    MORE_TO_APPEAR.store(!appearing.is_empty(), Ordering::Relaxed);
    let effect_wait = battle::ENEMY_TURN_EFFECT_WAIT.get();
    let hidden = hide_put_back();
    let mines = mines_due();
    IN_TURN_UPDATE.store(true, Ordering::Relaxed);
    let result = battle::enemy_turn_update::original();
    if !mines.is_empty() {
        stagger_explosions(&mines);
    }
    IN_TURN_UPDATE.store(false, Ordering::Relaxed);
    for (unit, acted) in hidden {
        if unit.acted().get() == 1 {
            unit.acted().set(acted);
        }
    }
    MORE_TO_APPEAR.store(false, Ordering::Relaxed);
    join_effects(effect_wait);
    for (unit, first) in appearing {
        if unit.appear_pending().get() == 0 {
            appeared(unit, first);
        }
    }
    result
}

/// Before `enemy_turn_update` in its main phase: while an enemy that was not put back is still to
/// plan, the put-back ones read as done (`acted` 1), so the turn picks the others first. Gives
/// each hidden enemy's `acted` to set back after the update.
fn hide_put_back() -> Vec<(Unit, i32)> {
    if !main_phase_open() {
        return Vec::new();
    }
    let put_back: Vec<Unit> = plans().put_back.iter().copied().filter(|unit| unit.away().get() == 0 && unit.acted().get() != 1).collect();
    if put_back.is_empty() || !enemies_to_plan(&put_back).0 {
        return Vec::new();
    }
    put_back
        .into_iter()
        .map(|unit| {
            let acted = unit.acted().get();
            unit.acted().set(1);
            (unit, acted)
        })
        .collect()
}

/// After `enemy_turn_update`: when it has just shown a unit's start- or end-of-turn effect
/// (poison, fire), a unit it killed falls on its own (the turn goes on once the effect's pause
/// is over, not after the death animation and fade), and while another unit of the same phase
/// has one due the pause is cut to a tick, so the phase's effects show together and only the
/// last one's pause is kept. After a death the next effect waits `DEATH_GAP` ticks
/// (`death_gap_running`).
fn join_effects(wait_before: i32) {
    let phase = battle::ENEMY_EFFECT_PHASE.get();
    let wait = battle::ENEMY_TURN_EFFECT_WAIT.get();
    if !(phase == 1 || phase == 2) || wait <= wait_before.max(1) {
        return;
    }
    let shown = battle::ACTING_ENEMY.get();
    let name = shown.map_or_else(String::new, |unit| unit.object().name_text());
    let killed = shown.is_some_and(|unit| unit.away().get() != 0);
    if killed {
        battle::ACTING_ENEMY.set(None);
    }
    if effects_due(phase) {
        battle::ENEMY_TURN_EFFECT_WAIT.set(1);
        if killed {
            *EFFECT_DEATH.lock().unwrap() = Some(bridge::program::TICKS.get());
            eprintln!("gorky17: enemy moves: effect on {name} killed it, the next one follows in {DEATH_GAP} ticks");
        } else {
            eprintln!("gorky17: enemy moves: effect on {name} shown, the next one follows at once");
        }
    } else if killed {
        eprintln!("gorky17: enemy moves: effect on {name} killed it, the turn goes on after the pause while it falls");
    }
}

/// The ticks between a unit's death by a start- or end-of-turn effect and the next unit's effect
/// (0.4 s): units of a kind die with the same sounds, which blur into one when played together.
const DEATH_GAP: u32 = 12;

/// The tick of the last death by an effect with another effect still to show.
static EFFECT_DEATH: Mutex<Option<u32>> = Mutex::new(None);

/// Before `enemy_turn_update`: true while the turn waits `DEATH_GAP` ticks after a death by an
/// effect (the update is not run meanwhile, so `--enemy-pauses` does not cut this wait).
fn death_gap_running() -> bool {
    let mut death = EFFECT_DEATH.lock().unwrap();
    let running = death.is_some_and(|tick| bridge::program::TICKS.get().wrapping_sub(tick) < DEATH_GAP);
    if !running {
        *death = None;
    }
    running
}

/// The Incubus's mines that explode when `enemy_turn_update` comes to them, while it goes
/// through the explosions at the turn's start (none otherwise).
fn mines_due() -> Vec<IncubusMine> {
    if battle::ENEMY_TURN_EXPLOSIONS.get() == 0 {
        return Vec::new();
    }
    bridge::world::objects(4096).filter_map(|object| object.as_incubus_mine()).filter(|mine| mine.due()).collect()
}

/// The ticks between two of the Incubus's mines exploding at the turn's start (0.3 s).
const BLAST_GAP: u32 = 9;

/// The Incubus's mines exploding at this turn's start: the tick of the last one's explosion and
/// the squares of all of them (the camera shows their middle).
struct Volley {
    last: u32,
    squares: Vec<Square>,
}

static VOLLEY: Mutex<Option<Volley>> = Mutex::new(None);

/// Before `enemy_turn_update`: true while the turn waits `BLAST_GAP` ticks before the next mine
/// of a volley explodes (the update is not run meanwhile). Forgets a volley that is over.
fn blast_gap_running() -> bool {
    let mut volley = VOLLEY.lock().unwrap();
    let Some(last) = volley.as_ref().map(|v| v.last) else { return false };
    if battle::ENEMY_TURN_EXPLOSIONS.get() != 2 || mines_due().is_empty() {
        *volley = None;
        return false;
    }
    bridge::program::TICKS.get().wrapping_sub(last) < BLAST_GAP
}

/// After `enemy_turn_update` (given the mines due before it): when it has just set off one of
/// the Incubus's mines (it would pause `EXPLOSION_PAUSE` ticks with the camera on it, then set
/// off the next), while others are due the pause is cleared and the next goes off `BLAST_GAP`
/// ticks later (`blast_gap_running`), so only the last pause is kept; the camera shows the
/// middle of their squares throughout.
fn stagger_explosions(mines: &[IncubusMine]) {
    let Some(exploded) = mines.iter().find(|mine| mine.deleted().get() != 0) else { return };
    let mut volley = VOLLEY.lock().unwrap();
    let now = bridge::program::TICKS.get();
    let volley_now = volley.get_or_insert_with(|| Volley { last: now, squares: mines.iter().map(|mine| (mine.square_x().get(), mine.square_y().get())).collect() });
    volley_now.last = now;
    let squares = &volley_now.squares;
    if squares.len() < 2 {
        *volley = None;
        return;
    }
    let n = squares.len() as i32;
    let (x, y) = squares.iter().fold((0, 0), |(x, y), &(sx, sy)| (x + sx, y + sy));
    battle::EXPLOSION_SQUARE_X.set((x + n / 2) / n);
    battle::EXPLOSION_SQUARE_Y.set((y + n / 2) / n);
    let (sx, sy) = (exploded.square_x().get(), exploded.square_y().get());
    if mines.iter().any(|mine| mine.due()) {
        battle::ENEMY_TURN_START_WAIT.set(0);
        eprintln!("gorky17: enemy moves: a mine of the Incubus explodes at ({sx}, {sy}), the next in {BLAST_GAP} ticks");
    } else {
        eprintln!("gorky17: enemy moves: the last of {} mines of the Incubus explodes at ({sx}, {sy}), the turn pauses after it", squares.len());
        *volley = None;
    }
}

/// Whether a unit of the effect phase (1: the enemies, 2: the heroes) still has an effect due
/// (poisoned or burning), as `enemy_turn_update` would pick it.
fn effects_due(phase: u32) -> bool {
    bridge::world::objects(4096).any(|object| {
        let Some(unit) = battle::Unit::of(object) else { return false };
        let character = unit.character();
        let side = if phase == 1 { object.shows_info() && object.is_enemy() } else { object.shows_info() && object.is_hero() };
        object.enabled().get() != 0
            && side
            && unit.effects_done().get() == 0
            && unit.away().get() == 0
            && (character.poisoned().get() > 0 || character.poisoned_too().get() > 0 || character.burning().get() > 0)
    })
}

/// The enemies (and heroes) still to appear this turn, as `enemy_turn_update` picks them.
fn to_appear() -> impl Iterator<Item = Unit> {
    bridge::world::objects(4096).filter_map(|object| {
        let unit = battle::Unit::of(object)?;
        let ready = object.enabled().get() != 0
            && object.shows_info()
            && (object.is_enemy() || object.is_hero())
            && unit.away().get() == 0
            && unit.appear_pending().get() != 0;
        ready.then_some(unit)
    })
}

/// After `enemy_turn_update` queued an enemy's walk in (it is on the grid at its target
/// already): notes it as a plan whose way is the straight line from where it stands.
fn appeared(unit: Unit, first: u32) {
    let side = side(unit);
    let target = (unit.grid_x().get(), unit.grid_y().get());
    let from = square_of(unit.character(), side).unwrap_or(target);
    let mut path: Vec<Square> = line(from, target);
    path.dedup();
    let end = unit.character().queue_write().get();
    let mut plans = plans();
    let order = plans.next_order;
    plans.next_order += 1;
    eprintln!("gorky17: enemy moves: plan {order} {}: appears from ({}, {}) to ({}, {})", unit.object().name_text(), from.0, from.1, target.0, target.1);
    let plan = Plan {
        unit,
        order,
        path,
        side,
        first,
        end,
        walk_started: false,
        one_walk: true,
        range: Vec::new(),
        clear_since: None,
        attack: None,
        barrier: None,
        waiting: None,
    };
    plans.list.push(plan);
}

/// The grid square a character of `side` squares stands on, from its place in the world (the
/// middle of the squares it covers; off the grid too).
fn square_of(character: Character, side: i32) -> Option<Square> {
    let (x, y) = super::unit_cards::body_place(character)?;
    let corner = |middle: f64| (middle - side as f64 / 2.0 + 0.5).floor() as i32;
    Some((corner(x), corner(y)))
}

/// Whether `enemy_turn_update` is in its main phase (no effect phase, no enemies appearing, no
/// pause at the turn's start).
fn main_phase_open() -> bool {
    battle::ENEMY_EFFECT_PHASE.get() == 0 && battle::ENEMIES_APPEARING.get() == 0 && battle::ENEMY_TURN_START_WAIT.get() <= 0
}

/// Whether an enemy other than `skip` is left to plan this turn (one `enemy_turn_update` would
/// list: in play, showing info, on the enemies' side, alive, its turn's action not done), and
/// whether one of them queues its plan with a commit of its own: the plans are not noted for
/// those, so they are planned only once the other plans are over, and the turn waits for them as
/// the original does.
fn enemies_to_plan(skip: &[Unit]) -> (bool, bool) {
    let (mut any, mut own) = (false, false);
    for object in bridge::world::objects(4096) {
        if object.enabled().get() == 0 || !object.shows_info() || !object.is_enemy() {
            continue;
        }
        let Some(unit) = battle::Unit::of(object).filter(|unit| unit.away().get() == 0 && unit.acted().get() != 1 && !skip.contains(unit)) else { continue };
        any = true;
        own |= unit.commits_own_way();
    }
    (any, own)
}

/// Hook on `unit_action_start`: holds back a plan's first walk step until its way is clear, and
/// its attack's first wait until it is the attack's turn.
pub fn action_start(unit: Unit) -> Flow<()> {
    if !enabled() {
        return Flow::RunOriginal;
    }
    let character = unit.character();
    let next = character.queue_read().get();
    if next == character.queue_write().get() {
        return Flow::RunOriginal;
    }
    let kind = character.queued(next).kind().get();
    if kind == ACTION_PLAY || kind == ACTION_WAIT {
        return aim_ahead::action_start(unit, next).unwrap_or(Flow::RunOriginal);
    }
    if kind != ACTION_WALK && kind != ACTION_WAIT_BEFORE_ATTACK {
        return Flow::RunOriginal;
    }
    let mut plans = plans();
    // The plan the step belongs to (the Incubus's second plan follows its first in its queue).
    let Some(at) = plans.list.iter().position(|plan| plan.unit == unit && !plan.over() && steps(plan.first, plan.end).any(|index| index == next)) else {
        return Flow::RunOriginal;
    };
    let wait = {
        let plan = &plans.list[at];
        let others = plans.list.iter().filter(|other| other.unit != unit && !other.over());
        if kind == ACTION_WALK && !plan.walk_started {
            Some(walk_wait(plan, others))
        } else if let Some(attack) = plan.attack.as_ref().filter(|a| kind == ACTION_WAIT_BEFORE_ATTACK && a.start == next && !a.started) {
            Some(attack_wait(plan, attack, others))
        } else {
            None
        }
    };
    let Some(mut wait) = wait else { return Flow::RunOriginal };
    let others_walking = plans.list.iter().any(|other| other.unit != unit && !other.over() && other.moving());
    let plan = &mut plans.list[at];
    if kind == ACTION_WALK && !plan.walk_started {
        // A walk starting while others walk waits a few ticks more, so they do not move in step.
        let now = bridge::program::TICKS.get();
        match wait {
            Some(_) => plan.clear_since = None,
            None if others_walking => {
                let since = *plan.clear_since.get_or_insert(now);
                if now.wrapping_sub(since) < stagger(plan.order) {
                    wait = Some(format!("a stagger of {} ticks", stagger(plan.order)));
                }
            }
            None => {}
        }
    }
    if let Some(why) = wait {
        // A gun attack held at its first wait: the enemy turns and aims while it waits.
        if let Some(attack) = plan.attack.as_mut().filter(|a| kind == ACTION_WAIT_BEFORE_ATTACK && a.start == next && a.gun && !a.wound_up) {
            attack.wound_up = true;
            if let Some(start) = aim_ahead::begin(unit, next, true) {
                attack.start = start;
                eprintln!("gorky17: enemy moves: plan {} {} aims ahead while it waits: {why}", plan.order, plan.name());
                plan.waiting = Some(why);
                drop(plans);
                return aim_ahead::action_start(unit, next).unwrap_or(Flow::RunOriginal);
            }
        }
        if plan.waiting.as_ref() != Some(&why) {
            eprintln!("gorky17: enemy moves: plan {} {} waits: {why}", plan.order, plan.name());
            plan.waiting = Some(why);
        }
        character.action().set(None);
        return Flow::Done(());
    }
    plan.waiting = None;
    if kind == ACTION_WALK {
        plan.walk_started = true;
        eprintln!("gorky17: enemy moves: plan {} {} walks", plan.order, plan.name());
    } else if plan.attack.is_some() {
        eprintln!("gorky17: enemy moves: plan {} {} attacks", plan.order, plan.name());
        let Some(attack) = plan.attack.as_mut() else { return Flow::RunOriginal };
        attack.started = true;
        // It winds up while its waits show its target (aim_ahead.rs).
        if !attack.wound_up {
            attack.wound_up = true;
            if let Some(start) = aim_ahead::begin(unit, next, false) {
                attack.start = start;
                drop(plans);
                return aim_ahead::action_start(unit, next).unwrap_or(Flow::RunOriginal);
            }
        }
    }
    Flow::RunOriginal
}

/// The most ticks a walk starting while others walk waits for its stagger.
const STAGGER_TICKS: u32 = 8;

/// A walk's stagger: 0 to `STAGGER_TICKS` ticks, the same for a plan every run (from its order,
/// not the game's random numbers, so a run plays the same again).
fn stagger(order: u32) -> u32 {
    (order.wrapping_mul(0x9e37_79b9) >> 16) % (STAGGER_TICKS + 1)
}

/// What a plan's walk waits for, if anything.
fn walk_wait<'a>(plan: &Plan, others: impl Iterator<Item = &'a Plan>) -> Option<String> {
    let way = plan.way();
    let touched = way.touched();
    let last = plan.last();
    for other in others {
        let earlier = other.order < plan.order;
        if earlier || other.walk_started {
            if let Some(at) = other.way_left().meets(&way) {
                return Some(format!("the way of plan {} {}{at}", other.order, other.name()));
            }
        }
        let Some(attack) = other.attack.as_ref().filter(|_| !other.attack_over()) else { continue };
        if attack.started && other.barrier.is_some() {
            return Some(format!("the attack of plan {} {}", other.order, other.name()));
        }
        if attack.started && !attack.squares.is_disjoint(&touched) {
            return Some(format!("the squares of the attack of plan {} {}", other.order, other.name()));
        }
        if earlier && !attack.squares.is_disjoint(&last) {
            return Some(format!("its last square is in the attack of plan {} {}", other.order, other.name()));
        }
    }
    None
}

/// What a plan's attack waits for, if anything.
fn attack_wait<'a>(plan: &Plan, attack: &Attack, others: impl Iterator<Item = &'a Plan>) -> Option<String> {
    for other in others {
        if plan.barrier.is_some() {
            return Some(format!("plan {} {} to be over (no one moves during this attack)", other.order, other.name()));
        }
        let throws = attack.throw || other.attack.as_ref().is_some_and(|a| a.throw);
        if other.order < plan.order && other.attack.is_some() && !other.attack_over() && !throws {
            return Some(format!("the attack of plan {} {}", other.order, other.name()));
        }
        // An enemy stopped at its own attack does not count: it waits for this one.
        if other.moving() && !other.way_left().touched().is_disjoint(&attack.squares) {
            return Some(format!("plan {} {} to walk past", other.order, other.name()));
        }
    }
    None
}

/// Hook on `fighter_take_hit`: notes the unit hit while the game's code runs (for `rand`).
pub fn take_hit(this: Unit, damage: i32, weapon: Option<Item>, attacker: Option<Unit>) -> Flow<u32> {
    if !enabled() {
        return Flow::RunOriginal;
    }
    let outer = HIT_UNIT.lock().unwrap().replace(this);
    let result = battle::fighter_take_hit::original(this, damage, weapon, attacker);
    *HIT_UNIT.lock().unwrap() = outer;
    Flow::Done(result)
}

/// Hook on `rand`: at the counter-attack roll, the roll made when the attack was committed.
pub fn rand() -> Flow<i32> {
    if bridge::caller() != battle::COUNTER_ROLL || !enabled() {
        return Flow::RunOriginal;
    }
    let Some(hit) = *HIT_UNIT.lock().unwrap() else { return Flow::RunOriginal };
    let plans = plans();
    let roll = plans
        .list
        .iter()
        .filter_map(|plan| plan.attack.as_ref().filter(|attack| attack.started))
        .find_map(|attack| attack.rolls.iter().find(|(unit, _)| *unit == hit).map(|&(_, roll)| roll));
    match roll {
        Some(roll) => {
            eprintln!("gorky17: enemy moves: counter-attack roll of {} decided ahead: {roll}", hit.object().name_text());
            Flow::Done(roll)
        }
        None => Flow::RunOriginal,
    }
}

/// The enemy whose attack plays now, if any.
pub fn attacking() -> Option<Unit> {
    if !enabled() {
        return None;
    }
    let plans = plans();
    attacks_under_way(&plans.list).next().map(|(plan, _)| plan.unit)
}

/// Whether the queue step at `index` of `unit` belongs to a plan whose attack still waits for its turn
/// (the enemy may aim meanwhile: aim_ahead.rs).
pub(super) fn attack_held(unit: Unit, index: u32) -> bool {
    plans().list.iter().any(|plan| plan.unit == unit && plan.attack.as_ref().is_some_and(|a| !a.started) && steps(plan.first, plan.end).any(|i| i == index))
}

/// The plans whose attack is under way (started, not over) and their attacks, the mine throws
/// last: the camera and the overlays show one attack, and a throw plays alongside the others.
fn attacks_under_way(list: &[Plan]) -> impl Iterator<Item = (&Plan, &Attack)> {
    let under_way = move |throw: bool| {
        list.iter().filter_map(move |plan| plan.attack.as_ref().filter(|a| a.started && a.throw == throw && !plan.attack_over()).map(|a| (plan, a)))
    };
    under_way(false).chain(under_way(true))
}

/// The middle of a unit of `side` squares standing on `square`, on the map.
pub(super) fn on_map((x, y): Square, side: i32) -> Option<(f64, f64)> {
    let half = side as f64 / 2.0;
    super::unit_cards::grid_on_map(x as f64 + half, y as f64 + half).map(|[x, y]| (x as f64, y as f64))
}

/// `enemy_turn_camera` showing the enemies together (group_camera.rs): those whose plans are not
/// over and the attack under way. False: the game's own camera.
fn group_camera() -> bool {
    let turn = *TURN_STARTED.lock().unwrap();
    let (enemies, attack) = {
        let plans = plans();
        let place = |plan: &Plan| plan.character().map_point().map(|(x, y)| (x as f64, y as f64));
        let mut enemies: Vec<(Unit, (f64, f64))> = Vec::new();
        // One that neither walks nor attacks only ends its turn.
        for plan in plans.list.iter().filter(|plan| !plan.over() && (plan.path.len() > 1 || plan.attack.is_some())) {
            // The first of its plans (the Incubus may have two).
            if enemies.iter().any(|enemy| enemy.0 == plan.unit) {
                continue;
            }
            let Some(at) = place(plan) else { continue };
            // Where it walks now: up to its attack, then to its last square.
            let to = plan.attack.as_ref().filter(|_| !plan.attack_over()).map_or(plan.path[plan.path.len() - 1], |attack| attack.from);
            let end = if plan.walk_left() > 0 && !plan.at_attack_now() { on_map(to, plan.side) } else { None };
            enemies.push((plan.unit, end.map_or(at, |end| super::group_camera::ahead(at, end))));
        }
        let attack = attacks_under_way(&plans.list).next().and_then(|(plan, attack)| Some((plan.unit, place(plan)?, on_map(attack.target, 1)?)));
        (enemies, attack)
    };
    super::group_camera::tick(turn, &enemies, attack)
}

/// Hook on `enemy_turn_camera`: while plans play, the enemies together (`group_camera`), or with
/// `--no-group-camera` the attack under way (attacker and target), else the first walking enemy;
/// otherwise the game's own camera.
pub fn camera() -> Flow<()> {
    if !enabled() {
        return Flow::RunOriginal;
    }
    if crate::state().group_camera {
        return if group_camera() { Flow::Done(()) } else { Flow::RunOriginal };
    }
    let focus = {
        let plans = plans();
        let attacking = attacks_under_way(&plans.list).next().map(|(plan, attack)| (plan.unit, Some(attack.target)));
        attacking.or_else(|| {
            plans.list.iter().filter(|plan| !plan.over() && plan.moving()).min_by_key(|plan| plan.order).map(|plan| (plan.unit, None))
        })
    };
    match focus {
        Some((unit, Some((x, y)))) => {
            bridge::camera::camera_ease_between(Some(unit), x, y);
            Flow::Done(())
        }
        Some((unit, None)) => {
            bridge::camera::camera_follow(Some(unit));
            Flow::Done(())
        }
        None => Flow::RunOriginal,
    }
}

/// Hook on `battle_overlays_draw`: while plans play, the move ranges of all the walking enemies
/// together, and the reach and area of the attack under way, from the lists each commit made
/// (the game has one list each, which the next plan overwrites, and an attack switches the move
/// range off), also after its waits while it winds up to its hit (the game switches them off
/// when its waits end). The game's lists and switches are put back after the draw.
pub fn overlays_draw(height: f32) -> Flow<()> {
    if !enabled() {
        return Flow::RunOriginal;
    }
    let (range, attack) = {
        let plans = plans();
        if plans.list.is_empty() {
            return Flow::RunOriginal;
        }
        // Only during its waits that show it (the game's switches) and its wind-up to the hit
        // after them (`winding_up`, ours): a hero's counter-attack after it has its own.
        let attack = attacks_under_way(&plans.list).find_map(|(plan, attack)| {
            let kind = plan.character().action().get().map_or(0, |action| action.kind().get());
            let waits = kind == ACTION_WAIT_BEFORE_ATTACK || kind == ACTION_WAIT_SHOWING_TARGET;
            let winding_up = !waits && aim_ahead::winding_up(plan.character());
            (waits || winding_up).then(|| (attack.reach.clone(), attack.attacker.clone(), attack.area.clone(), winding_up))
        });
        // The attack's squares go before the move ranges (the game draws the move range last,
        // over the others), so both show.
        let mut seen: HashSet<Square> = attack.iter().flat_map(|(reach, attacker, area, _)| reach.iter().chain(attacker).chain(area).copied()).collect();
        let range: Vec<Square> =
            plans.list.iter().filter(|plan| !plan.over() && plan.shows_range()).flat_map(|plan| plan.range.iter().copied()).filter(|&square| seen.insert(square)).collect();
        (range, attack)
    };
    let saved = [Overlay::MoveRange, Overlay::Reach, Overlay::Attacker, Overlay::Area].map(Overlay::save);
    let switches = [battle::SHOW_MOVE_RANGE, battle::SHOW_REACH, battle::SHOW_AREA];
    let shown = switches.map(|switch| switch.get());
    Overlay::MoveRange.set_squares(&range);
    battle::SHOW_MOVE_RANGE.set(u32::from(!range.is_empty()));
    if let Some((reach, attacker, area, winding_up)) = &attack {
        Overlay::Reach.set_squares(reach);
        Overlay::Attacker.set_squares(attacker);
        Overlay::Area.set_squares(area);
        if *winding_up {
            battle::SHOW_REACH.set(1);
            battle::SHOW_AREA.set(1);
        }
    }
    drop((range, attack));
    *SAVED_OVERLAYS.lock().unwrap() = Some(saved);
    battle::battle_overlays_draw::original(height);
    let saved = SAVED_OVERLAYS.lock().unwrap().take();
    for list in saved.iter().flatten() {
        list.restore();
    }
    for (switch, shown) in switches.into_iter().zip(shown) {
        switch.set(shown);
    }
    Flow::Done(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whether the ways of two units of `side` meet, both ways round.
    fn meet(a: &[Square], b: &[Square], side: i32) -> bool {
        let (a, b) = (Way::new(a, side), Way::new(b, side));
        let met = a.meets(&b).is_some();
        assert_eq!(met, b.meets(&a).is_some());
        met
    }

    #[test]
    fn a_diagonal_step_passes_a_unit_on_its_corner() {
        // One Pain God cuts from (11, 11) to (10, 10) while another ends on the corner (11, 10).
        assert!(!meet(&[(12, 12), (11, 11), (10, 10)], &[(12, 8), (12, 9), (11, 10)], 1));
    }

    #[test]
    fn crossing_diagonals_and_shared_squares_meet() {
        assert!(meet(&[(11, 11), (10, 10)], &[(10, 11), (11, 10)], 1));
        assert!(meet(&[(12, 9), (11, 8), (10, 8)], &[(12, 7), (11, 8)], 1));
        // The same diagonal one after the other is a shared square, not a crossing.
        assert!(!meet(&[(0, 0), (1, 1)], &[(5, 5), (6, 6)], 1));
    }

    #[test]
    fn a_big_unit_sweeps_its_diagonal_corners() {
        assert!(Way::new(&[(0, 0), (1, 1)], 2).touched().contains(&(2, 0)));
        // A unit standing on the corner square is in the way.
        assert!(meet(&[(0, 0), (1, 1)], &[(3, 0), (2, 0)], 2));
    }

    #[test]
    fn big_units_sweeping_two_halves_of_a_corner_pass() {
        // The hotel entrance's two Squeakers (2x2): both sweep a half of (2, 28), on either side
        // of the line through its corners (2, 28) and (3, 29).
        assert!(!meet(&[(4, 28), (3, 27), (2, 26)], &[(1, 29), (0, 28), (0, 27)], 2));
        // The same half, or halves cut on the two diagonals, overlap.
        assert!(Way::new(&[(0, 0), (1, 1)], 2).halves.contains(&((2, 0), true, true)));
        let same = Way { squares: HashSet::new(), halves: [((2, 0), true, true)].into(), diagonals: HashSet::new() };
        let crossing = Way { squares: HashSet::new(), halves: [((2, 0), false, false)].into(), diagonals: HashSet::new() };
        let other = Way { squares: HashSet::new(), halves: [((2, 0), true, false)].into(), diagonals: HashSet::new() };
        let way = Way::new(&[(0, 0), (1, 1)], 2);
        assert!(way.meets(&same).is_some());
        assert!(way.meets(&crossing).is_some());
        assert!(way.meets(&other).is_none());
    }
}

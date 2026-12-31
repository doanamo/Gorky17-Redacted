//! battle_replay: every battle recorded as a replay (its start, the heroes' actions, a snapshot of
//! the whole combat state at each turn boundary), and a replay played back: from the battle's
//! start, or from any turn's snapshot, to reproduce what happened in the enemies' turns
//! (Runtime/Testing.md, "Battle replays").
//!
//! - `format`: the lines of `replay.txt`; `snapshot`: the state at a turn boundary;
//! - `record`: writing a replay (the `record-battles` setting, on by default);
//! - `play`: `--replay DIR` with `--replay-from`, `--replay-to`, `--replay-then`,
//!   `--replay-resync` (Source/Verify/Repro/ReplayBattle.sh).
//!
//! **Turns** (this module's tracker, on the location's tick): the battle starts when
//! BATTLE_RUNNING is set (the point `start`); the heroes' turn N starts on the first tick of
//! the normal mode outside the enemies' turn with no unit busy; the enemies' turn N starts when
//! the end-of-turn mode moves on (`end_turn_mode_update`, no hero busy), before the heroes' end
//! of turn and the enemies' start. The battle is over with the victory or game over mode, or
//! when BATTLE_RUNNING is cleared.
//!
//! **Actions** are noted where the game carries them out, so mouse and keys are never recorded:
//! each hook below wraps the one game function an action ends in, and notes it only when the
//! game did it. Changes to the party's items (giving, the inventory screen, an item list pick)
//! are noted as their result before the next action (`record::items_changed`).

mod format;
mod play;
mod record;
mod snapshot;

use bridge::battle::{self, BattleMode, Unit, BATTLE_RUNNING, CURRENT_MODE, ENEMY_TURN_RUNNING, GRID};
use bridge::crt::RAND_SEED;
use bridge::heroes::{Hero, ACTIVE_HERO};
use bridge::items::Item;
use bridge::panel::{StatsPopup, LEVEL_UP_ROWS};
use bridge::world::{objects, WorldObject};
use bridge::{Flow, GameStr, Var};
use format::{Action, Point, Side};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};

/// The replay's start save: the game's `battle.sav` as the battle was entered, one archive.
pub const START_SAVE: &str = "start.sav";

/// True while playback turns a hero or plays a `select` (play.rs): its call is noted as the
/// player's.
static PLAYING: AtomicBool = AtomicBool::new(false);

/// What main.rs gives: the switches of recording and playback.
pub struct Config {
    /// The `record-battles` setting: record every battle.
    pub record: bool,
    /// Where new replays go (`--replays`; else `Replays/` beside the saves).
    pub folder: PathBuf,
    /// The `keep-replays` setting: how many of the newest replays are kept (0: all).
    pub keep: usize,
    /// `--replay DIR`: the replay to play back.
    pub replay: Option<PathBuf>,
    /// `--replay-from POINT`: start at this point's snapshot.
    pub from: Option<String>,
    /// `--replay-to POINT`: stop at this point.
    pub to: Option<String>,
    /// `--replay-then play`: hand the battle over when playback stops (else quit).
    pub then_play: bool,
    /// `--replay-resync`: restore every recorded snapshot as its point is reached.
    pub resync: bool,
}

static CONFIG: OnceLock<Config> = OnceLock::new();

/// Sets the switches (main.rs, once, before the game starts) and reads the replay to play back.
pub fn configure(config: Config) {
    if let Some(dir) = &config.replay {
        play::load(dir, &config);
    }
    CONFIG.set(config).ok();
}

fn config() -> Option<&'static Config> {
    CONFIG.get()
}

/// Whether battles are recorded: the setting, or a playback (which records its own run).
fn recording() -> bool {
    config().is_some_and(|c| c.record || c.replay.is_some())
}

/// Where the battle is, as the tracker last saw it.
#[derive(Clone, Copy)]
struct Tracker {
    in_battle: bool,
    over: bool,
    point: Point,
}

static TRACKER: Mutex<Tracker> = Mutex::new(Tracker { in_battle: false, over: false, point: Point::START });

/// The battle being entered: the last `change_location` to a battle folder, and whether it saved
/// the game first (`battle.sav`).
static ENTERING: Mutex<Option<(String, bool)>> = Mutex::new(None);

/// For a crash report (crash_report.rs): the battle and its replay folder, as far as they can be
/// read without waiting for a lock (the crash may have happened while one was held).
pub fn crash_context() -> String {
    let entering = ENTERING.try_lock().ok().and_then(|e| e.clone());
    let battle = match TRACKER.try_lock() {
        Ok(t) if t.in_battle => format!("in a battle, at turn {}{}", t.point, if t.over { " (over)" } else { "" }),
        Ok(_) => "not in a battle".into(),
        Err(_) => "unknown (its tracker was held)".into(),
    };
    let entering = entering.map_or_else(String::new, |(level, saved)| format!("battle being entered: {level} ({})\n", if saved { "saved first" } else { "not saved" }));
    let replay = record::crash_dir().map_or_else(|| "none (or its recorder was held)".into(), |d| d.display().to_string());
    format!("battle: {battle}\n{entering}replay being recorded: {replay}\n")
}

fn tracker() -> Tracker {
    *TRACKER.lock().unwrap()
}

/// Sets the tracker's point (a playback that restored another turn's state).
fn set_point(point: Point) {
    TRACKER.lock().unwrap().point = point;
}

/// True when a folder name of dat/ is a battle's (`NN__name`), as change_location tells them.
pub fn is_battle_folder(name: &[u8]) -> bool {
    name.len() > 5 && name[2] == b'_' && name[3] == b'_'
}

/// The level's objects that are whole (`has_class`): at a level change the list can hold one
/// being built or torn down, whose methods must not be called.
fn whole_objects() -> impl Iterator<Item = WorldObject> {
    objects(10_000).filter(|o| o.has_class())
}

/// The object a pointer read from a field names, when it is one of the level's whole objects.
/// Only then may its methods be called: a field the game never sets before first use (a
/// fighter's state attacker) holds whatever the memory held before, which can pass for a pointer
/// and even for an object, such as the address of a class's method table.
fn listed(object: WorldObject) -> Option<WorldObject> {
    whole_objects().find(|&o| o == object)
}

/// The fighters of the level.
fn units() -> impl Iterator<Item = Unit> {
    whole_objects().filter_map(Unit::of)
}

/// The fighters in the fight: in play, on the grid and not away (a battle can hold fighters out
/// of play whose busy countdown never runs down, such as BT's, `bt`, in the first battle).
fn fighting() -> impl Iterator<Item = Unit> {
    units().filter(|u| u.object().enabled().get() != 0 && u.away().get() == 0 && u.grid_x().get() >= 0)
}

/// No fighter acts (its busy countdown at 0).
fn all_idle() -> bool {
    fighting().all(|u| u.busy().get() <= 0)
}

/// No fighter acts at all: idle, and no current action (a unit turning on the spot to face
/// someone is not busy, but its angle still changes). Playback waits for this before an action,
/// as a player does, so that facings, which side and back hits depend on, have settled.
fn all_settled() -> bool {
    fighting().all(|u| u.busy().get() <= 0 && u.action().get().is_none())
}

/// The heroes in the party (as party.rs finds them: hero objects of the level's list with the
/// party flag clear; the game's own party list can hold a hero being built).
fn party() -> Vec<Hero> {
    crate::game::items::party::heroes().into_iter().filter(|&h| crate::game::items::party::flag(h) == 0).collect()
}

/// No hero of the party acts (what the end-of-turn mode waits for).
fn party_idle() -> bool {
    party().iter().all(|h| h.as_unit().busy().get() <= 0)
}

/// The game takes the player's input (`wait ready`, script_events.rs): in a battle its normal mode
/// in the heroes' turn with no unit acting, elsewhere where the Escape menu offers "save" (not
/// in a dialogue or cutscene).
pub fn takes_input() -> bool {
    if BATTLE_RUNNING.get() == 0 {
        return crate::game::menus::quick_save::can_save();
    }
    let t = tracker();
    t.in_battle && !t.over && t.point.side == Side::Heroes && ENEMY_TURN_RUNNING.get() == 0 && CURRENT_MODE.get() == Some(battle::NORMAL_MODE) && all_settled()
}

/// Hook on `change_location`: notes a battle being entered, and whether the game saves
/// `battle.sav` first (it does from a loaded location outside battle); the game's own code
/// always runs.
pub fn location_changing(name: Option<GameStr>, _a: u32, _b: u32) -> Flow<()> {
    let bytes = name.map(GameStr::to_bytes).unwrap_or_default();
    if is_battle_folder(&bytes) {
        let saves = bridge::program::CURRENT_LEVEL.get().is_some() && BATTLE_RUNNING.get() == 0;
        *ENTERING.lock().unwrap() = Some((String::from_utf8_lossy(&bytes).into_owned(), saves));
    }
    Flow::RunOriginal
}

/// The location's tick (from `debug_keys_update`'s hook): the turn tracker, then playback.
pub fn tick() {
    if config().is_none() {
        return;
    }
    let running = BATTLE_RUNNING.get() != 0 && GRID.get().is_some();
    let t = tracker();
    if !t.in_battle {
        play::tick_outside();
        if running {
            *TRACKER.lock().unwrap() = Tracker { in_battle: true, over: false, point: Point::START };
            let (level, saved) = ENTERING.lock().unwrap().take().unwrap_or_else(|| ("unknown".into(), false));
            if recording() {
                record::begin(&level, saved);
            }
            boundary(Point::START);
        }
        return;
    }
    if !running {
        over("left");
        *TRACKER.lock().unwrap() = Tracker { in_battle: false, over: false, point: Point::START };
        return;
    }
    let mode = CURRENT_MODE.get();
    if mode == Some(battle::VICTORY_MODE) {
        over("victory");
    } else if mode == Some(battle::GAME_OVER_MODE) {
        over("defeat");
    }
    if t.over {
        return;
    }
    if t.point.side != Side::Heroes && ENEMY_TURN_RUNNING.get() == 0 && mode == Some(battle::NORMAL_MODE) && all_idle() {
        let turn = if t.point.side == Side::Start { 1 } else { t.point.turn + 1 };
        boundary(Point { turn, side: Side::Heroes });
    }
    play::tick_battle(tracker().point);
}

/// The battle's end, once.
fn over(how: &str) {
    let mut t = TRACKER.lock().unwrap();
    if t.over || !t.in_battle {
        return;
    }
    t.over = true;
    drop(t);
    eprintln!("gorky17: replay: battle over ({how})");
    record::over(how);
    play::battle_over();
}

/// A turn boundary: playback first (it may compare, restore or stop), then the recorder's
/// snapshot of the state as it is then.
fn boundary(point: Point) {
    if point.side == Side::Heroes {
        crate::testing::script_events::turn_started();
    }
    set_point(point);
    rand_summary();
    // First: a restore selects its hero (the hook follows it) and may end this turn at once.
    if point.side == Side::Heroes {
        *SELECTED.lock().unwrap() = active_hero_name();
    }
    if play::at_boundary(point) {
        record::turn(tracker().point);
    }
}

/// The game's calls of rand since the last boundary, by caller (in order of addresses).
static RAND_CALLS: Mutex<Vec<(bridge::Caller, u32)>> = Mutex::new(Vec::new());

/// The cosmetic calls' own random numbers in a battle (`rand`): the C runtime's formula on a
/// seed of its own.
static COSMETIC_SEED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1);

/// The game's rand calls that only decide how things look and are made as often as time
/// passes, not as the battle goes: the animations' choices (made as animations end), the rockets'
/// smoke trails (which outlive the attack) and the flames' sprites (each frame they are drawn).
fn cosmetic(caller: bridge::Caller) -> bool {
    caller == bridge::characters::ANIMATION_PICK_RAND
        || caller == bridge::models::ANIMATION_SOUND_RAND
        || bridge::effects::SMOKE_TRAIL_RAND.contains(&caller)
        || bridge::effects::STREAM_DRAW_RAND.contains(&caller)
}

/// Hook on `rand` (before enemy_moves.rs's), in a battle: counts the call by its caller, and
/// when battles are recorded gives the cosmetic calls (`cosmetic`) numbers of their own. How
/// many of those there are depends on how long things take (the player's thinking time, a
/// replay's pace), which would otherwise move every later roll of the game's sequence: with
/// them apart the sequence advances only with the battle's own rolls, and a turn plays the same
/// from the same state and seed.
pub fn rand() -> Flow<i32> {
    if !TRACKER.lock().unwrap().in_battle {
        return Flow::RunOriginal;
    }
    let caller = bridge::caller();
    if recording() && cosmetic(caller) {
        let seed = COSMETIC_SEED.load(Relaxed).wrapping_mul(214_013).wrapping_add(2_531_011);
        COSMETIC_SEED.store(seed, Relaxed);
        return Flow::Done(((seed >> 16) & 0x7fff) as i32);
    }
    let mut calls = RAND_CALLS.lock().unwrap();
    match calls.iter_mut().find(|(c, _)| *c == caller) {
        Some((_, n)) => *n += 1,
        None => calls.push((caller, 1)),
    }
    Flow::RunOriginal
}

/// Notes the rand calls since the last boundary for reading (`  rand N: caller×count ...`): two
/// runs that part ways show where the random numbers were used differently.
fn rand_summary() {
    let mut calls = std::mem::take(&mut *RAND_CALLS.lock().unwrap());
    if calls.is_empty() || !recording() {
        return;
    }
    calls.sort();
    let total: u32 = calls.iter().map(|c| c.1).sum();
    let list: Vec<String> = calls.iter().map(|(c, n)| format!("{c:x}x{n}")).collect();
    record::info(&format!("rand {total}: {}", list.join(" ")));
}

/// The hero playback has selected by now: the active one at the heroes' turn's start and at each
/// action's start (playback selects the action's hero first), then each the game chose itself.
static SELECTED: Mutex<Option<String>> = Mutex::new(None);

/// Before an action the game carries out: the item changes noted, and its hero (the active one)
/// is the one playback has selected.
fn before_action() {
    record::items_changed();
    *SELECTED.lock().unwrap() = active_hero_name();
}

/// Hook on `set_active_hero`: a hero the game selects by itself, it selects again in playback;
/// the player's clicks on a hero or a portrait count only if the turn ends with one (`end_turn`).
pub fn select(hero: Hero) -> Flow<()> {
    let caller = bridge::caller();
    bridge::heroes::set_active_hero::original(hero);
    if caller != battle::HERO_CLICK_SELECT && caller != battle::PORTRAIT_CLICK_SELECT && !PLAYING.load(Relaxed) {
        *SELECTED.lock().unwrap() = active_hero_name();
    }
    Flow::Done(())
}

/// Notes an action the game just carried out, with the seed before it.
fn note(action: Action, seed: u32) {
    let t = tracker();
    if t.in_battle && !t.over {
        record::action(action, Some(seed));
    }
}

/// A hero's name, as replays name units (the object's name).
fn unit_name(unit: Unit) -> String {
    unit.object().name_text()
}

fn item_name(item: Item) -> String {
    item.object().name_text()
}

fn active_hero_name() -> Option<String> {
    ACTIVE_HERO.get().map(|h| unit_name(h.as_unit()))
}

/// Hook on `hero_walk_to`: a walk the game started; the camera goes to its end (walk_camera.rs).
pub fn walk(hero: Unit, x: i32, y: i32) -> Flow<bool> {
    let seed = RAND_SEED.get();
    before_action();
    let walked = battle::hero_walk_to::original(hero, x, y);
    if walked {
        note(Action::Walk { hero: unit_name(hero), x, y }, seed);
        crate::game::battle::walk_camera::walk(hero, x, y);
    }
    Flow::Done(walked)
}

/// Hook on `aim_mode_act`: an attack (a counter-attack in the enemies' turn) the game started;
/// it leaves the aim mode when it starts.
pub fn aim_act(mode: BattleMode, hero: Unit, x: i32, y: i32) -> Flow<()> {
    let seed = RAND_SEED.get();
    before_action();
    let weapon = mode.as_aim_mode().weapon().get();
    battle::aim_mode_act::original(mode, hero, x, y);
    if CURRENT_MODE.get() != Some(mode) {
        let (hero, weapon) = (unit_name(hero), weapon.map_or_else(|| "-".into(), item_name));
        let action = if ENEMY_TURN_RUNNING.get() != 0 { Action::Counter { hero, weapon, x, y } } else { Action::Attack { hero, weapon, x, y } };
        note(action, seed);
    }
    Flow::Done(())
}

/// Hook on `aim_mode_cancel`: in the enemies' turn the player declines the counter-attack the
/// game waits for (unless the mode is left because the counter-attack has started, `aim_act`).
pub fn aim_cancel(mode: BattleMode) -> Flow<()> {
    let declining = ENEMY_TURN_RUNNING.get() != 0 && bridge::caller() != battle::AIM_ACT_CANCEL;
    let hero = battle::COUNTER_HERO.get().filter(|_| declining);
    let seed = RAND_SEED.get();
    if hero.is_some() {
        before_action();
    }
    battle::aim_mode_cancel::original(mode);
    if let Some(hero) = hero {
        note(Action::Decline { hero: unit_name(hero) }, seed);
    }
    Flow::Done(())
}

/// Hook on `battle_use_healing_item`: an item the active hero used on the unit at (x, y).
pub fn use_item(grid: Var<Option<battle::BattleGrid>>, user_x: i32, user_y: i32, x: i32, y: i32, item: Item) -> Flow<u32> {
    let seed = RAND_SEED.get();
    before_action();
    let name = item_name(item);
    let used = battle::battle_use_healing_item::original(grid, user_x, user_y, x, y, item);
    if used != 0
        && let Some(hero) = active_hero_name()
    {
        note(Action::Use { hero, item: name, x, y }, seed);
    }
    Flow::Done(used)
}

/// Hook on `battle_push`: the active hero pushed the unit at (x, y).
pub fn push(grid: Var<Option<battle::BattleGrid>>, from_x: i32, from_y: i32, x: i32, y: i32) -> Flow<u32> {
    let seed = RAND_SEED.get();
    before_action();
    let pushed = battle::battle_push::original(grid, from_x, from_y, x, y);
    if pushed != 0
        && let Some(hero) = active_hero_name()
    {
        note(Action::Push { hero, x, y }, seed);
    }
    Flow::Done(pushed)
}

/// Hook on `fighter_face`: a hero turned by the player (the facing mode); the enemies' turns are
/// their plans'.
pub fn face(unit: Unit, x: i32, y: i32, at_once: u32) -> Flow<()> {
    let seed = RAND_SEED.get();
    // The game turns heroes by itself too (at the enemies' turn start): only the facing mode's
    // call is the player's, or playback's.
    let hero = unit.object().is_hero() && (bridge::caller() == battle::FACING_MODE_FACE || PLAYING.load(Relaxed));
    if hero {
        before_action();
    }
    crate::game::battle::turn_speed::face(unit, x, y, at_once);
    if hero {
        note(Action::Face { hero: unit_name(unit), x, y }, seed);
    }
    Flow::Done(())
}

/// Hook on `defend_button`: the active hero defends. (A replace hook, not an entry one: an
/// entry hook runs before the function with its registers as they are, so it must not call
/// game code, which the notes here do.)
pub fn defend() -> Flow<()> {
    let seed = RAND_SEED.get();
    before_action();
    let hero = active_hero_name();
    bridge::panel::defend_button::original();
    if let Some(hero) = hero {
        note(Action::Defend { hero }, seed);
    }
    Flow::Done(())
}

/// Hook on `end_turn_mode_enter`: the heroes' turn ends. (A replace hook: see `defend`; the
/// mode is in ecx, which game code called from an entry hook would change.)
pub fn end_turn(mode: BattleMode) -> Flow<()> {
    let seed = RAND_SEED.get();
    record::items_changed();
    // The player's own choice of the active hero (a click that led to no action), which the
    // enemies' turn starts with.
    let active = active_hero_name();
    if active.is_some() && active != *SELECTED.lock().unwrap() {
        note(Action::Select { hero: active.unwrap_or_default() }, seed);
    }
    battle::end_turn_mode_enter::original(mode);
    note(Action::End, seed);
    Flow::Done(())
}

/// The points the level-up screen puts into each of its rows.
fn level_up_points(popup: StatsPopup) -> [i32; 6] {
    let mut points = [0; 6];
    for (p, row) in points.iter_mut().zip(LEVEL_UP_ROWS) {
        *p = popup.row_points(row).get();
    }
    points
}

/// Hook on `level_up_accept`: the level-up screen's Accept, with the points the player put in
/// (the screen's hero is the active one).
pub fn level_up_accept(popup: StatsPopup) -> Flow<()> {
    let seed = RAND_SEED.get();
    before_action();
    let hero = popup.hero().get().map(|h| unit_name(h.as_unit()));
    let points = level_up_points(popup);
    bridge::panel::level_up_accept::original(popup);
    if let Some(hero) = hero {
        note(Action::LevelUp { hero, points }, seed);
    }
    Flow::Done(())
}

/// Hook on `end_turn_mode_update`: when it moves on (no hero busy), the enemies' turn begins.
pub fn end_turn_update(_mode: BattleMode) -> Flow<u32> {
    let t = tracker();
    if t.in_battle && !t.over && t.point.side == Side::Heroes && party_idle() {
        record::items_changed();
        boundary(Point { turn: t.point.turn, side: Side::Enemies });
    }
    Flow::RunOriginal
}

/// After `enemy_plan_commit` (hooks.rs): the plan for reading (the planner's globals still hold
/// it).
pub fn enemy_committed(unit: Unit) {
    let t = tracker();
    if !t.in_battle || t.over || !recording() {
        return;
    }
    let length = battle::PLAN_LENGTH.get();
    let (x, y) = if length > 0 { battle::plan_square(length - 1) } else { (unit.grid_x().get(), unit.grid_y().get()) };
    let attack = battle::PLAN_ATTACK.get().map(|w| format!(" attack {} {} with {}", battle::PLAN_TARGET_X.get(), battle::PLAN_TARGET_Y.get(), format::word(&item_name(w)))).unwrap_or_default();
    record::info(&format!("plan {} to {x} {y}{attack} score {}", format::word(&unit_name(unit)), battle::PLAN_SCORE.get()));
}

/// Around `fighter_take_hit` (hooks.rs): a hit for reading, with the health it left.
pub fn hit(target: Unit, damage: i32, attacker: Option<Unit>, health_before: Option<i32>) {
    let t = tracker();
    if !t.in_battle || t.over || !recording() {
        return;
    }
    let health = target.character().health().get().map(|h| h.get());
    let by = attacker.map_or_else(|| "-".into(), |a| format::word(&unit_name(a)));
    record::info(&format!("hit {} {damage} by {by} health {} -> {}", format::word(&unit_name(target)), health_before.map_or("-".into(), |h| h.to_string()), health.map_or("-".into(), |h| h.to_string())));
}

/// The health a unit has now (before a hit, for `hit`).
pub fn health(unit: Unit) -> Option<i32> {
    unit.character().health().get().map(|h| h.get())
}

/// Hook on the main menu's update (with console.rs' `--level`): a playback loads its start.
pub fn menu() -> Flow<()> {
    play::menu()
}

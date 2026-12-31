//! play.rs: plays a replay back (`--replay DIR`; Source/Verify/Repro/ReplayBattle.sh).
//!
//! 1. **The start:** a replay entered from a save copies `start.sav` into the run's saves as
//!    `replay.sav`, loads it from the main menu and, once its location is up, enters the battle
//!    with `change_location`, as the game did; one begun as a new game is started with
//!    `--level` (the script passes it). At the battle's start the recorded seed is set.
//! 2. **`--replay-from POINT`:** at the fresh battle's first heroes' turn the point's snapshot
//!    is restored (snapshot.rs) and read back; for an enemies' point the heroes' turn is then
//!    ended the game's way (`end_turn_button`), so the enemies' turn starts as it did; nothing
//!    of that heroes' turn is played again (its item lines would undo the snapshot's).
//! 3. **Actions:** each recorded action is carried out by the game function it ended in, once
//!    the game is ready for it (the heroes' turn idle in the normal mode; a counter-attack when
//!    the game has entered the aim mode for it), with the recorded seed set first. Item lines
//!    are noted just before the action that follows them, and are applied once the game is ready
//!    for that action. No mouse or key input is made. A counter-attack the game waits for that
//!    the replay holds no line for is declined, so the enemies' turn goes on.
//! 4. **Checking:** at each turn boundary the live state is compared with the recorded snapshot
//!    (`replay: turn P: N differences` and each one), then the recorded seed is set (with
//!    `--replay-resync` the whole snapshot is restored).
//! 5. **The end:** at `--replay-to POINT`, when an action fails, or when every action has been
//!    played and the units are idle, the run quits (code 0, or 3 when an action failed), or
//!    with `--replay-then play` hands the battle over.

use super::format::{self, Action, Line, Point, PointArg, Side};
use super::snapshot::{self, Snapshot};
use bridge::battle::{self, Unit, AIM_MODE, COUNTER_HERO, CURRENT_MODE, DISTRACTOR_COUNT, ENEMY_TURN_RUNNING, GRID, NORMAL_MODE};
use bridge::crt::RAND_SEED;
use bridge::heroes::{hero_update_held, set_active_hero, ACTIVE_HERO};
use bridge::items::{set_item_owner, Item};
use bridge::panel::{level_up_accept, level_up_add_point, level_up_take_point, stats_popup_close, LEVEL_UP_ACCEPT_SOUND, LEVEL_UP_ROWS, STATS_OPEN_STATE, STATS_POPUP};
use bridge::sound::{sound_slot_play, INTERFACE_SOUND_PLACE};
use bridge::world::WorldObject;
use bridge::{with_game_str, Flow};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// How far playback is.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Stage {
    /// At the main menu: the start is still to be loaded.
    Menu,
    /// The start save loading; entering the battle after a few ticks of its location.
    Loading(u32),
    /// Waiting for the battle to start.
    Entering,
    /// In the battle.
    Battle,
    /// Playback has stopped (the battle handed over).
    Stopped,
}

struct Player {
    dir: PathBuf,
    lines: Vec<Line>,
    level: String,
    from: Option<Point>,
    to: Option<Point>,
    then_play: bool,
    resync: bool,
    stage: Stage,
    /// The next line to play.
    next: usize,
    /// --replay-from: done.
    restored: bool,
    /// Ticks to wait before the next action (the game takes its effect in).
    wait: u32,
    /// Turn boundaries compared, and how many differed.
    compared: u32,
    differing: u32,
}

static PLAYER: Mutex<Option<Player>> = Mutex::new(None);

/// Takes the player out while it works (it calls game code, which may come back here).
fn take() -> Option<Player> {
    PLAYER.lock().unwrap().take()
}

fn put(player: Player) {
    *PLAYER.lock().unwrap() = Some(player);
}

/// A problem that stops the run before the game starts.
fn fail(text: &str) -> ! {
    eprintln!("gorky17: replay: {text}");
    std::process::exit(1)
}

/// Reads the replay (main.rs, before the game starts).
pub fn load(dir: &Path, config: &super::Config) {
    let text = std::fs::read_to_string(dir.join("replay.txt")).unwrap_or_else(|e| fail(&format!("{}: {e}", dir.join("replay.txt").display())));
    let (lines, problems) = format::parse(&text);
    for p in &problems {
        eprintln!("gorky17: replay: replay.txt {p}");
    }
    let points: Vec<Point> = lines.iter().filter_map(|l| if let Line::Turn { point, .. } = l { Some(*point) } else { None }).collect();
    let point = |arg: &Option<String>, what: &str| {
        arg.as_ref().map(|a| PointArg::parse(a).and_then(|p| p.resolve(&points)).unwrap_or_else(|| fail(&format!("{what} {a:?}: no such point in the replay (it has {})", points.iter().map(|p| p.to_string()).collect::<Vec<_>>().join(", ")))))
    };
    let (from, to) = (point(&config.from, "--replay-from").filter(|p| *p != Point::START), point(&config.to, "--replay-to"));
    let level = format::header(&lines, "level").map(|l| format::words(l).concat()).unwrap_or_else(|| fail("replay.txt names no level"));
    let from_save = format::header(&lines, "entered") == Some("save");
    if from_save && save_file::find(&dir, "start").is_none() {
        fail("the replay was entered from a save, but start.sav is missing");
    }
    eprintln!(
        "gorky17: replay: playing {} ({level}, {} points){}{}",
        dir.display(),
        points.len(),
        from.map(|p| format!(" from {p}")).unwrap_or_default(),
        to.map(|p| format!(" to {p}")).unwrap_or_default()
    );
    *PLAYER.lock().unwrap() = Some(Player {
        dir: dir.to_path_buf(),
        lines,
        level,
        from,
        to,
        then_play: config.then_play,
        resync: config.resync,
        stage: if from_save { Stage::Menu } else { Stage::Entering },
        next: 0,
        restored: false,
        wait: 0,
        compared: 0,
        differing: 0,
    });
}

/// From the main menu's update: loads the start save (once).
pub fn menu() -> Flow<()> {
    let Some(mut p) = take() else { return Flow::RunOriginal };
    if p.stage != Stage::Menu {
        put(p);
        return Flow::RunOriginal;
    }
    // The start save as the save `replay`, one archive (a replay recorded before saves were
    // archives has the game's loose start.sav and start.sav.dat): what was `replay` goes first.
    let saves = crate::state().files.saves_folder().to_path_buf();
    while let Some(old) = save_file::find(&saves, "replay") {
        if let Err(e) = old.files().iter().try_for_each(std::fs::remove_file) {
            fail(&format!("cannot delete {}: {e}", old.path().display()));
        }
    }
    let copied = save_file::find(&p.dir, "start").map(|start| start.load().and_then(|archive| archive.write(&saves.join("replay.sav"), std::time::SystemTime::now())));
    if let Some(Err(e)) = copied {
        fail(&format!("cannot copy the start save into {}: {e}", saves.display()));
    }
    p.stage = Stage::Loading(0);
    put(p);
    crate::game::menus::continue_game::load_save("replay", true);
    Flow::Done(())
}

/// The location's tick outside battle: enters the battle once the start's location is up.
pub fn tick_outside() {
    let Some(mut p) = take() else { return };
    if let Stage::Loading(ticks) = p.stage
        && bridge::program::CURRENT_LEVEL.get().is_some()
    {
        // A few ticks of the loaded location first, as a player would arrive.
        if ticks < 3 {
            p.stage = Stage::Loading(ticks + 1);
        } else {
            p.stage = Stage::Entering;
            let level = p.level.clone();
            put(p);
            eprintln!("gorky17: replay: entering {level}");
            with_game_str(level.as_bytes(), |name| bridge::location::change_location(Some(name), 0, 0));
            return;
        }
    }
    put(p);
}

/// The index of the line after point's turn line.
fn after_turn(lines: &[Line], point: Point) -> Option<usize> {
    lines.iter().position(|l| matches!(l, Line::Turn { point: p, .. } if *p == point)).map(|i| i + 1)
}

fn read_snapshot(dir: &Path, point: Point) -> Option<Snapshot> {
    snapshot::read(dir, point)
}

/// A turn boundary (mod.rs, before the recorder's snapshot); false when the recorder should
/// skip it (the heroes' turn a restored enemies' point passes through).
pub fn at_boundary(point: Point) -> bool {
    let Some(mut p) = take() else { return true };
    if p.stage == Stage::Entering {
        p.stage = Stage::Battle;
    }
    if p.stage != Stage::Battle {
        put(p);
        return true;
    }
    if let (Some(from), false, Side::Heroes) = (p.from, p.restored, point.side) {
        p.restored = true;
        restore_point(&mut p, from);
        let enemies = from.side == Side::Enemies;
        if enemies {
            super::set_point(Point { turn: from.turn, side: Side::Heroes });
            // Wait at the enemies' turn line: the heroes' turn's actions and item lines are in
            // the snapshot already (an item line played now would undo a later hand change).
            p.next = after_turn(&p.lines, from).map_or(p.lines.len(), |i| i - 1);
            // Its heroes' turn had ended with "end": the end-of-turn mode moves on next tick.
            put(p);
            battle::end_turn_button();
            return false;
        }
        super::set_point(from);
        p.next = after_turn(&p.lines, from).unwrap_or(p.lines.len());
        stop_if_reached(&mut p, from);
        put(p);
        return true;
    }
    if p.from.is_some() && !p.restored {
        // Before the restore: nothing to compare (the fresh battle's own start).
        put(p);
        return true;
    }
    match read_snapshot(&p.dir, point) {
        Some(recorded) => {
            if point == Point::START {
                // The seed the battle began with (what came before differs: the start save's own
                // history); every later seed must then follow by itself. So too the Decoys'
                // Distractors made before, in the recording program's run: they number the
                // next one's name.
                RAND_SEED.set(recorded.seed());
                if let Some(count) = recorded.distractors() {
                    DISTRACTOR_COUNT.set(count);
                }
            }
            let differences = snapshot::differences(&recorded, &snapshot::capture(point));
            p.compared += 1;
            if differences.is_empty() {
                eprintln!("gorky17: replay: turn {point}: as recorded");
            } else {
                p.differing += 1;
                eprintln!("gorky17: replay: turn {point}: {} differences", differences.len());
                for d in differences.iter().take(40) {
                    eprintln!("gorky17: replay:   {d}");
                }
            }
            if p.resync && !differences.is_empty() {
                for problem in snapshot::restore(&recorded) {
                    eprintln!("gorky17: replay: resync {point}: {problem}");
                }
            } else {
                RAND_SEED.set(recorded.seed());
            }
        }
        None => eprintln!("gorky17: replay: turn {point}: not in the recording"),
    }
    match after_turn(&p.lines, point) {
        Some(next) => p.next = next,
        None => p.next = p.lines.len(),
    }
    stop_if_reached(&mut p, point);
    put(p);
    true
}

/// Restores the snapshot of `point` and reads it back.
fn restore_point(p: &mut Player, point: Point) {
    let Some(recorded) = read_snapshot(&p.dir, point) else {
        eprintln!("gorky17: replay: no snapshot {}", point.file());
        return finish(p, 3);
    };
    let problems = snapshot::restore(&recorded);
    for problem in &problems {
        eprintln!("gorky17: replay: restore {point}: {problem}");
    }
    let differences = snapshot::differences(&recorded, &snapshot::capture(point));
    if differences.is_empty() {
        eprintln!("gorky17: replay: restored turn {point}: ok");
    } else {
        eprintln!("gorky17: replay: restored turn {point}: {} differences remain", differences.len());
        for d in differences.iter().take(40) {
            eprintln!("gorky17: replay:   {d}");
        }
    }
}

/// Stops at `--replay-to`.
fn stop_if_reached(p: &mut Player, point: Point) {
    if p.to == Some(point) {
        eprintln!("gorky17: replay: reached {point}");
        finish(p, 0);
    }
}

/// Playback ends: quits with `code`, or hands the battle over (`--replay-then play`).
fn finish(p: &mut Player, code: i32) {
    eprintln!("gorky17: replay: {} turn boundaries compared, {} differed", p.compared, p.differing);
    if !p.then_play {
        if let Some(dir) = super::record::current_dir() {
            eprintln!("gorky17: replay: this run's replay: {}", dir.display());
        }
        eprintln!("gorky17: replay: quitting (code {code})");
        std::process::exit(code);
    }
    eprintln!("gorky17: replay: the battle is yours");
    p.stage = Stage::Stopped;
}

/// The battle ended (victory, defeat or left).
pub fn battle_over() {
    let Some(mut p) = take() else { return };
    if p.stage == Stage::Battle {
        eprintln!("gorky17: replay: the battle is over");
        finish(&mut p, 0);
    }
    put(p);
}

fn object_named(name: &str) -> Option<WorldObject> {
    super::whole_objects().find(|o| o.name().is_some_and(|n| n.to_string_lossy() == name))
}

fn item_named(name: &str) -> Option<Item> {
    object_named(name).and_then(WorldObject::as_item)
}

fn hero_named(name: &str) -> Option<Unit> {
    object_named(name).filter(|o| o.is_hero()).and_then(Unit::of)
}

/// The first line from `next` on that is no item line; none at the replay's end.
fn following_line(lines: &[Line], next: usize) -> Option<&Line> {
    lines[next.min(lines.len())..].iter().find(|l| !matches!(l, Line::Act { action, .. } if action.is_item_change()))
}

/// The action the item lines from `next` on were noted before (the line at `next` itself when it
/// is no item line); none before a turn line, the battle's end or the replay's.
fn following_action(lines: &[Line], next: usize) -> Option<&Action> {
    if let Some(Line::Act { action, .. }) = following_line(lines, next) { Some(action) } else { None }
}

/// The hero whose counter-attack the game waits for: the aim mode is on in the enemies' turn.
fn counter_waiting() -> Option<String> {
    let waiting = ENEMY_TURN_RUNNING.get() != 0 && CURRENT_MODE.get() == Some(AIM_MODE);
    COUNTER_HERO.get().filter(|_| waiting).map(super::unit_name)
}

/// The location's tick in a battle: the next action, when the game is ready for it.
pub fn tick_battle(point: Point) {
    let Some(mut p) = take() else { return };
    if p.stage != Stage::Battle || (p.from.is_some() && !p.restored) {
        put(p);
        return;
    }
    if p.wait > 0 {
        p.wait -= 1;
        put(p);
        return;
    }
    // A level-up with no line of its own (a replay recorded before they were noted): accepted
    // with no points spent, so the playback goes on; the next boundary shows the stats.
    let following = following_action(&p.lines, p.next).cloned();
    if level_up_waiting() && !matches!(following, Some(Action::LevelUp { .. })) {
        put(p);
        eprintln!("gorky17: replay: a level-up the replay holds no line for: accepted with no points spent");
        accept_level_up();
        return;
    }
    // A counter-attack with no line of its own: declined in a replay recorded before that was
    // noted, or one the recorded battle did not have. The game waits for the player there, so it
    // is declined, and the next boundary shows any difference; where the recording stops, the
    // playback is done.
    if let Some(hero) = counter_waiting()
        && !matches!(&following, Some(Action::Counter { hero: h, .. } | Action::Decline { hero: h }) if *h == hero)
    {
        if following_line(&p.lines, p.next).is_none_or(|l| matches!(l, Line::Over(how) if how == "left")) {
            eprintln!("gorky17: replay: every action played (the recording stops at a counter-attack of {hero})");
            finish(&mut p, 0);
            put(p);
        } else {
            put(p);
            eprintln!("gorky17: replay: a counter-attack of {hero} the replay holds no line for: declined");
            battle::aim_mode_cancel(AIM_MODE);
        }
        return;
    }
    let Some(line) = p.lines.get(p.next).cloned() else {
        // Every action played: stop once the units are idle.
        if super::all_settled() && CURRENT_MODE.get() == Some(NORMAL_MODE) {
            eprintln!("gorky17: replay: every action played");
            finish(&mut p, 0);
        }
        put(p);
        return;
    };
    let Line::Act { action, seed } = line else {
        // A turn line: its boundary comes by itself; the end line: the battle ends by itself,
        // unless the player left it (a save loaded, a new game, the console's `level`), which
        // no action brings back: once the game waits for the player, the playback is done.
        if matches!(&line, Line::Over(how) if how == "left") && super::takes_input() {
            eprintln!("gorky17: replay: every action played (the recorded battle was left here, by no action of its own)");
            finish(&mut p, 0);
        }
        put(p);
        return;
    };
    let heroes_ready = point.side == Side::Heroes && ENEMY_TURN_RUNNING.get() == 0 && CURRENT_MODE.get() == Some(NORMAL_MODE) && super::all_settled();
    // An item line is ready with the action it was noted before. Waiting for idle units instead
    // would never end in the enemies' turn (the attacker stays busy until a counter-attack and
    // its level-up are over), and would end too early in an attack that starts with the camera's
    // close-up (its attacker not busy yet): the shot would then take its round from the count
    // just written.
    let ready = match &following {
        Some(Action::Counter { .. } | Action::Decline { .. }) => counter_waiting().is_some(),
        Some(Action::LevelUp { .. }) => level_up_waiting(),
        Some(_) => heroes_ready,
        None => super::all_idle(),
    };
    if !ready {
        put(p);
        return;
    }
    let number = p.next + 1;
    p.next += 1;
    p.wait = 2;
    put(p);
    let result = play_action(&action, seed);
    if let Err(problem) = result {
        eprintln!("gorky17: replay: action {number} ({action}) failed: {problem}");
        if let Some(mut p) = take() {
            finish(&mut p, 3);
            put(p);
        }
    }
}

/// Carries out one action the way the game did.
fn play_action(action: &Action, seed: Option<u32>) -> Result<(), String> {
    if let Some(name) = action.hero() {
        let hero = hero_named(name).ok_or("no such hero")?;
        let object = hero.object().as_hero().ok_or("not a hero")?;
        if ACTIVE_HERO.get() != Some(object) && !matches!(action, Action::Counter { .. } | Action::Decline { .. }) {
            // A selection of its own stands for the player's click (battle_replay::select).
            super::PLAYING.store(matches!(action, Action::Select { .. }), std::sync::atomic::Ordering::Relaxed);
            set_active_hero(object);
            super::PLAYING.store(false, std::sync::atomic::Ordering::Relaxed);
        }
    }
    if let Some(seed) = seed {
        RAND_SEED.set(seed);
    }
    let hero = || action.hero().and_then(hero_named).ok_or("no such hero");
    let grid = GRID;
    match action {
        Action::Walk { x, y, .. } => battle::hero_walk_to(hero()?, *x, *y).then_some(()).ok_or_else(|| "the game refused the walk".into()),
        Action::Attack { weapon, x, y, .. } => {
            let weapon = item_named(weapon).ok_or("no such weapon")?;
            battle::enter_aim_mode(weapon);
            battle::aim_mode_act(AIM_MODE, hero()?, *x, *y);
            if CURRENT_MODE.get() == Some(AIM_MODE) {
                battle::aim_mode_cancel(AIM_MODE);
                return Err("the game refused the attack".into());
            }
            Ok(())
        }
        Action::Counter { x, y, .. } => {
            battle::aim_mode_act(AIM_MODE, hero()?, *x, *y);
            (CURRENT_MODE.get() != Some(AIM_MODE)).then_some(()).ok_or_else(|| "the game refused the counter-attack".into())
        }
        Action::Decline { .. } => {
            battle::aim_mode_cancel(AIM_MODE);
            (CURRENT_MODE.get() != Some(AIM_MODE)).then_some(()).ok_or_else(|| "the game stayed in the aim mode".into())
        }
        Action::Use { item, x, y, .. } => {
            let (hero, item) = (hero()?, item_named(item).ok_or("no such item")?);
            (battle::battle_use_healing_item(grid, hero.grid_x().get(), hero.grid_y().get(), *x, *y, item) != 0).then_some(()).ok_or_else(|| "out of reach".into())
        }
        Action::Push { x, y, .. } => {
            let hero = hero()?;
            (battle::battle_push(grid, hero.grid_x().get(), hero.grid_y().get(), *x, *y) != 0).then_some(()).ok_or_else(|| "the game refused the push".into())
        }
        Action::Face { x, y, .. } => {
            let hero = hero()?;
            super::PLAYING.store(true, std::sync::atomic::Ordering::Relaxed);
            battle::fighter_face(hero, *x, *y, 0);
            super::PLAYING.store(false, std::sync::atomic::Ordering::Relaxed);
            Ok(())
        }
        Action::Defend { .. } => {
            bridge::panel::defend_button();
            Ok(())
        }
        Action::Select { .. } => {
            let hero = hero()?.object().as_hero();
            (ACTIVE_HERO.get() == hero).then_some(()).ok_or_else(|| "the game refused the selection".into())
        }
        Action::End => {
            battle::end_turn_button();
            Ok(())
        }
        Action::Item { name, owner, place, count, deleted } => {
            // A used-up item (thrown, a healing item used) is deleted by the action that used it
            // and removed by the location's tick, often before its line comes.
            let Some(item) = item_named(name) else {
                return if *deleted { Ok(()) } else { Err("no such item".into()) };
            };
            if !owner.is_empty() && !item.owner().get_checked().is_some_and(|o| o.to_string_lossy().eq_ignore_ascii_case(owner)) {
                with_game_str(owner.as_bytes(), |o| set_item_owner(item, o));
            }
            if let Some(var) = item.place().get() {
                var.set(*place);
            }
            if let (Some(count), Some(var)) = (count, item.count().get_checked()) {
                var.set(*count);
            }
            if *deleted {
                item.deleted().set(1);
            }
            Ok(())
        }
        Action::Hand { hero, item } | Action::Armour { hero, item } => {
            let unit = hero_named(hero).ok_or("no such hero")?;
            let item = match item {
                Some(name) => Some(item_named(name).ok_or("no such item")?),
                None => None,
            };
            if let Action::Hand { .. } = action {
                unit.hand().set(item);
                if let Some(h) = unit.object().as_hero() {
                    hero_update_held(h);
                }
            } else {
                unit.armour().set(item);
            }
            Ok(())
        }
        Action::LevelUp { hero, points } => {
            let shown = STATS_POPUP.hero().get().map(|h| super::unit_name(h.as_unit()));
            if shown.as_deref() != Some(hero.as_str()) {
                return Err(format!("the level-up screen shows {}", shown.as_deref().unwrap_or("no hero")));
            }
            for (&n, row) in points.iter().zip(LEVEL_UP_ROWS) {
                for _ in 0..n.unsigned_abs() {
                    if n > 0 {
                        level_up_add_point(STATS_POPUP, row);
                    } else {
                        level_up_take_point(STATS_POPUP, row);
                    }
                }
            }
            let taken = super::level_up_points(STATS_POPUP);
            if taken != *points {
                return Err(format!("the screen took the points as {taken:?}"));
            }
            accept_level_up();
            Ok(())
        }
    }
}

/// The level-up screen is the current mode and takes clicks: open, past its pause.
fn level_up_waiting() -> bool {
    let popup = STATS_POPUP;
    CURRENT_MODE.get() == Some(popup.mode()) && popup.level_up().get() && popup.pause().get() <= 0 && popup.state().get() == STATS_OPEN_STATE
}

/// The level-up screen's Accept, as its click does: the points added to the hero's stats, the
/// sound, and the screen closing.
fn accept_level_up() {
    level_up_accept(STATS_POPUP);
    sound_slot_play(LEVEL_UP_ACCEPT_SOUND, INTERFACE_SOUND_PLACE, 1.0);
    stats_popup_close(STATS_POPUP, 0);
}

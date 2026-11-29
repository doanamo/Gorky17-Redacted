//! snapshot.rs: the whole combat state at a turn boundary, as text (`turns/NNN-side.txt`), and
//! putting it back into a running battle.
//!
//! What is kept, per object of the level's list (`objects`), by its name:
//! - every **script variable** of its script instance (health, maximum health, action points,
//!   experience, level, ammo counts, the AI's settings, the level's own counters...): the game
//!   keeps most of its combat state there, so one generic list covers it;
//! - for a **unit** (a fighter: hero, monster, barrel; its place and angle are the script
//!   variables `x`, `y`, `z`, `angle`): its grid square, the flags and turn counters the
//!   game keeps outside the script (away, the states' turns,
//!   defending, acted, counter flags), hand and armour, and for a hero its weapon levels and
//!   the turn's action cost;
//! - for an **item**: owner, place, deleted, enabled;
//! - battle-wide: rand's seed, the active hero, the bestiary.
//!
//! Restoring writes the same fields back. A unit's square goes through the game's own
//! `unit_grid_remove` / `unit_grid_move`, the hand through `hero_update_held`, an owner through
//! `set_item_owner`; an object the snapshot lacks (dead and removed, used up) is marked deleted
//! and taken off the grid. String variables are compared but not written (they hold addresses).

use super::format::{word, words, Point};
use bridge::battle::{self, Unit, BESTIARY};
use bridge::crt::RAND_SEED;
use bridge::heroes::{hero_update_held, set_active_hero, Hero, ACTIVE_HERO};
use bridge::items::{set_item_owner, Item};
use bridge::script::{ScriptEntry, SCRIPT_FLOAT, SCRIPT_INT, SCRIPT_STRING};
use bridge::world::WorldObject;
use bridge::with_game_str;
use std::collections::BTreeMap;
use std::fmt::Write;

/// At most this many entries of one script instance.
const ENTRY_LIMIT: usize = 5_000;
/// The bestiary's slots per kind: 8 immunities and the armour class.
const BESTIARY_SLOTS: i32 = 9;

/// A script variable's value as a word: an int, a float (shortest text that reads back the same
/// bits) or a string (quoted, compared only).
fn variable_value(entry: ScriptEntry) -> String {
    let raw = entry.value().get();
    match entry.value_type().get() {
        SCRIPT_FLOAT => format!("f{}", f32::from_bits(raw)),
        SCRIPT_STRING => word(&format!("s:{}", bridge::script::script_string(raw))),
        SCRIPT_INT => (raw as i32).to_string(),
        other => format!("t{other}:{raw:#x}"),
    }
}

/// A value word back into the variable's bits; None for a string (not written back).
fn variable_bits(text: &str) -> Option<u32> {
    if let Some(float) = text.strip_prefix('f') {
        return float.parse::<f32>().ok().map(f32::to_bits);
    }
    if let Some((_, raw)) = text.strip_prefix('t').and_then(|t| t.split_once(":0x")) {
        return u32::from_str_radix(raw, 16).ok();
    }
    text.parse::<i32>().ok().map(|v| v as u32)
}

fn name_of(object: Option<WorldObject>) -> String {
    object.filter(|o| o.has_class()).and_then(|o| o.name()).map_or_else(|| "-".into(), |n| word(&n.to_string_lossy()))
}

fn item_name(item: Option<Item>) -> String {
    name_of(item.map(Item::object))
}

/// The variables of an object's script, in list order (its functions left out).
fn variables(object: WorldObject) -> impl Iterator<Item = ScriptEntry> {
    object.script().get().into_iter().flat_map(|s| s.entries(ENTRY_LIMIT)).filter(|e| matches!(e.value_type().get(), SCRIPT_INT | SCRIPT_FLOAT | SCRIPT_STRING))
}

/// The text of the current combat state, for `point`.
pub fn capture(point: Point) -> String {
    let mut out = String::with_capacity(64 * 1024);
    let _ = writeln!(out, "# Gorky 17 battle snapshot (RUNTIME.md, \"Battle replays\")");
    let _ = writeln!(out, "point {point}");
    let _ = writeln!(out, "seed {:#010x}", RAND_SEED.get());
    let _ = writeln!(out, "active {}", name_of(ACTIVE_HERO.get().map(Hero::object)));
    for k in 0..BESTIARY.kind_count().get().clamp(0, 50) {
        let kind = BESTIARY.kind(k as u32);
        let slots: Vec<String> = (0..BESTIARY_SLOTS).map(|s| kind.slot(s as u32).get().to_string()).collect();
        let _ = writeln!(out, "bestiary {} {}", kind.id().get(), slots.join(" "));
    }
    for object in super::whole_objects() {
        let Some(name) = object.name() else { continue };
        let name = word(&name.to_string_lossy());
        if let Some(unit) = Unit::of(object) {
            let _ = writeln!(out, "unit {name}");
            unit_lines(&mut out, unit);
        } else if let Some(item) = object.as_item() {
            let _ = writeln!(out, "item {name}");
            let _ = writeln!(
                out,
                "  item id {} owner {} place {} deleted {} enabled {}",
                item.id().get(),
                item.owner().get_checked().map_or_else(|| "-".into(), |o| word(&o.to_string_lossy())),
                item.place().get().map_or(0, |p| p.get()),
                item.deleted().get(),
                object.enabled().get()
            );
        } else if variables(object).next().is_some() {
            let _ = writeln!(out, "object {name}");
            let _ = writeln!(out, "  object deleted {} enabled {}", object.deleted().get(), object.enabled().get());
        } else {
            continue;
        }
        for entry in variables(object) {
            if let Some(var) = entry.name_text() {
                let _ = writeln!(out, "  var {} {}", word(&var), variable_value(entry));
            }
        }
    }
    out
}

/// A unit's square, when it is one of the grid's (off the grid it is -1, -1; before a unit is
/// first placed it can hold anything).
fn on_grid(unit: Unit) -> Option<(i32, i32)> {
    let grid = battle::GRID.get()?;
    let (x, y) = (unit.grid_x().get(), unit.grid_y().get());
    ((0..grid.width().get()).contains(&x) && (0..grid.height().get()).contains(&y)).then_some((x, y))
}

/// A unit's lines (after its `unit NAME`).
fn unit_lines(out: &mut String, unit: Unit) {
    let c = unit.character();
    let o = unit.object();
    let _ = match on_grid(unit) {
        Some((x, y)) => writeln!(out, "  grid {x} {y}"),
        None => writeln!(out, "  grid - -"),
    };
    let _ = writeln!(out, "  flags away {} enabled {} deleted {}", unit.away().get(), o.enabled().get(), o.deleted().get());
    let _ = writeln!(
        out,
        "  states burning {} frozen {} poisoned {} {} flammable {} tranquilized {} enraged {} defending {} by {}",
        unit.burning().get(),
        unit.frozen().get(),
        c.poisoned().get(),
        c.poisoned_too().get(),
        unit.flammable().get(),
        c.tranquilized().get(),
        unit.enraged().get(),
        unit.defending().get(),
        name_of(c.state_attacker().get_checked().map(|a| a.object()))
    );
    let _ = writeln!(
        out,
        "  turn acted {} effects {} counter {} heading {} appear {} {} {}",
        // Only the enemies' turn uses it; in a hero it is never set (uninitialized memory).
        if o.is_hero() { "-".to_string() } else { unit.acted().get().to_string() },
        unit.effects_done().get(),
        unit.counter_pending().get(),
        unit.heading_to_points().get(),
        unit.appear_pending().get(),
        unit.appear_x().get(),
        unit.appear_y().get()
    );
    let _ = writeln!(out, "  hold {} {}", item_name(unit.hand().get_checked()), item_name(unit.armour().get_checked()));
    if let Some(hero) = o.as_hero() {
        let _ = writeln!(out, "  hero cost {} record {} experience {}", hero.action_cost().get(), hero.turn_record().get(), hero.pending_experience().get());
        for i in 0..hero.weapon_skill_count().get().clamp(0, 50) {
            let skill = hero.weapon_skill(i as u32);
            let _ = writeln!(out, "  skill {} {} {}", skill.item_id().get(), skill.level().get(), skill.hits().get());
        }
    }
}

/// One object's block of a snapshot: its kind (`unit`, `item`, `object`) and its lines' words.
#[derive(Debug, Default, Clone)]
pub struct Block {
    pub kind: String,
    pub lines: Vec<Vec<String>>,
}

/// A snapshot read back.
#[derive(Debug, Default)]
pub struct Snapshot {
    pub point: String,
    pub seed: u32,
    pub active: Option<String>,
    pub bestiary: Vec<Vec<i32>>,
    /// The objects by name, in their order in the file.
    pub blocks: Vec<(String, Block)>,
}

impl Snapshot {
    pub fn parse(text: &str) -> Snapshot {
        let mut s = Snapshot::default();
        for line in text.lines() {
            if line.starts_with('#') || line.trim().is_empty() {
                continue;
            }
            let w = words(line);
            if line.starts_with(char::is_whitespace) {
                if let Some((_, block)) = s.blocks.last_mut() {
                    block.lines.push(w);
                }
                continue;
            }
            match (w[0].as_str(), w.get(1)) {
                ("point", _) => s.point = w[1..].join(" "),
                ("seed", Some(v)) => s.seed = u32::from_str_radix(v.trim_start_matches("0x"), 16).unwrap_or(0),
                ("active", Some(v)) => s.active = (v != "-").then(|| v.clone()),
                ("bestiary", _) => s.bestiary.push(w[1..].iter().filter_map(|v| v.parse().ok()).collect()),
                (kind @ ("unit" | "item" | "object"), Some(name)) => s.blocks.push((name.clone(), Block { kind: kind.into(), lines: Vec::new() })),
                _ => {}
            }
        }
        s
    }

    fn block(&self, name: &str) -> Option<&Block> {
        self.blocks.iter().find(|(n, _)| n == name).map(|(_, b)| b)
    }
}

impl Block {
    /// The words of its line starting with `key`.
    fn line(&self, key: &str) -> Option<&[String]> {
        self.lines.iter().find(|l| l.first().is_some_and(|k| k == key)).map(|l| &l[1..])
    }
    /// The number after `key` in its line `line` (`states burning 2 ...`).
    fn field(&self, line: &str, key: &str) -> Option<i32> {
        let words = self.line(line)?;
        words.iter().position(|w| w == key).and_then(|i| words.get(i + 1)).and_then(|v| v.parse().ok())
    }
}

/// The level's objects by name (the first of each name).
fn live_objects() -> BTreeMap<String, WorldObject> {
    let mut map = BTreeMap::new();
    for object in super::whole_objects() {
        if let Some(name) = object.name() {
            map.entry(name.to_string_lossy()).or_insert(object);
        }
    }
    map
}

/// Puts the snapshot's state into the running battle; returns what could not be restored.
pub fn restore(snapshot: &Snapshot) -> Vec<String> {
    let mut problems = Vec::new();
    let live = live_objects();
    let find = |name: &str| live.get(name).copied();
    // Units off the grid first, so that a square another one leaves is free when units move.
    let mut moves = Vec::new();
    for (name, block) in &snapshot.blocks {
        let Some(object) = find(name) else {
            problems.push(format!("{} {name}: not in this battle", block.kind));
            continue;
        };
        restore_variables(object, block, &mut problems, name);
        match block.kind.as_str() {
            "unit" => {
                let Some(unit) = Unit::of(object) else {
                    problems.push(format!("{name}: not a unit here"));
                    continue;
                };
                // A unit not on the grid then ("- -") is left where it is: it is placed by the
                // game (enemies appearing).
                let square = block.line("grid").and_then(|w| Some((w.first()?.parse::<i32>().ok()?, w.get(1)?.parse::<i32>().ok()?)));
                if let Some((x, y)) = square
                    && on_grid(unit) != Some((x, y))
                {
                    if on_grid(unit).is_some() {
                        battle::unit_grid_remove(unit);
                    }
                    moves.push((unit, x, y));
                }
                restore_unit(unit, block, &find, &mut problems, name);
            }
            "item" => {
                let Some(item) = object.as_item() else { continue };
                if let Some(owner) = block.line("item").and_then(|w| w.iter().position(|x| x == "owner").and_then(|i| w.get(i + 1))) {
                    let current = item.owner().get_checked().map(|o| o.to_string_lossy());
                    if owner != "-" && current.as_deref() != Some(owner.as_str()) {
                        with_game_str(owner.as_bytes(), |o| set_item_owner(item, o));
                    }
                }
                if let (Some(place), Some(var)) = (block.field("item", "place"), item.place().get()) {
                    var.set(place as u32);
                }
                if let Some(deleted) = block.field("item", "deleted") {
                    item.deleted().set(deleted as u32);
                }
                if let Some(enabled) = block.field("item", "enabled") {
                    object.enabled().set(enabled as u32);
                }
            }
            _ => {
                if let Some(deleted) = block.field("object", "deleted") {
                    object.deleted().set(deleted as u32);
                }
                if let Some(enabled) = block.field("object", "enabled") {
                    object.enabled().set(enabled as u32);
                }
            }
        }
    }
    for (unit, x, y) in moves {
        if x >= 0 && y >= 0 {
            battle::unit_grid_move(unit, x, y, 0);
        }
    }
    // What the snapshot lacks is gone by then: dead and removed, or used up.
    for (name, object) in &live {
        let kept = snapshot.block(name).is_some();
        if kept || object.deleted().get() != 0 {
            continue;
        }
        if let Some(unit) = Unit::of(*object) {
            if on_grid(unit).is_some() {
                battle::unit_grid_remove(unit);
            }
            unit.away().set(1);
            object.deleted().set(1);
        } else if let Some(item) = object.as_item() {
            item.deleted().set(1);
        }
    }
    for (k, slots) in snapshot.bestiary.iter().enumerate() {
        let Some((&id, slots)) = slots.split_first() else { continue };
        let kind = BESTIARY.kind(k as u32);
        kind.id().set(id as u32);
        for (s, &v) in slots.iter().enumerate().take(BESTIARY_SLOTS as usize) {
            kind.slot(s as u32).set(v);
        }
    }
    BESTIARY.kind_count().set(snapshot.bestiary.len() as i32);
    if let Some(hero) = snapshot.active.as_deref().and_then(find).and_then(WorldObject::as_hero) {
        if ACTIVE_HERO.get() != Some(hero) {
            set_active_hero(hero);
        }
    }
    RAND_SEED.set(snapshot.seed);
    problems
}

/// Writes the block's variables back, by name and order: a script that declares a name twice
/// (an included template's and its own) has two entries of it, the n-th taking the n-th value.
fn restore_variables(object: WorldObject, block: &Block, problems: &mut Vec<String>, name: &str) {
    let mut wanted: BTreeMap<&str, std::collections::VecDeque<&str>> = BTreeMap::new();
    for line in block.lines.iter().filter(|l| l.len() == 3 && l[0] == "var") {
        wanted.entry(line[1].as_str()).or_default().push_back(line[2].as_str());
    }
    for entry in variables(object) {
        let Some(var) = entry.name_text() else { continue };
        if let Some(value) = wanted.get_mut(var.as_str()).and_then(|values| values.pop_front()) {
            if entry.value_type().get() != SCRIPT_STRING {
                if let Some(bits) = variable_bits(value) {
                    entry.value().set(bits);
                }
            }
        }
    }
    for (var, values) in &wanted {
        if !values.is_empty() {
            problems.push(format!("{name}: no script variable {var}"));
        }
    }
}

fn restore_unit(unit: Unit, block: &Block, find: &dyn Fn(&str) -> Option<WorldObject>, problems: &mut Vec<String>, name: &str) {
    let c = unit.character();
    let o = unit.object();
    let field = |line: &str, key: &str| block.field(line, key);
    if let Some(v) = field("flags", "away") {
        unit.away().set(v as u32);
    }
    if let Some(v) = field("flags", "enabled") {
        o.enabled().set(v as u32);
    }
    if let Some(v) = field("flags", "deleted") {
        o.deleted().set(v as u32);
    }
    let states: [(&str, &dyn Fn(i32)); 7] = [
        ("burning", &|v| unit.burning().set(v)),
        ("frozen", &|v| unit.frozen().set(v)),
        ("flammable", &|v| unit.flammable().set(v)),
        ("tranquilized", &|v| c.tranquilized().set(v)),
        ("enraged", &|v| unit.enraged().set(v)),
        ("defending", &|v| unit.defending().set(v as u32)),
        ("poisoned", &|v| c.poisoned().set(v)),
    ];
    for (key, set) in states {
        if let Some(v) = field("states", key) {
            set(v);
        }
    }
    if let Some(line) = block.line("states") {
        if let Some(i) = line.iter().position(|w| w == "poisoned") {
            if let Some(v) = line.get(i + 2).and_then(|v| v.parse().ok()) {
                c.poisoned_too().set(v);
            }
        }
        if let Some(by) = line.iter().position(|w| w == "by").and_then(|i| line.get(i + 1)) {
            c.state_attacker().set(find(by).and_then(|o| Unit::of(o)).map(Unit::character));
        }
    }
    if let Some(v) = field("turn", "acted") {
        unit.acted().set(v);
    }
    if let Some(v) = field("turn", "effects") {
        unit.effects_done().set(v as u32);
    }
    if let Some(v) = field("turn", "counter") {
        unit.counter_pending().set(v as u32);
    }
    if let Some(v) = field("turn", "heading") {
        unit.heading_to_points().set(v as u32);
    }
    if let Some(line) = block.line("turn") {
        if let Some(i) = line.iter().position(|w| w == "appear") {
            let n = |k: usize| line.get(i + k).and_then(|v| v.parse::<i32>().ok());
            if let (Some(p), Some(x), Some(y)) = (n(1), n(2), n(3)) {
                unit.appear_pending().set(p as u32);
                unit.appear_x().set(x);
                unit.appear_y().set(y);
            }
        }
    }
    if let Some([hand, armour]) = block.line("hold").and_then(|w| <[String; 2]>::try_from(w.to_vec()).ok()) {
        let item = |n: &str| if n == "-" { Some(None) } else { find(n).and_then(WorldObject::as_item).map(Some) };
        match (item(&hand), item(&armour)) {
            (Some(hand), Some(armour)) => {
                let changed = unit.hand().get() != hand;
                unit.hand().set(hand);
                unit.armour().set(armour);
                if changed && let Some(hero) = o.as_hero() {
                    hero_update_held(hero);
                }
            }
            _ => problems.push(format!("{name}: holds an item not in this battle")),
        }
    }
    if let Some(hero) = o.as_hero() {
        if let Some(line) = block.line("hero") {
            let n = |key: &str| line.iter().position(|w| w == key).and_then(|i| line.get(i + 1));
            if let Some(v) = n("cost").and_then(|v| v.parse::<f32>().ok()) {
                hero.action_cost().set(v);
            }
            if let Some(v) = n("record").and_then(|v| v.parse::<u32>().ok()) {
                hero.turn_record().set(v);
            }
            if let Some(v) = n("experience").and_then(|v| v.parse::<u32>().ok()) {
                hero.pending_experience().set(v);
            }
        }
        let skills: Vec<[i32; 3]> = block.lines.iter().filter(|l| l.len() == 4 && l[0] == "skill").map(|l| [1, 2, 3].map(|i| l[i].parse().unwrap_or(0))).collect();
        for (i, [id, level, hits]) in skills.iter().enumerate().take(50) {
            let skill = hero.weapon_skill(i as u32);
            skill.item_id().set(*id as u32);
            skill.level().set(*level);
            skill.hits().set(*hits);
        }
        hero.weapon_skill_count().set(skills.len().min(50) as i32);
    }
}

/// The differences between a recorded snapshot and the live one, as lines for the log: each
/// object's line that differs, objects only in one of them, and the seed.
pub fn differences(recorded: &str, live: &str) -> Vec<String> {
    let (a, b) = (Snapshot::parse(recorded), Snapshot::parse(live));
    let mut out = Vec::new();
    if a.seed != b.seed {
        out.push(format!("seed {:#010x} (recorded {:#010x})", b.seed, a.seed));
    }
    if a.active != b.active {
        out.push(format!("active hero {:?} (recorded {:?})", b.active, a.active));
    }
    if a.bestiary != b.bestiary {
        out.push("bestiary differs".into());
    }
    for (name, block) in &a.blocks {
        match b.block(name) {
            None => out.push(format!("{} {name}: missing (recorded)", block.kind)),
            Some(live) => {
                // String variables are compared only by eye: never written back, and an empty
                // one can read "" or the game's "(null)".
                for line in block.lines.iter().filter(|l| !(l[0] == "var" && l.get(2).is_some_and(|v| v.starts_with("s:")))) {
                    if !live.lines.contains(line) {
                        let now = live.lines.iter().find(|l| l.first() == line.first() && (l[0] != "var" && l[0] != "skill" || l.get(1) == line.get(1)));
                        out.push(format!("{name}: {} (recorded {})", now.map_or_else(|| "-".into(), |l| l.join(" ")), line.join(" ")));
                    }
                }
            }
        }
    }
    for (name, block) in &b.blocks {
        if a.block(name).is_none() {
            out.push(format!("{} {name}: not recorded", block.kind));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_read_back() {
        assert_eq!(variable_bits("f0.1"), Some(0.1f32.to_bits()));
        assert_eq!(variable_bits("-3"), Some(-3i32 as u32));
        assert_eq!(variable_bits("t7:0x1f"), Some(0x1f));
        assert_eq!(variable_bits("s:text"), None);
    }

    #[test]
    fn differences_name_the_changed_lines() {
        let a = "point 1 heroes\nseed 0x00000001\nunit Cole\n  grid 1 2\n  var hp 10\n  var ap 5\nitem gun\n  item id 3\n";
        let b = "point 1 heroes\nseed 0x00000001\nunit Cole\n  grid 1 3\n  var hp 10\n  var ap 4\n";
        let d = differences(a, b);
        assert_eq!(d, vec!["Cole: grid 1 3 (recorded grid 1 2)", "Cole: var ap 4 (recorded var ap 5)", "item gun: missing (recorded)"]);
        assert!(differences(a, a).is_empty());
    }
}

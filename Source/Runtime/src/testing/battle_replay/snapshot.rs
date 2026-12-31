//! snapshot.rs: the whole combat state at a turn boundary, as text, and putting it back into a
//! running battle.
//!
//! A snapshot is a list of **properties**, one a line (`burning 2`, `hand repair_0_cw_axe`,
//! `var hp 116`): a few battle-wide ones (point, seed, active hero, the Decoys' Distractors
//! made, bestiary), then a block per object of the level's list (`objects`), by its name and
//! kind:
//! - **hero**, **enemy** (every other fighter): its grid square, the flags and turn counters
//!   the game keeps outside the script (away, the states' turns and their attacker, defending,
//!   acted, counter flags, appearing), hand and armour, for an enemy the stuns it resists
//!   (stun_resistance.rs), and for a hero the turn's action cost and its weapon levels;
//! - **item**: id, owner, place, deleted, enabled, and for a weapon that recharges the turns
//!   that still takes;
//! - **object** (any other with a script): deleted, enabled, and for an obstacle (a barrel, a
//!   crate) its grid square and away;
//! - and for each, every **script variable** of its script instance (health, action points,
//!   experience, place and angle, ammo counts, the AI's settings, the level's counters...): the
//!   game keeps most of its combat state there, so one generic list covers it. A name the script
//!   declares twice (an included template's and its own) is `NAME@2` the second time.
//!
//! **Files** (Runtime/Testing.md, "Battle replays"): the state at the battle's start is the base, split
//! by kind so a reader takes only what it needs: `base/battle.txt`, `heroes.txt`,
//! `enemies.txt`, `items.txt`, `objects.txt`. Each turn file (`turns/NNN-side.txt`) holds only
//! what differs from the base (`delta`): the battle-wide lines, each object's changed or new
//! properties (`- KEY` for one it no longer has), objects not in the base in full, and `gone
//! KIND NAME` for those no longer in the level. Reading a turn puts it over the base (`expand`);
//! two blocks of one object in a turn file both apply, so an edit can be a block added at the end.
//!
//! Restoring writes the properties back. A unit's square goes through the game's own
//! `unit_grid_remove` / `unit_grid_place`, the hand through `hero_update_held`, an owner through
//! `set_item_owner`; an object the snapshot lacks (dead and removed, exploded, used up) is marked
//! deleted and taken off the grid, and one dying at the snapshot (away, its body still there)
//! ends its fade-out. String variables are compared but not written (they hold addresses).

use super::format::{word, words, Point};
use crate::game::battle::stun_resistance;
use bridge::battle::{self, Unit, BESTIARY, DISTRACTOR_COUNT};
use bridge::crt::RAND_SEED;
use bridge::heroes::{hero_update_held, set_active_hero, Hero, ACTIVE_HERO};
use bridge::items::{set_item_owner, Item};
use bridge::script::{ScriptEntry, SCRIPT_FLOAT, SCRIPT_INT, SCRIPT_STRING};
use bridge::world::WorldObject;
use bridge::with_game_str;
use std::collections::BTreeMap;
use std::fmt::Write;
use std::path::Path;

/// At most this many entries of one script instance.
const ENTRY_LIMIT: usize = 5_000;
/// The bestiary's slots per kind: 8 immunities and the armour class.
const BESTIARY_SLOTS: i32 = 9;

/// The kinds of blocks, in file order: the kind's word, its base file, what the file holds.
pub const KINDS: [(&str, &str, &str); 4] = [
    ("hero", "heroes.txt", "the heroes"),
    ("enemy", "enemies.txt", "the fighters that are not heroes"),
    ("item", "items.txt", "the items (the heroes', the enemies' weapons, those lying in chests or on the ground)"),
    ("object", "objects.txt", "the other objects with a script (the level, its triggers and props, obstacles such as barrels)"),
];
/// The base's battle-wide lines.
const BATTLE_FILE: &str = "battle.txt";
/// The base's folder in a replay.
pub const BASE_DIR: &str = "base";

/// One property: its key (one word; two for `var`, `skill` and `bestiary`) and its value's words.
#[derive(Debug, Clone, PartialEq)]
pub struct Prop {
    pub key: Vec<String>,
    pub value: Vec<String>,
}

impl Prop {
    fn new(key: &str, value: impl IntoIterator<Item = impl ToString>) -> Prop {
        Prop { key: key.split(' ').map(String::from).collect(), value: value.into_iter().map(|v| v.to_string()).collect() }
    }
    fn line(&self) -> String {
        self.key.iter().chain(&self.value).map(|w| word(w)).collect::<Vec<_>>().join(" ")
    }
    fn key_text(&self) -> String {
        self.key.join(" ")
    }
    fn value_text(&self) -> String {
        self.value.iter().map(|w| word(w)).collect::<Vec<_>>().join(" ")
    }
    /// A string variable: compared only by eye (never written back, and an empty one can read ""
    /// or the game's "(null)").
    fn is_string(&self) -> bool {
        self.key[0] == "var" && self.value.first().is_some_and(|v| v.starts_with("s:"))
    }
}

/// How many words of a line starting with `first` make its key.
fn key_length(first: &str) -> usize {
    match first {
        "var" | "skill" | "bestiary" => 2,
        _ => 1,
    }
}

/// A line's words as a property.
fn split(mut w: Vec<String>) -> Prop {
    let n = key_length(&w[0]).min(w.len());
    let value = w.split_off(n);
    Prop { key: w, value }
}

/// Sets a property in a list: its value replaced, or the property added at the end.
fn set(props: &mut Vec<Prop>, prop: &Prop) {
    match props.iter_mut().find(|p| p.key == prop.key) {
        Some(p) => p.value = prop.value.clone(),
        None => props.push(prop.clone()),
    }
}

/// One object's block of a snapshot.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Block {
    pub kind: String,
    pub name: String,
    pub props: Vec<Prop>,
    /// In a turn file: the keys of the properties it no longer has (`- KEY`).
    pub removed: Vec<Vec<String>>,
}

impl Block {
    /// The words of its property `key` (`grid`, `var hp`).
    fn get(&self, key: &str) -> Option<&[String]> {
        self.props.iter().find(|p| p.key_text() == key).map(|p| p.value.as_slice())
    }
    /// The number its property `key` starts with.
    fn int(&self, key: &str) -> Option<i32> {
        self.get(key)?.first()?.parse().ok()
    }
}

/// A snapshot: the battle-wide properties and the objects' blocks.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Snapshot {
    pub head: Vec<Prop>,
    /// In a turn file: battle-wide keys no longer there.
    pub head_removed: Vec<Vec<String>>,
    pub blocks: Vec<Block>,
    /// In a turn file: the objects (kind, name) no longer in the level.
    pub gone: Vec<(String, String)>,
}

impl Snapshot {
    pub fn parse(text: &str) -> Snapshot {
        let mut s = Snapshot::default();
        let mut in_block = false;
        for line in text.lines() {
            let trimmed = line.trim_start();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            let w = words(line);
            if line.starts_with(char::is_whitespace) && in_block {
                let Some(block) = s.blocks.last_mut() else { continue };
                if w[0] == "-" && w.len() > 1 {
                    block.removed.push(w[1..].to_vec());
                } else {
                    block.props.push(split(w));
                }
                continue;
            }
            match (w[0].as_str(), w.get(1)) {
                (kind, Some(name)) if KINDS.iter().any(|(k, _, _)| *k == kind) => {
                    s.blocks.push(Block { kind: kind.into(), name: name.clone(), ..Block::default() });
                    in_block = true;
                }
                ("gone", Some(kind)) if w.len() == 3 => s.gone.push((kind.clone(), w[2].clone())),
                ("-", Some(_)) => s.head_removed.push(w[1..].to_vec()),
                _ => {
                    in_block = false;
                    s.head.push(split(w));
                }
            }
        }
        s
    }

    fn head_value(&self, key: &str) -> Option<&[String]> {
        self.head.iter().find(|p| p.key_text() == key).map(|p| p.value.as_slice())
    }
    pub fn seed(&self) -> u32 {
        self.head_value("seed").and_then(|v| v.first()).and_then(|v| u32::from_str_radix(v.trim_start_matches("0x"), 16).ok()).unwrap_or(0)
    }
    fn active(&self) -> Option<&str> {
        self.head_value("active").and_then(|v| v.first()).map(String::as_str).filter(|v| *v != "-")
    }
    /// The Decoys' Distractors made so far in the program's run (`DISTRACTOR_COUNT`); None in
    /// a replay recorded before it was noted.
    pub fn distractors(&self) -> Option<i32> {
        self.head_value("distractors").and_then(|v| v.first()).and_then(|v| v.parse().ok())
    }
    /// The bestiary's kinds in order: id and slots.
    fn bestiary(&self) -> Vec<(i32, Vec<i32>)> {
        self.head
            .iter()
            .filter(|p| p.key[0] == "bestiary" && p.key.len() == 2)
            .filter_map(|p| Some((p.key[1].parse().ok()?, p.value.iter().filter_map(|v| v.parse().ok()).collect())))
            .collect()
    }
    fn block(&self, kind: &str, name: &str) -> Option<&Block> {
        self.blocks.iter().find(|b| b.kind == kind && b.name == name)
    }
    fn named(&self, name: &str) -> bool {
        self.blocks.iter().any(|b| b.name == name)
    }

    fn write_head(&self, out: &mut String) {
        for p in &self.head {
            let _ = writeln!(out, "{}", p.line());
        }
        for key in &self.head_removed {
            let _ = writeln!(out, "- {}", key.iter().map(|w| word(w)).collect::<Vec<_>>().join(" "));
        }
    }
    fn write_blocks(&self, out: &mut String, kind: &str, base: Option<&Snapshot>) {
        for b in self.blocks.iter().filter(|b| b.kind == kind) {
            let _ = writeln!(out, "{} {}", b.kind, word(&b.name));
            if base.is_some_and(|base| base.block(&b.kind, &b.name).is_none()) {
                let _ = writeln!(out, "  # new: not in the base, every property");
            }
            for p in &b.props {
                let _ = writeln!(out, "  {}", p.line());
            }
            for key in &b.removed {
                let _ = writeln!(out, "  - {}", key.iter().map(|w| word(w)).collect::<Vec<_>>().join(" "));
            }
        }
    }

    /// The text of a whole snapshot, or of a turn file (`base` given: the objects it adds are
    /// marked), its blocks grouped by kind.
    pub fn text(&self, title: &str, base: Option<&Snapshot>) -> String {
        let mut out = String::new();
        let _ = writeln!(out, "# Gorky 17 battle replay: {title} (Runtime/Testing.md, \"Battle replays\")");
        self.write_head(&mut out);
        for (kind, name) in &self.gone {
            let _ = writeln!(out, "gone {kind} {}", word(name));
        }
        for (kind, _, what) in KINDS {
            if self.blocks.iter().any(|b| b.kind == kind) {
                let _ = writeln!(out, "# {what}");
                self.write_blocks(&mut out, kind, base);
            }
        }
        out
    }

    /// The base's files (name, text): the battle-wide lines, then one file per kind.
    pub fn base_files(&self) -> Vec<(&'static str, String)> {
        let note = "every later turn file lists only what differs from it";
        let mut battle = format!("# Gorky 17 battle replay: the battle at its start, battle-wide ({note}; Runtime/Testing.md, \"Battle replays\")\n");
        self.write_head(&mut battle);
        let mut files = vec![(BATTLE_FILE, battle)];
        for (kind, file, what) in KINDS {
            let mut text = format!("# Gorky 17 battle replay: {what} at the battle's start ({note})\n");
            self.write_blocks(&mut text, kind, None);
            files.push((file, text));
        }
        files
    }
}

/// The base of a replay folder, read whole.
pub fn read_base(dir: &Path) -> Option<Snapshot> {
    let base = dir.join(BASE_DIR);
    let mut text = std::fs::read_to_string(base.join(BATTLE_FILE)).ok()?;
    for (_, file, _) in KINDS {
        text.push_str(&std::fs::read_to_string(base.join(file)).unwrap_or_default());
    }
    Some(Snapshot::parse(&text))
}

/// What `current` changes in `base` (a turn file): point and seed always, every other property
/// only when its value differs.
pub fn delta(base: &Snapshot, current: &Snapshot) -> Snapshot {
    let mut d = Snapshot::default();
    for p in &current.head {
        if matches!(p.key[0].as_str(), "point" | "seed") || !base.head.contains(p) {
            d.head.push(p.clone());
        }
    }
    d.head_removed = base.head.iter().filter(|b| !current.head.iter().any(|p| p.key == b.key)).map(|b| b.key.clone()).collect();
    for b in &current.blocks {
        match base.block(&b.kind, &b.name) {
            None => d.blocks.push(b.clone()),
            Some(was) => {
                let props: Vec<Prop> = b.props.iter().filter(|p| !was.props.contains(p)).cloned().collect();
                let removed: Vec<Vec<String>> = was.props.iter().filter(|w| !b.props.iter().any(|p| p.key == w.key)).map(|w| w.key.clone()).collect();
                if !props.is_empty() || !removed.is_empty() {
                    d.blocks.push(Block { kind: b.kind.clone(), name: b.name.clone(), props, removed });
                }
            }
        }
    }
    d.gone = base.blocks.iter().filter(|b| current.block(&b.kind, &b.name).is_none()).map(|b| (b.kind.clone(), b.name.clone())).collect();
    d
}

/// A turn file put over the base: the whole snapshot.
pub fn expand(base: &Snapshot, delta: &Snapshot) -> Snapshot {
    let mut s = base.clone();
    for p in &delta.head {
        set(&mut s.head, p);
    }
    s.head.retain(|p| !delta.head_removed.contains(&p.key));
    for (kind, name) in &delta.gone {
        s.blocks.retain(|b| !(b.kind == *kind && b.name == *name));
    }
    for b in &delta.blocks {
        match s.blocks.iter_mut().find(|t| t.kind == b.kind && t.name == b.name) {
            Some(t) => {
                for p in &b.props {
                    set(&mut t.props, p);
                }
                t.props.retain(|p| !b.removed.contains(&p.key));
            }
            None => s.blocks.push(Block { removed: Vec::new(), ..b.clone() }),
        }
    }
    s
}

/// The recorded snapshot of `point` in a replay folder: its turn file over the base.
pub fn read(dir: &Path, point: Point) -> Option<Snapshot> {
    let base = read_base(dir)?;
    let turn = std::fs::read_to_string(dir.join(point.file())).ok()?;
    Some(expand(&base, &Snapshot::parse(&turn)))
}

/// A script variable's value as a word: an int, a float (shortest text that reads back the same
/// bits) or a string (`s:` and the text, compared only).
fn variable_value(entry: ScriptEntry) -> String {
    let raw = entry.value().get();
    match entry.value_type().get() {
        SCRIPT_FLOAT => format!("f{}", f32::from_bits(raw)),
        SCRIPT_STRING => format!("s:{}", bridge::script::script_string(raw)),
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

/// The name of an object a field or the game points at, `-` for none and for a pointer that is
/// not one of the level's objects (`listed`).
fn name_of(object: Option<WorldObject>) -> String {
    object.and_then(super::listed).and_then(|o| o.name()).map_or_else(|| "-".into(), |n| n.to_string_lossy())
}

fn item_name(item: Option<Item>) -> String {
    name_of(item.map(Item::object))
}

/// The variables of an object's script, in list order (its functions left out), each with its
/// key's name (`NAME@2` for the second of a name).
fn variables(object: WorldObject) -> Vec<(String, ScriptEntry)> {
    let mut seen: BTreeMap<String, u32> = BTreeMap::new();
    let entries = object.script().get().into_iter().flat_map(|s| s.entries(ENTRY_LIMIT));
    entries
        .filter(|e| matches!(e.value_type().get(), SCRIPT_INT | SCRIPT_FLOAT | SCRIPT_STRING))
        .filter_map(|e| {
            let name = e.name_text()?;
            let n = seen.entry(name.clone()).or_default();
            *n += 1;
            Some((if *n == 1 { name } else { format!("{name}@{n}") }, e))
        })
        .collect()
}

/// The current combat state, for `point`.
pub fn capture(point: Point) -> Snapshot {
    let mut s = Snapshot::default();
    s.head.push(Prop::new("point", point.to_string().split(' ')));
    s.head.push(Prop::new("seed", [format!("{:#010x}", RAND_SEED.get())]));
    s.head.push(Prop::new("active", [name_of(ACTIVE_HERO.get().map(Hero::object))]));
    s.head.push(Prop::new("distractors", [DISTRACTOR_COUNT.get()]));
    for k in 0..BESTIARY.kind_count().get().clamp(0, 50) {
        let kind = BESTIARY.kind(k as u32);
        s.head.push(Prop { key: vec!["bestiary".into(), kind.id().get().to_string()], value: (0..BESTIARY_SLOTS).map(|i| kind.slot(i as u32).get().to_string()).collect() });
    }
    for object in super::whole_objects() {
        let Some(name) = object.name() else { continue };
        let mut props = Vec::new();
        let kind = if let Some(unit) = Unit::of(object) {
            unit_props(&mut props, unit);
            if object.is_hero() { "hero" } else { "enemy" }
        } else if let Some(item) = object.as_item() {
            props.push(Prop::new("id", [item.id().get()]));
            props.push(Prop::new("owner", [item.owner().get_checked().map_or_else(|| "-".into(), |o| o.to_string_lossy())]));
            props.push(Prop::new("place", [item.place().get().map_or(0, |p| p.get())]));
            props.push(Prop::new("deleted", [item.deleted().get()]));
            props.push(Prop::new("enabled", [object.enabled().get()]));
            if item.recharges() {
                props.push(Prop::new("recharge", [item.recharge().get()]));
            }
            "item"
        } else if !variables(object).is_empty() {
            props.push(Prop::new("deleted", [object.deleted().get()]));
            props.push(Prop::new("enabled", [object.enabled().get()]));
            if let Some(obstacle) = Unit::of_obstacle(object) {
                props.push(grid_prop(obstacle));
                props.push(Prop::new("away", [obstacle.away().get()]));
            }
            "object"
        } else {
            continue;
        };
        for (var, entry) in variables(object) {
            props.push(Prop { key: vec!["var".into(), var], value: vec![variable_value(entry)] });
        }
        s.blocks.push(Block { kind: kind.into(), name: name.to_string_lossy(), props, removed: Vec::new() });
    }
    s
}

/// A unit's square, when it is one of the grid's (off the grid it is -1, -1; before a unit is
/// first placed it can hold anything).
fn on_grid(unit: Unit) -> Option<(i32, i32)> {
    let (x, y) = (unit.grid_x().get(), unit.grid_y().get());
    in_grid(x, y).then_some((x, y))
}

fn in_grid(x: i32, y: i32) -> bool {
    battle::GRID.get().is_some_and(|grid| (0..grid.width().get()).contains(&x) && (0..grid.height().get()).contains(&y))
}

/// An object that stands on the battle grid, a fighter or an obstacle, as a unit.
fn grid_unit(object: WorldObject) -> Option<Unit> {
    Unit::of(object).or_else(|| Unit::of_obstacle(object))
}

/// A unit's `grid` property: its square, `- -` off the grid.
fn grid_prop(unit: Unit) -> Prop {
    match on_grid(unit) {
        Some((x, y)) => Prop::new("grid", [x, y]),
        None => Prop::new("grid", ["-", "-"]),
    }
}

/// A unit's properties besides its variables.
fn unit_props(props: &mut Vec<Prop>, unit: Unit) {
    let c = unit.character();
    let o = unit.object();
    props.push(grid_prop(unit));
    props.push(Prop::new("away", [unit.away().get()]));
    props.push(Prop::new("enabled", [o.enabled().get()]));
    props.push(Prop::new("deleted", [o.deleted().get()]));
    props.push(Prop::new("burning", [unit.burning().get()]));
    props.push(Prop::new("frozen", [unit.frozen().get()]));
    props.push(Prop::new("poisoned", [c.poisoned().get(), c.poisoned_too().get()]));
    props.push(Prop::new("flammable", [unit.flammable().get()]));
    props.push(Prop::new("tranquilized", [c.tranquilized().get()]));
    props.push(Prop::new("enraged", [unit.enraged().get()]));
    props.push(Prop::new("defending", [unit.defending().get()]));
    props.push(Prop::new("attacker", [name_of(c.state_attacker().get_checked().map(|a| a.object()))]));
    // Only the enemies' turn uses it; in a hero it is never set (uninitialized memory).
    props.push(Prop::new("acted", [if o.is_hero() { "-".to_string() } else { unit.acted().get().to_string() }]));
    props.push(Prop::new("effects", [unit.effects_done().get()]));
    props.push(Prop::new("counter", [unit.counter_pending().get()]));
    props.push(Prop::new("heading", [unit.heading_to_points().get()]));
    props.push(Prop::new("appear", [unit.appear_pending().get() as i32, unit.appear_x().get(), unit.appear_y().get()]));
    if !o.is_hero() {
        props.push(Prop::new("resists", stun_resistance::resisted(unit).map(i32::from)));
    }
    props.push(Prop::new("hand", [item_name(unit.hand().get_checked())]));
    props.push(Prop::new("armour", [item_name(unit.armour().get_checked())]));
    if let Some(hero) = o.as_hero() {
        props.push(Prop::new("action_cost", [hero.action_cost().get()]));
        props.push(Prop::new("turn_record", [hero.turn_record().get()]));
        props.push(Prop::new("pending_experience", [hero.pending_experience().get()]));
        for i in 0..hero.weapon_skill_count().get().clamp(0, 50) {
            let skill = hero.weapon_skill(i as u32);
            props.push(Prop { key: vec!["skill".into(), skill.item_id().get().to_string()], value: vec![skill.level().get().to_string(), skill.hits().get().to_string()] });
        }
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
    // What the snapshot lacks is gone by then: dead and removed, exploded, or used up. An object
    // no snapshot holds (without a script) is left alone.
    for (name, object) in &live {
        if snapshot.named(name) || object.deleted().get() != 0 {
            continue;
        }
        if let Some(unit) = grid_unit(*object) {
            if on_grid(unit).is_some() {
                battle::unit_grid_remove(unit);
            }
            unit.away().set(1);
            object.deleted().set(1);
        } else if let Some(item) = object.as_item() {
            // As the game leaves a used-up item: no longer the hero's, whose weapons the enemies'
            // planner counts by their owner (`hero_threat_map`), deleted ones too.
            with_game_str(b"", |o| set_item_owner(item, o));
            if let Some(place) = item.place().get() {
                place.set(0);
            }
            item.deleted().set(1);
        } else if !variables(*object).is_empty() {
            object.deleted().set(1);
        }
    }
    restore_squares(snapshot, &live);
    for block in &snapshot.blocks {
        let name = block.name.as_str();
        let Some(object) = find(name) else {
            problems.push(format!("{} {name}: not in this battle", block.kind));
            continue;
        };
        restore_variables(object, block, &mut problems, name);
        match block.kind.as_str() {
            "hero" | "enemy" => {
                let Some(unit) = Unit::of(object) else {
                    problems.push(format!("{name}: not a unit here"));
                    continue;
                };
                let alive = unit.away().get() == 0;
                restore_unit(unit, block, &find, &mut problems, name);
                if alive {
                    end_death(unit, block);
                }
            }
            "item" => {
                let Some(item) = object.as_item() else { continue };
                if let Some(owner) = block.get("owner").and_then(|w| w.first()) {
                    let current = item.owner().get_checked().map(|o| o.to_string_lossy());
                    if owner != "-" && current.as_deref() != Some(owner.as_str()) {
                        with_game_str(owner.as_bytes(), |o| set_item_owner(item, o));
                    }
                }
                if let (Some(place), Some(var)) = (block.int("place"), item.place().get()) {
                    var.set(place as u32);
                }
                if let Some(deleted) = block.int("deleted") {
                    item.deleted().set(deleted as u32);
                }
                if let Some(enabled) = block.int("enabled") {
                    object.enabled().set(enabled as u32);
                }
                if let Some(turns) = block.int("recharge").filter(|_| item.recharges()) {
                    item.recharge().set(turns as i32);
                }
            }
            _ => {
                if let Some(obstacle) = Unit::of_obstacle(object) {
                    let alive = obstacle.away().get() == 0;
                    if let Some(away) = block.int("away") {
                        obstacle.away().set(away as u32);
                    }
                    if alive {
                        end_death(obstacle, block);
                    }
                }
                if let Some(deleted) = block.int("deleted") {
                    object.deleted().set(deleted as u32);
                }
                if let Some(enabled) = block.int("enabled") {
                    object.enabled().set(enabled as u32);
                }
            }
        }
    }
    let bestiary = snapshot.bestiary();
    for (k, (id, slots)) in bestiary.iter().enumerate() {
        let kind = BESTIARY.kind(k as u32);
        kind.id().set(*id as u32);
        for (s, &v) in slots.iter().enumerate().take(BESTIARY_SLOTS as usize) {
            kind.slot(s as u32).set(v);
        }
    }
    BESTIARY.kind_count().set(bestiary.len() as i32);
    if let Some(count) = snapshot.distractors() {
        DISTRACTOR_COUNT.set(count);
    }
    if let Some(hero) = snapshot.active().and_then(find).and_then(WorldObject::as_hero) {
        if ACTIVE_HERO.get() != Some(hero) {
            set_active_hero(hero);
        }
    }
    RAND_SEED.set(snapshot.seed());
    problems.extend(wrong_squares(&live));
    problems
}

/// Puts the units on the snapshot's squares. All that change theirs leave the grid before any is
/// placed: leaving clears a square, whoever stands there by then. Before `restore_unit`, since
/// leaving and placing clear a hero's action cost.
fn restore_squares(snapshot: &Snapshot, live: &BTreeMap<String, WorldObject>) {
    let mut moves = Vec::new();
    for block in &snapshot.blocks {
        // No `grid`: not a unit, or an obstacle in a replay recorded before its square was noted.
        let (Some(unit), Some(grid)) = (live.get(&block.name).and_then(|o| grid_unit(*o)), block.get("grid")) else { continue };
        // Off the grid then ("- -"): dead, or an enemy the game places when it appears.
        let square = || Some((grid.first()?.parse::<i32>().ok()?, grid.get(1)?.parse::<i32>().ok()?));
        let square = square().filter(|&(x, y)| in_grid(x, y));
        if on_grid(unit) == square {
            continue;
        }
        if on_grid(unit).is_some() {
            battle::unit_grid_remove(unit);
        }
        moves.extend(square.map(|(x, y)| (unit, x, y)));
    }
    for (unit, x, y) in moves {
        battle::unit_grid_place(unit, x, y, 0);
    }
}

/// The units in play whose squares on the grid don't hold them, as problems (one out of play, as
/// the first battle's `bt`, has a square but isn't on it).
fn wrong_squares(live: &BTreeMap<String, WorldObject>) -> Vec<String> {
    let Some(grid) = battle::GRID.get() else { return Vec::new() };
    let mut problems = Vec::new();
    for (name, object) in live {
        let Some(unit) = grid_unit(*object).filter(|unit| object.enabled().get() != 0 && unit.away().get() == 0) else { continue };
        let Some((x, y)) = on_grid(unit) else { continue };
        let side = match unit.exposed().get_checked().map(|size| size.get()) {
            Some(4) => 2,
            Some(9) => 3,
            _ => 1,
        };
        for (x, y) in (x..x + side).flat_map(|x| (y..y + side).map(move |y| (x, y))) {
            if grid.cell(x, y).is_some_and(|cell| cell.unit != Some(*object)) {
                problems.push(format!("{name}: square {x} {y} doesn't hold it"));
            }
        }
    }
    problems
}

/// True for a block of a unit dying at the snapshot: marked away by its death, with no health
/// left, its body not yet removed.
fn dying(block: &Block) -> bool {
    block.int("away").is_some_and(|away| away != 0) && block.int("var hp").is_some_and(|hp| hp <= 0) && block.int("deleted") == Some(0)
}

/// Puts a unit recorded dying at the last step of its death, the fade-out's end: its queue of
/// steps is not recorded, and without them the body would stay. The game's next tick removes it.
fn end_death(unit: Unit, block: &Block) {
    if dying(block) {
        let body = unit.character();
        body.opacity().set(1);
        body.fading().set(1);
    }
}

/// Writes the block's variables back, by their keys (`NAME@2` for a script's second variable of
/// a name: `variables` numbers them the same way).
fn restore_variables(object: WorldObject, block: &Block, problems: &mut Vec<String>, name: &str) {
    let mut wanted: BTreeMap<&str, &str> = block.props.iter().filter(|p| p.key[0] == "var" && p.key.len() == 2 && !p.value.is_empty()).map(|p| (p.key[1].as_str(), p.value[0].as_str())).collect();
    for (var, entry) in variables(object) {
        if let Some(value) = wanted.remove(var.as_str()) {
            if entry.value_type().get() != SCRIPT_STRING {
                if let Some(bits) = variable_bits(value) {
                    entry.value().set(bits);
                }
            }
        }
    }
    for var in wanted.keys() {
        problems.push(format!("{name}: no script variable {var}"));
    }
}

fn restore_unit(unit: Unit, block: &Block, find: &dyn Fn(&str) -> Option<WorldObject>, problems: &mut Vec<String>, name: &str) {
    let c = unit.character();
    let o = unit.object();
    let int = |key: &str| block.int(key);
    let second = |key: &str, i: usize| block.get(key).and_then(|w| w.get(i)).and_then(|v| v.parse::<i32>().ok());
    if let Some(v) = int("away") {
        unit.away().set(v as u32);
    }
    if let Some(v) = int("enabled") {
        o.enabled().set(v as u32);
    }
    if let Some(v) = int("deleted") {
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
        if let Some(v) = int(key) {
            set(v);
        }
    }
    if let Some(v) = second("poisoned", 1) {
        c.poisoned_too().set(v);
    }
    if let (Some(frozen), Some(tranquilized)) = (int("resists"), second("resists", 1)) {
        stun_resistance::set_resisted(unit, [frozen != 0, tranquilized != 0]);
    }
    if let Some(by) = block.get("attacker").and_then(|w| w.first()) {
        c.state_attacker().set(find(by).and_then(|o| Unit::of(o)).map(Unit::character));
    }
    if let Some(v) = int("acted") {
        unit.acted().set(v);
    }
    if let Some(v) = int("effects") {
        unit.effects_done().set(v as u32);
    }
    if let Some(v) = int("counter") {
        unit.counter_pending().set(v as u32);
    }
    if let Some(v) = int("heading") {
        unit.heading_to_points().set(v as u32);
    }
    if let (Some(p), Some(x), Some(y)) = (int("appear"), second("appear", 1), second("appear", 2)) {
        unit.appear_pending().set(p as u32);
        unit.appear_x().set(x);
        unit.appear_y().set(y);
    }
    if let (Some(hand), Some(armour)) = (block.get("hand").and_then(|w| w.first()), block.get("armour").and_then(|w| w.first())) {
        let item = |n: &str| if n == "-" { Some(None) } else { find(n).and_then(WorldObject::as_item).map(Some) };
        match (item(hand), item(armour)) {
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
        let first = |key: &str| block.get(key).and_then(|w| w.first());
        if let Some(v) = first("action_cost").and_then(|v| v.parse::<f32>().ok()) {
            hero.action_cost().set(v);
        }
        if let Some(v) = first("turn_record").and_then(|v| v.parse::<u32>().ok()) {
            hero.turn_record().set(v);
        }
        if let Some(v) = first("pending_experience").and_then(|v| v.parse::<u32>().ok()) {
            hero.pending_experience().set(v);
        }
        let skills: Vec<[i32; 3]> = block
            .props
            .iter()
            .filter(|p| p.key[0] == "skill" && p.key.len() == 2 && p.value.len() == 2)
            .map(|p| [p.key[1].parse().unwrap_or(0), p.value[0].parse().unwrap_or(0), p.value[1].parse().unwrap_or(0)])
            .collect();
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
/// object's property that differs, objects only in one of them (one marked deleted counts as
/// gone), and the battle-wide ones.
pub fn differences(recorded: &Snapshot, live: &Snapshot) -> Vec<String> {
    let mut out = Vec::new();
    if recorded.seed() != live.seed() {
        out.push(format!("seed {:#010x} (recorded {:#010x})", live.seed(), recorded.seed()));
    }
    if recorded.active() != live.active() {
        out.push(format!("active hero {:?} (recorded {:?})", live.active(), recorded.active()));
    }
    if let (Some(r), Some(l)) = (recorded.distractors(), live.distractors())
        && r != l
    {
        out.push(format!("distractors {l} (recorded {r})"));
    }
    if recorded.bestiary() != live.bestiary() {
        out.push("bestiary differs".into());
    }
    // An object marked deleted and one no longer listed are the same: the location's tick
    // removes a deleted object, a tick or more later (after a restore marks it, the enemies'
    // turn can begin first).
    let deleted = |b: &Block| b.int("deleted").is_some_and(|d| d != 0);
    for block in &recorded.blocks {
        let name = &block.name;
        let Some(now) = live.block(&block.kind, name) else {
            if !deleted(block) {
                out.push(format!("{} {name}: missing (recorded)", block.kind));
            }
            continue;
        };
        for p in block.props.iter().filter(|p| !p.is_string()) {
            match now.props.iter().find(|q| q.key == p.key) {
                Some(q) if q.value == p.value => {}
                Some(q) => out.push(format!("{name}: {} {} (recorded {} {})", p.key_text(), q.value_text(), p.key_text(), p.value_text())),
                None => out.push(format!("{name}: - (recorded {})", p.line())),
            }
        }
    }
    for block in &live.blocks {
        if recorded.block(&block.kind, &block.name).is_none() && !deleted(block) {
            out.push(format!("{} {}: not recorded", block.kind, block.name));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: &str = "point start\nseed 0x00000001\nactive Cole\nbestiary 3 0 0 0 0 0 0 0 0 1\n\
        hero Cole\n  grid 1 2\n  hand gun\n  var hp 10\n  var funcID 4\n  var funcID@2 5\n  var name \"s:Cole Sullivan\"\n\
        enemy spider\n  grid 5 5\n  var hp 60\n\
        item gun\n  id 3\n  owner Cole\n  var range 4\n\
        item bandage\n  id 7\n  owner Cole\n";

    #[test]
    fn values_read_back() {
        assert_eq!(variable_bits("f0.1"), Some(0.1f32.to_bits()));
        assert_eq!(variable_bits("-3"), Some(-3i32 as u32));
        assert_eq!(variable_bits("t7:0x1f"), Some(0x1f));
        assert_eq!(variable_bits("s:text"), None);
    }

    #[test]
    fn text_reads_back() {
        let base = Snapshot::parse(BASE);
        assert_eq!(Snapshot::parse(&base.text("test", None)), base);
        assert_eq!(base.block("hero", "Cole").and_then(|b| b.get("var name")), Some(&["s:Cole Sullivan".to_string()][..]));
        let files: String = base.base_files().into_iter().map(|(_, t)| t).collect();
        assert_eq!(Snapshot::parse(&files), base);
        assert_eq!(base.base_files().iter().map(|(f, _)| *f).collect::<Vec<_>>(), ["battle.txt", "heroes.txt", "enemies.txt", "items.txt", "objects.txt"]);
    }

    #[test]
    fn a_turn_holds_only_what_changed() {
        let base = Snapshot::parse(BASE);
        let mut now = base.clone();
        now.head[0] = Prop::new("point", ["2", "heroes"]);
        now.blocks[0].props[0] = Prop::new("grid", [1, 3]); // Cole walked
        now.blocks[0].props.push(Prop::new("skill 3", [2, 10])); // a new property
        now.blocks[1].props.retain(|p| p.key[0] != "grid"); // a property gone
        now.blocks.remove(3); // the bandage used up
        now.blocks.push(Block { kind: "enemy".into(), name: "Distractor".into(), props: vec![Prop::new("grid", [4, 4])], removed: vec![] });
        let d = delta(&base, &now);
        let text = d.text("turn 2 heroes", Some(&base));
        assert_eq!(
            text,
            "# Gorky 17 battle replay: turn 2 heroes (Runtime/Testing.md, \"Battle replays\")\npoint 2 heroes\nseed 0x00000001\n\
             gone item bandage\n# the heroes\nhero Cole\n  grid 1 3\n  skill 3 2 10\n\
             # the fighters that are not heroes\nenemy spider\n  - grid\n\
             enemy Distractor\n  # new: not in the base, every property\n  grid 4 4\n"
        );
        assert_eq!(expand(&base, &Snapshot::parse(&text)), now);
        assert_eq!(expand(&base, &delta(&base, &base)), base);
    }

    #[test]
    fn an_edit_can_be_a_block_added_at_the_end() {
        let base = Snapshot::parse(BASE);
        let turn = Snapshot::parse("point 2 heroes\nseed 0x00000002\nhero Cole\n  grid 1 3\nenemy spider\n  var hp 30\nhero Cole\n  var hp 9\n");
        let s = expand(&base, &turn);
        let cole = s.block("hero", "Cole").unwrap();
        assert_eq!((cole.get("grid"), cole.int("var hp"), cole.int("var funcID@2")), (Some(&["1".to_string(), "3".to_string()][..]), Some(9), Some(5)));
        assert_eq!(s.seed(), 2);
    }

    #[test]
    fn differences_name_the_changed_properties() {
        let a = Snapshot::parse("point 1 heroes\nseed 0x00000001\nhero Cole\n  grid 1 2\n  var hp 10\n  var ap 5\n  var name s:x\nitem gun\n  id 3\n");
        let b = Snapshot::parse("point 1 heroes\nseed 0x00000001\nhero Cole\n  grid 1 3\n  var hp 10\n  var ap 4\n  var name s:y\n");
        assert_eq!(differences(&a, &b), vec!["Cole: grid 1 3 (recorded grid 1 2)", "Cole: var ap 4 (recorded var ap 5)", "item gun: missing (recorded)"]);
        assert!(differences(&a, &a).is_empty());
    }

    #[test]
    fn a_dying_unit_is_away_without_health() {
        let dying_with = |props: &str| dying(&Snapshot::parse(&format!("enemy fang\n{props}")).blocks[0]);
        assert!(dying_with("  away 1\n  deleted 0\n  var hp 0\n"));
        assert!(!dying_with("  away 1\n  deleted 0\n  var hp 5\n")); // hidden by a cutscene
        assert!(!dying_with("  away 0\n  deleted 0\n  var hp 0\n"));
        assert!(!dying_with("  away 1\n  deleted 1\n  var hp 0\n"));
        assert!(!dying_with("  deleted 0\n  var hp 0\n")); // an obstacle of an older replay
    }

    #[test]
    fn a_deleted_object_counts_as_gone() {
        let a = Snapshot::parse("point 1 heroes\nseed 0x00000001\nitem gun\n  id 3\n");
        let b = Snapshot::parse("point 1 heroes\nseed 0x00000001\nitem gun\n  id 3\nitem vodka\n  id 7\n  deleted 1\n");
        assert!(differences(&a, &b).is_empty());
        assert!(differences(&b, &a).is_empty());
        let c = Snapshot::parse("point 1 heroes\nseed 0x00000001\nitem gun\n  id 3\nitem vodka\n  id 7\n  deleted 0\n");
        assert_eq!(differences(&a, &c), vec!["item vodka: not recorded"]);
    }
}

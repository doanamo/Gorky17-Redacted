//! save_repair.rs: `--repair-items "FRAME|turn;ACTION;ACTION..."` repairs the items of a loaded game at
//! that flipped frame with the game's own functions, for saves hurt by a bug (Runtime/Items.md, "Items
//! of heroes who leave or die"). A save made after it
//! (F5, quick_save.rs) keeps the result. Actions:
//!
//! - `give HERO`: every item HERO owns goes to the party's leader, the way `party.rs` does it
//!   when a hero leaves (for a hero who left before `party.rs` existed);
//! - `weapon SCRIPT OWNER`: a new weapon made from the item script SCRIPT (e.g.
//!   `cw_napalm_launcher.s`) for OWNER, by the handler of the game's script command `Weapon_New`
//!   (`script_weapon_new`, `f_004c2050`), which the game's own scripts use for the heroes' weapons
//!   (`Weapon_New("su_matches", "cw_matches.s", "Sullivan")` in `common/other.dat`): it loads the
//!   script's item, adds it to the level's objects, puts it in the bag (place 1) and sets the
//!   owner (`set_item_owner`). The new object is named `repair_<n>_<script>`;
//! - `equip SCRIPT OWNER`: the same, and the weapon is put into OWNER's hand as well (the hand's
//!   place and the hero's hand, then `hero_update_held`, f_0042b300), for repros that need a hero armed with
//!   a weapon the party does not have yet (a rocket launcher for the effects study);
//! - `ammo SCRIPT OWNER COUNT`: the same as `weapon`, with the item's count set (`ca_rockets.s`
//!   for the rocket launcher), by `script_item_new` (`f_004c1f20`);
//! - `replace ITEM ID COUNT`: the item object ITEM is taken away (marked deleted, as `delete`)
//!   and COUNT added to its owner's stack of the item id ID instead (the first undeleted one
//!   in the level's list; owner names compared in any case, as items record `trantigne` and
//!   stacks `Trantigne`). Nothing is done when ITEM is in a hand or its owner has no such
//!   stack. For saves with the observatory's second Stun Gun (`RepairSaveStunGun.sh`:
//!   `replace 03mob_shocker01 78 5`, darts are id 78; stun_guns.rs);
//! - `scriptlet NAME`: starts the game's scriptlet NAME (e.g. `city-macfadden_death_B`, `port-out bt`), as the
//!   script command `StartScriptlet` does (its handler `f_004bf560` calls `start_scriptlet`
//!   `f_00478e20`): a repro shortcut to a cutscene;
//! - `run NAME FUNCTION [TEXT ...]`: runs FUNCTION of the script of the level's object NAME, with
//!   text arguments: `run end_of_bridge UseItem decha Sullivan` is the plank used at its place in
//!   the port (ReproRestoredLines.sh);
//! - `delete NAME`: marks the level's object NAME deleted, as the scriptlet command DELETEOBJECT
//!   does (MacFadden's death cutscene ends with it), and the location's tick then removes it
//!   through `world_object_remove`: a repro shortcut to a hero's death (ReproMacFadden.sh) or to
//!   an item lost (a hero's ammo stack, `su_am_rifle`: ReproChest.sh);
//! - `enable NAME`: puts the level's object NAME in play, as the script command EnableObject
//!   does (02_serwers enables MacFadden when the party meets her, before she joins);
//! - `leave HERO`: HERO leaves the party, as the script command `SETHERO(HERO, 0)` does: the
//!   party flag set, then `party_refresh` (ReproParty.sh); `join HERO` the other way, as
//!   `SETHERO(HERO, 1)` (ReproMacFadden.sh: MacFadden in the party before she dies);
//! - `state NAME KIND`: starts the state KIND on the level's fighter NAME by the game's own
//!   `fighter_start_state` (`f_004900f0`), as a hit with a weapon that has it does (2 frozen,
//!   4 flammable, 6 tranquilized; the fighter's resistance can refuse it): ReproFreeze.sh;
//! - `burn X Y`: sets the 3 × 3 tiles around tile X, Y of the battle's grid burning for three
//!   rounds, as a hit of the Napalm Launcher does (ground_fire.rs);
//! - `scorch X Y`: leaves an explosion's mark on tile X, Y of the battle's grid, without the
//!   explosion (scorch.rs);
//! - `bleed X Y`: blood over tile X, Y as from a hit (render/blood.rs), without one;
//!   `bleed NAME`: from the level's fighter NAME, as much as a hit on it spills;
//! - `level HERO LEVEL [HITS]`: sets HERO's level with the weapon in its hand by the game's own
//!   `hero_set_weapon_level` (`f_0048fe30`), as the heroes' set-up does for their starting
//!   weapons, and the hits it has landed with it (`WeaponSkill::hits`, unchanged without HITS):
//!   a test of weapon levels past 10 (`TestRuntime.sh cards`, weapon_levels.rs);
//! - `experience HERO SHORT`: HERO's experience set SHORT points below what its next level
//!   needs (`hero_level_experience`), so the experience of a hit in the battle that follows
//!   raises its level (`hero_add_experience` after the attack) and opens the level-up screen:
//!   the level-up in `TestRuntime.sh levelup`;
//! - `health NAME MAX`: if the maximum health of the level's character NAME lies on the chain
//!   MAX makes when the enemies' extra health scales it (×1.3, rounded up to tens:
//!   `enemy_health::scaled`; 100, 130, 170, …), it is set back to MAX and the health in
//!   proportion; any other maximum is left as it is. For saves from builds that scaled characters
//!   who were not enemies in every battle (`RepairSaveHealth.sh` runs it for every `.hro`
//!   character with its file's `max_hp`).
//!
//! Prints `gorky17: repair: ...` lines.

use bridge::battle::{GRID, grid_tile_ignite};
use bridge::effects::BurningGround;
use bridge::heroes::{fighter_start_state, hero_level_experience, hero_set_weapon_level, hero_update_held};
use bridge::items::{PLACE_BAG, PLACE_HAND};
use bridge::script::{ScriptArgs, script_item_new, script_weapon_new, start_scriptlet};
use bridge::world::objects;
use bridge::GameStr;
use std::sync::Mutex;

#[derive(Debug, PartialEq)]
pub enum Action {
    Give(String),
    Weapon(String, String),
    Equip(String, String),
    Ammo(String, String, u32),
    Replace(String, u32, u32),
    Scriptlet(String),
    Run(String, String, Vec<String>),
    Delete(String),
    Leave(String),
    Join(String),
    Enable(String),
    State(String, u32),
    Burn(i32, i32),
    Scorch(i32, i32),
    Bleed(i32, i32),
    Wound(String),
    Level(String, i32, Option<i32>),
    Health(String, i32),
    Experience(String, u32),
}

/// When the actions are carried out.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum When {
    /// After this flipped frame.
    Frame(u32),
    /// As the first heroes' turn starts (`turn`), before an input script's `wait turn` goes on.
    Turn,
}

/// The parsed option: when, and its actions (None if it does not parse).
pub fn parse(text: &str) -> Option<(When, Vec<Action>)> {
    let mut parts = text.split(';').map(str::trim).filter(|p| !p.is_empty());
    let when = match parts.next()? {
        "turn" => When::Turn,
        frame => When::Frame(frame.parse().ok()?),
    };
    let actions = parts
        .map(|p| match p.split_whitespace().collect::<Vec<_>>().as_slice() {
            ["give", hero] => Some(Action::Give(hero.to_string())),
            ["weapon", script, owner] => Some(Action::Weapon(script.to_string(), owner.to_string())),
            ["equip", script, owner] => Some(Action::Equip(script.to_string(), owner.to_string())),
            ["ammo", script, owner, count] => Some(Action::Ammo(script.to_string(), owner.to_string(), count.parse().ok()?)),
            ["replace", item, id, count] => Some(Action::Replace(item.to_string(), id.parse().ok()?, count.parse().ok()?)),
            ["scriptlet", name @ ..] if !name.is_empty() => Some(Action::Scriptlet(name.join(" "))),
            ["run", name, function, args @ ..] => Some(Action::Run(name.to_string(), function.to_string(), args.iter().map(|a| a.to_string()).collect())),
            ["delete", name] => Some(Action::Delete(name.to_string())),
            ["leave", hero] => Some(Action::Leave(hero.to_string())),
            ["join", hero] => Some(Action::Join(hero.to_string())),
            ["enable", name] => Some(Action::Enable(name.to_string())),
            ["state", name, kind] => Some(Action::State(name.to_string(), kind.parse().ok()?)),
            ["burn", x, y] => Some(Action::Burn(x.parse().ok()?, y.parse().ok()?)),
            ["scorch", x, y] => Some(Action::Scorch(x.parse().ok()?, y.parse().ok()?)),
            ["bleed", x, y] => Some(Action::Bleed(x.parse().ok()?, y.parse().ok()?)),
            ["bleed", name] => Some(Action::Wound(name.to_string())),
            ["level", hero, level] => Some(Action::Level(hero.to_string(), level.parse().ok()?, None)),
            ["health", name, max] => Some(Action::Health(name.to_string(), max.parse().ok()?)),
            ["experience", hero, short] => Some(Action::Experience(hero.to_string(), short.parse().ok()?)),
            ["level", hero, level, hits] => Some(Action::Level(hero.to_string(), level.parse().ok()?, Some(hits.parse().ok()?))),
            _ => None,
        })
        .collect::<Option<Vec<_>>>()?;
    Some((when, actions))
}

/// Done once per run.
static DONE: Mutex<bool> = Mutex::new(false);

pub fn run(actions: &[Action]) {
    {
        let mut done = DONE.lock().unwrap();
        if *done {
            return;
        }
        *done = true;
    }
    for (n, action) in actions.iter().enumerate() {
        match action {
            Action::Give(name) => {
                let (Some(hero), Some(leader)) = (crate::game::items::party::hero_named(name), crate::game::items::party::leader()) else {
                    eprintln!("gorky17: repair: give {name}: no such hero or no leader");
                    continue;
                };
                let (moved, merged) = crate::game::items::party::give_items(hero, leader);
                eprintln!("gorky17: repair: {name}: {moved} items to the leader, {merged} ammo stacks added to theirs");
            }
            Action::Weapon(script, owner) | Action::Equip(script, owner) | Action::Ammo(script, owner, _) => {
                let ammo = if let Action::Ammo(_, _, count) = action { Some(*count) } else { None };
                let stem = script.trim_end_matches(".s");
                let strings = [format!("repair_{n}_{stem}"), script.clone(), owner.clone()];
                let Some(args) = ScriptArgs::allocate(4) else {
                    eprintln!("gorky17: repair: no guest memory");
                    return;
                };
                for (i, s) in strings.iter().enumerate() {
                    let Some(text) = GameStr::lasting(s.as_bytes()) else { return };
                    args.arg(i as u32).set_string(text);
                }
                match ammo {
                    // `script_item_new` with the count as a fourth argument.
                    Some(count) => {
                        args.arg(3).set_integer(count);
                        script_item_new(args);
                    }
                    // No fourth argument (a count).
                    None => {
                        script_weapon_new(args);
                        crate::game::battle::hero_weapon_damage::set_all();
                        crate::game::items::bomb_damage::set_all();
                    }
                }
                eprintln!("gorky17: repair: new {script} for {owner}");
                if matches!(action, Action::Equip(..)) {
                    equip(&strings[0], owner);
                }
            }
            Action::Replace(name, id, count) => replace(name, *id, *count),
            Action::Scriptlet(name) => {
                let Some(text) = GameStr::lasting(name.as_bytes()) else { return };
                start_scriptlet(text);
                eprintln!("gorky17: repair: scriptlet {name} started");
            }
            Action::Run(name, function, texts) => {
                let Some(script) = objects(100_000).find(|o| o.is_named(name.as_bytes())).and_then(|o| o.script().get()) else {
                    eprintln!("gorky17: repair: {name}: no such object with a script");
                    continue;
                };
                let (Some(function_name), Some(args)) = (GameStr::lasting(function.as_bytes()), ScriptArgs::allocate(texts.len() as u32 + 1)) else { return };
                for (i, text) in texts.iter().enumerate() {
                    let Some(text) = GameStr::lasting(text.as_bytes()) else { return };
                    args.arg(i as u32).set_string(text);
                }
                script.run(function_name, args);
                eprintln!("gorky17: repair: {name}: {function} run");
            }
            Action::Delete(name) | Action::Enable(name) => match objects(100_000).find(|o| o.is_named(name.as_bytes())) {
                Some(object) if matches!(action, Action::Delete(_)) => {
                    object.deleted().set(1);
                    eprintln!("gorky17: repair: {name} marked deleted");
                }
                Some(object) => {
                    object.enabled().set(1);
                    eprintln!("gorky17: repair: {name} enabled");
                }
                None => eprintln!("gorky17: repair: {name}: no such object"),
            },
            Action::State(name, kind) => match objects(100_000).find(|o| o.is_named(name.as_bytes())).and_then(|o| o.as_character()) {
                Some(fighter) => {
                    let started = fighter_start_state(fighter, *kind, 0) != 0;
                    eprintln!("gorky17: repair: {name}: state {kind} {}", if started { "started" } else { "refused" });
                }
                None => eprintln!("gorky17: repair: {name}: no such character"),
            },
            Action::Burn(x, y) => match GRID.get() {
                Some(grid) => {
                    let tiles: Vec<_> = (y - 1..=y + 1).flat_map(|y| (x - 1..=x + 1).map(move |x| (x, y))).filter(|&(x, y)| grid.cell(x, y).is_some()).collect();
                    tiles.iter().for_each(|&(x, y)| grid_tile_ignite(grid, x, y));
                    BurningGround::make();
                    eprintln!("gorky17: repair: {} tiles burn around {x}, {y}", tiles.len());
                }
                None => eprintln!("gorky17: repair: no battle to burn {x}, {y} in"),
            },
            Action::Scorch(x, y) => {
                let done = crate::render::scorch::test_mark(*x, *y);
                eprintln!("gorky17: repair: {} at {x}, {y}", if done { "a scorch mark" } else { "no scorch mark" });
            }
            Action::Bleed(x, y) => {
                let done = crate::render::blood::test_hit(*x, *y);
                eprintln!("gorky17: repair: {} at {x}, {y}", if done { "blood" } else { "no blood" });
            }
            Action::Wound(name) => match objects(100_000).find(|o| o.is_named(name.as_bytes())).and_then(|o| o.as_character()) {
                Some(who) => {
                    let done = crate::render::blood::test_wound(who);
                    eprintln!("gorky17: repair: {name}: {}", if done { "blood" } else { "no blood" });
                }
                None => eprintln!("gorky17: repair: {name}: no such character"),
            },
            Action::Leave(name) | Action::Join(name) => {
                // The party flag: 0 in the party, 1 not.
                let (flag, done) = if matches!(action, Action::Join(_)) { (0, "joined") } else { (1, "left") };
                match crate::game::items::party::hero_named(name) {
                    Some(hero) if crate::game::items::party::flag(hero) != flag => {
                        if let Some(var) = hero.party_flag().get() {
                            var.set(flag);
                        }
                        bridge::heroes::party_refresh();
                        eprintln!("gorky17: repair: {name} {done} the party");
                    }
                    _ => eprintln!("gorky17: repair: {name}: no such hero, or {done} the party already"),
                }
            }
            Action::Level(name, level, hits) => match crate::game::items::party::hero_named(name).and_then(|h| h.hand().get().map(|w| (h, w))) {
                Some((hero, weapon)) => {
                    hero_set_weapon_level(hero, weapon.id().get(), *level);
                    if let (Some(hits), Some(entry)) = (hits, crate::game::battle::weapon_levels::entry(hero, weapon.id().get())) {
                        entry.hits().set(*hits);
                    }
                    eprintln!("gorky17: repair: {name}: level {level} with {}", weapon.object().name_text());
                }
                None => eprintln!("gorky17: repair: level {name}: no such hero, or nothing in its hand"),
            },
            Action::Experience(name, short) => {
                let hero = crate::game::items::party::hero_named(name);
                match hero.and_then(|h| Some((h, h.experience().get_checked()?, h.level().get_checked()?))) {
                    Some((hero, experience, level)) => {
                        let next = hero_level_experience(hero, level.get());
                        experience.set(next.saturating_sub(*short));
                        eprintln!("gorky17: repair: {name}: experience {} ({short} short of level {})", experience.get(), level.get() + 1);
                    }
                    None => eprintln!("gorky17: repair: experience {name}: no such hero"),
                }
            }
            Action::Health(name, file_max) => {
                let fighter = objects(100_000).find(|o| o.is_named(name.as_bytes())).and_then(|o| o.as_character());
                match fighter.and_then(|f| Some((f.health().get_checked()?, f.max_health().get_checked()?))) {
                    Some((health, max)) if raised_from(max.get(), *file_max) => {
                        let (old_health, old_max) = (health.get(), max.get());
                        let new_health = in_proportion(old_health, old_max, *file_max);
                        health.set(new_health);
                        max.set(*file_max);
                        eprintln!("gorky17: repair: health {name} {old_health}/{old_max} -> {new_health}/{file_max}");
                    }
                    Some((_, max)) => eprintln!("gorky17: repair: health {name}: {} kept", max.get()),
                    None => eprintln!("gorky17: repair: health {name}: no such character"),
                }
            }
        }
    }
}

/// Whether `max` is `file_max` scaled one or more times by the enemies' extra health's default.
fn raised_from(max: i32, file_max: i32) -> bool {
    let mut value = file_max;
    while value > 0 && value < max {
        value = crate::game::battle::enemy_health::scaled(value, 1.3);
        if value == max {
            return true;
        }
    }
    false
}

/// Health `health` of `max` as health of `new_max`, rounded up, from 0 to `new_max`.
fn in_proportion(health: i32, max: i32, new_max: i32) -> i32 {
    if health <= 0 || max <= 0 {
        return 0;
    }
    let scaled = (health as i64 * new_max as i64 + max as i64 - 1) / max as i64;
    (scaled as i32).clamp(1, new_max)
}

/// `replace ITEM ID COUNT` (see the top of the file).
fn replace(name: &str, id: u32, count: u32) {
    let Some(item) = objects(100_000).find(|o| o.is_named(name.as_bytes())).and_then(|o| o.as_item()) else {
        eprintln!("gorky17: repair: replace {name}: no such item");
        return;
    };
    if item.place().get_checked().is_some_and(|place| place.get() == PLACE_HAND) {
        eprintln!("gorky17: repair: replace {name}: in a hero's hand, kept (put it in the bag and save first)");
        return;
    }
    let Some(owner) = item.owner().get_checked().map(|owner| owner.to_bytes()) else {
        eprintln!("gorky17: repair: replace {name}: no owner, kept");
        return;
    };
    let owner_text = String::from_utf8_lossy(&owner).into_owned();
    let stack = objects(100_000).filter_map(|o| o.as_item()).find(|stack| {
        stack.id().get() == id
            && stack.deleted().get() == 0
            && stack.owner().get_checked().is_some_and(|o| o.to_bytes().eq_ignore_ascii_case(&owner))
    });
    let Some(stack_count) = stack.and_then(|stack| stack.count().get_checked()) else {
        eprintln!("gorky17: repair: replace {name}: {owner_text} has no stack of item {id}, kept");
        return;
    };
    let old = stack_count.get();
    stack_count.set(old + count);
    item.deleted().set(1);
    eprintln!("gorky17: repair: {name} of {owner_text} deleted, their stack of item {id}: {old} -> {}", old + count);
}

/// Puts the item object named `name` into the hand of the hero `owner` (as party.rs).
fn equip(name: &str, owner: &str) {
    let Some(hero) = crate::game::items::party::hero_named(owner) else {
        eprintln!("gorky17: repair: equip: no hero {owner}");
        return;
    };
    let Some(item) = objects(100_000).filter_map(|o| o.as_item()).find(|i| i.object().is_named(name.as_bytes())) else {
        eprintln!("gorky17: repair: equip: no object {name}");
        return;
    };
    // The weapon held before goes back to the bag, as the game's own swap does (item_list.rs),
    // so it does not stay in the hand's place with nothing there.
    if let Some(held) = hero.hand().get().filter(|&h| h != item) {
        if let Some(place) = held.place().get() {
            place.set(PLACE_BAG);
        }
    }
    if let Some(place) = item.place().get() {
        place.set(PLACE_HAND);
    }
    hero.hand().set(Some(item));
    hero_update_held(hero);
    eprintln!("gorky17: repair: {name} equipped by {owner}");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repair_option_parses() {
        assert_eq!(
            parse("380; give bt; weapon cw_matches.s Sullivan"),
            Some((When::Frame(380), vec![Action::Give("bt".into()), Action::Weapon("cw_matches.s".into(), "Sullivan".into())]))
        );
        assert_eq!(parse("600;replace 03mob_shocker01 78 5"), Some((When::Frame(600), vec![Action::Replace("03mob_shocker01".into(), 78, 5)])));
        assert_eq!(parse("600;replace 03mob_shocker01 darts 5"), None);
        assert_eq!(parse("400; scriptlet city-macfadden_death_B"), Some((When::Frame(400), vec![Action::Scriptlet("city-macfadden_death_B".into())])));
        assert_eq!(parse("400; scriptlet port-out bt"), Some((When::Frame(400), vec![Action::Scriptlet("port-out bt".into())])));
        assert_eq!(
            parse("1000;equip cw_rocket_launcher.s Sullivan;ammo ca_rockets.s Sullivan 5"),
            Some((When::Frame(1000), vec![Action::Equip("cw_rocket_launcher.s".into(), "Sullivan".into()), Action::Ammo("ca_rockets.s".into(), "Sullivan".into(), 5)]))
        );
        assert_eq!(parse("1000;state 01b_sfinks 2"), Some((When::Frame(1000), vec![Action::State("01b_sfinks".into(), 2)])));
        assert_eq!(parse("1000;burn 5 23"), Some((When::Frame(1000), vec![Action::Burn(5, 23)])));
        assert_eq!(parse("1000;scorch 5 23"), Some((When::Frame(1000), vec![Action::Scorch(5, 23)])));
        assert_eq!(parse("1000;bleed 5 23"), Some((When::Frame(1000), vec![Action::Bleed(5, 23)])));
        assert_eq!(parse("1000;bleed cole"), Some((When::Frame(1000), vec![Action::Wound("cole".into())])));
        assert_eq!(parse("1000;level Sullivan 13"), Some((When::Frame(1000), vec![Action::Level("Sullivan".into(), 13, None)])));
        assert_eq!(parse("1000;level Sullivan 12 44"), Some((When::Frame(1000), vec![Action::Level("Sullivan".into(), 12, Some(44))])));
        assert_eq!(parse("1000;health bt 100"), Some((When::Frame(1000), vec![Action::Health("bt".into(), 100)])));
        assert_eq!(parse("380;fly bt"), None);
        assert_eq!(parse("turn;give bt"), Some((When::Turn, vec![Action::Give("bt".into())])));
        assert_eq!(parse("x;give bt"), None);
    }

    #[test]
    fn only_a_scaled_maximum_goes_back() {
        assert!(raised_from(670, 100) && raised_from(390, 95) && raised_from(260, 150) && raised_from(130, 100));
        assert!(!raised_from(100, 100) && !raised_from(140, 100) && !raised_from(90, 100));
        assert_eq!(in_proportion(490, 670, 100), 74);
        assert_eq!(in_proportion(1, 670, 100), 1);
        assert_eq!(in_proportion(0, 670, 100), 0);
    }
}

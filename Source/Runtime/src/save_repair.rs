//! save_repair.rs: `--repair-items "FRAME;ACTION;ACTION..."` repairs the items of a loaded game at
//! that flipped frame with the game's own functions, for saves hurt by a bug (the user's
//! playthrough, 2026-11-17: Source/Runtime/RESULTS.md, "Missing weapons"). A save made after it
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
//! - `scriptlet NAME`: starts the game's scriptlet NAME (e.g. `city-macfadden_death_B`), as the
//!   script command `StartScriptlet` does (its handler `f_004bf560` calls `start_scriptlet`
//!   `f_00478e20`): a repro shortcut to a cutscene (ReproMacFadden.sh).
//!
//! Prints `gorky17: repair: ...` lines.

use crate::call_guest;
use crate::cpu::{Cpu, wr8, wr32};
use std::sync::Mutex;

/// `script_weapon_new` (f_004c2050): cdecl, (the script command's arguments: 8-byte entries
/// {type, value}, type 4 a string pointer).
const WEAPON_NEW: u32 = 0x004c_2050;
/// `start_scriptlet` (f_00478e20): cdecl, (the scriptlet's name).
const START_SCRIPTLET: u32 = 0x0047_8e20;
/// `operator new` (f_00402950): cdecl, (size) -> a block of the game's heap.
const NEW: u32 = 0x0040_2950;
const STRING: u32 = 4;

#[derive(Debug, PartialEq)]
pub enum Action {
    Give(String),
    Weapon(String, String),
    Scriptlet(String),
}

/// The parsed option: the frame and its actions (None if it does not parse).
pub fn parse(text: &str) -> Option<(u32, Vec<Action>)> {
    let mut parts = text.split(';').map(str::trim).filter(|p| !p.is_empty());
    let frame = parts.next()?.parse().ok()?;
    let actions = parts
        .map(|p| match p.split_whitespace().collect::<Vec<_>>().as_slice() {
            ["give", hero] => Some(Action::Give(hero.to_string())),
            ["weapon", script, owner] => Some(Action::Weapon(script.to_string(), owner.to_string())),
            ["scriptlet", name] => Some(Action::Scriptlet(name.to_string())),
            _ => None,
        })
        .collect::<Option<Vec<_>>>()?;
    Some((frame, actions))
}

/// Done once per run.
static DONE: Mutex<bool> = Mutex::new(false);

/// A string in the game's heap (kept: the game may hold on to it).
fn guest_string(c: &mut Cpu, s: &str) -> u32 {
    let a = call_guest(c, NEW, &[s.len() as u32 + 1]);
    for (k, b) in s.bytes().chain([0]).enumerate() {
        wr8(a + k as u32, b);
    }
    a
}

pub fn run(c: &mut Cpu, actions: &[Action]) {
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
                let (Some(hero), Some(leader)) = (crate::party::hero_named(c, name), crate::party::leader(c)) else {
                    eprintln!("gorky17: repair: give {name}: no such hero or no leader");
                    continue;
                };
                let (moved, merged) = crate::party::give_items(c, hero, leader);
                eprintln!("gorky17: repair: {name}: {moved} items to the leader, {merged} ammo stacks added to theirs");
            }
            Action::Weapon(script, owner) => {
                let stem = script.trim_end_matches(".s");
                let args = call_guest(c, NEW, &[0x20]);
                let strings = [format!("repair_{n}_{stem}"), script.clone(), owner.clone()];
                for (i, s) in strings.iter().enumerate() {
                    let p = guest_string(c, s);
                    wr32(args + 8 * i as u32, STRING);
                    wr32(args + 8 * i as u32 + 4, p);
                }
                wr32(args + 0x18, 0); // no fourth argument (a count)
                call_guest(c, WEAPON_NEW, &[args]);
                eprintln!("gorky17: repair: new {script} for {owner}");
            }
            Action::Scriptlet(name) => {
                let p = guest_string(c, name);
                call_guest(c, START_SCRIPTLET, &[p]);
                eprintln!("gorky17: repair: scriptlet {name} started");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repair_option_parses() {
        assert_eq!(
            parse("380; give bt; weapon cw_matches.s Sullivan"),
            Some((380, vec![Action::Give("bt".into()), Action::Weapon("cw_matches.s".into(), "Sullivan".into())]))
        );
        assert_eq!(parse("400; scriptlet city-macfadden_death_B"), Some((400, vec![Action::Scriptlet("city-macfadden_death_B".into())])));
        assert_eq!(parse("380;fly bt"), None);
        assert_eq!(parse("x;give bt"), None);
    }
}

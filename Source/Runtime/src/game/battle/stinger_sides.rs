//! stinger_sides.rs: in the Stinger's battle the heroes start near the camera and the Stinger at
//! the far end, and its Long Attack works in every direction. `--no-swap-stinger-sides` keeps the
//! original's squares and attack.
//!
//! **The original** (`Datamine.md`, "Combat encounters"): the heroes come from the south-west and
//! the cutscene shows the Stinger jump from the fence in the north-east, but the battle's `.lev`
//! puts them the other way round: its `restore` places each fighter with `PlaceActor(name, x, y)`,
//! the heroes in rows 2-4, the far end, and the Stinger in row 12, near the camera.
//!
//! **The hook** (on `script_preprocess_file`, in front of enemy_damage.rs): when the battle's
//! `.lev` is read, the rows in those lines are mirrored in the script text (the grid has 17 rows,
//! and the Stinger covers three from its own up), so everyone keeps their column and their
//! distance from the others. The game turns the two sides to face each other by itself. Prints
//! `gorky17: stinger sides: …` with what it did.
//!
//! **The camera** (in `camera_centre_party`'s move, which holds it on the party every tick from the
//! battle's opening to the end of its dialogue): from the original's places it shows the Stinger
//! too. From the swapped ones the Stinger is above the picture while the heroes talk of its stare
//! and its eyes, so the camera is held higher, at the Stinger's height or the map's top, which
//! keeps the heroes in the picture. The first turn starts from there.
//!
//! **The Long Attack** (`Runtime/EnemyAI.md`, "The Stinger's battle"): the blast that tranquilizes
//! has a hit shape for each of its four directions, and only the one up the rows, toward the
//! original's heroes, has any tiles; aimed another way it hits nothing, so the planner never picks
//! it. From the far end the Stinger would be left with its Short Attack. Before `weapon_reach`,
//! which the planner and the attack both go through, all its reach steps get that one shape, as
//! the game's other blasts have it.

use super::group_camera::CENTRE_Y;
use bridge::items::{Item, STINGER_LONG_KIND};
use bridge::script::{script_preprocess_file, script_text};
use bridge::world::objects;
use bridge::{Flow, GameStr};

/// The battle's level script, as the hook gets it: a location's own file is named with its
/// location after a `?`.
const LEVEL: &[u8] = b"03__museum_stinger.lev?03__museum_stinger";

/// The placements, each with its replacement.
const EDITS: [(&str, &str); 6] = [
    ("PlaceActor(\"Sullivan\",3,3,0);", "PlaceActor(\"Sullivan\",3,13,0);"),
    ("PlaceActor(\"Ovitz\",3,4,0);", "PlaceActor(\"Ovitz\",3,12,0);"),
    ("PlaceActor(\"Trantigne\",4,3,0);", "PlaceActor(\"Trantigne\",4,13,0);"),
    ("PlaceActor(\"MacFadden\",1,2,0);", "PlaceActor(\"MacFadden\",1,14,0);"),
    ("PlaceActor(\"Medusa\",6,3,0);", "PlaceActor(\"Medusa\",6,13,0);"),
    ("PlaceActor(\"stinger\",3,12);", "PlaceActor(\"stinger\",3,2);"),
];

/// The most reach steps a pattern is read for (the Long Attack has 16).
const MOST_STEPS: i32 = 1000;

/// `text` with every edit made once, or None when a line to change is missing.
fn edited(text: &[u8]) -> Option<Vec<u8>> {
    let mut text = text.to_vec();
    for (old, new) in EDITS {
        let at = text.windows(old.len()).position(|w| w == old.as_bytes())?;
        text.splice(at..at + old.len(), new.bytes());
    }
    Some(text)
}

/// Hook on `script_preprocess_file`: the battle's level script gets the swapped squares; any
/// other file is left to the next hook.
pub fn preprocess(file: GameStr, found: u32) -> Flow {
    // The path is dropped here: a game exception in the call below can jump over this frame
    // (Tools/Recompiler/Design.md, section 15), so nothing that needs dropping lives across it.
    if !crate::state().swap_stinger_sides || !file.to_bytes().trim_ascii().eq_ignore_ascii_case(LEVEL) {
        return Flow::RunOriginal;
    }
    let Some(text) = script_text() else {
        return Flow::RunOriginal;
    };
    let start = text.len();
    script_preprocess_file::original(file, found);
    let whole = text.to_bytes();
    let Some(tail) = whole.get(start..).and_then(edited) else {
        eprintln!("gorky17: stinger sides: the battle's script has changed, kept its squares");
        return Flow::Done(());
    };
    let new = [&whole[..start], &tail[..]].concat();
    text.set(&new);
    if text.len() == new.len() {
        eprintln!("gorky17: stinger sides: the heroes start near the camera, the Stinger at the far end");
    } else {
        text.set(&whole);
        eprintln!("gorky17: stinger sides: no room in the script text, kept the battle's squares");
    }
    Flow::Done(())
}

/// The camera is held on the party, at the place `to`: where it goes instead, in this battle high
/// enough to have the Stinger in the picture.
pub fn opening(to: (i32, i32)) -> (i32, i32) {
    if !crate::state().swap_stinger_sides {
        return to;
    }
    let stinger = objects(5000).find(|object| object.is_named(b"stinger")).and_then(|object| object.as_character());
    match stinger.and_then(|stinger| stinger.map_point()) {
        Some((_, y)) => (to.0, to.1.min((y - CENTRE_Y as i32).max(0))),
        None => to,
    }
}

/// Before `weapon_reach`: every direction of the Stinger's Long Attack gets the hit shape that has
/// tiles. The pattern stays changed, so only the first call changes it.
pub fn reach(weapon: Item) {
    if !crate::state().swap_stinger_sides || weapon.attack_kind().get_checked().is_none_or(|kind| kind.get() != STINGER_LONG_KIND) {
        return;
    }
    let mut changed = 0;
    for step in (0..weapon.reach_step_count().get().clamp(0, MOST_STEPS) as u32).map(|i| weapon.reach_step(i)) {
        if step.shape().get() != 0 {
            step.shape().set(0);
            changed += 1;
        }
    }
    if changed > 0 {
        eprintln!("gorky17: stinger sides: {changed} reach steps of the Long Attack given its blast");
    }
}

#[cfg(test)]
mod tests {
    use super::{EDITS, edited};

    #[test]
    fn moves_everyone_or_no_one() {
        let level = EDITS.map(|(old, _)| old).join("\r\n");
        assert_eq!(edited(level.as_bytes()), Some(EDITS.map(|(_, new)| new).join("\r\n").into_bytes()));
        assert_eq!(edited(EDITS[0].0.as_bytes()), None);
    }
}

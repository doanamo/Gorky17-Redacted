//! stun_guns.rs: the museum observatory's chest holds its Stun Gun only for a party that has
//! none; a party that already has one finds a stack of darts there instead. Two stun guns let
//! two heroes stun the same enemies every turn, which with Medusa's tranquilizing attack keeps
//! a battle's enemies stunned throughout. `--no-stun-gun-darts` keeps the chest's Stun Gun.
//!
//! **The original** (`Datamine.md`, "Weapons"): the game has two Stun Guns, one in the port
//! chief's safe (`01_port_chief`, `sejf_are.are`) and one in a chest of the museum observatory
//! (`03_museum_observator`, `box01_observatory_itm.itm`). The chest's script names its rows in
//! `init` (`itm_1` = "03mob_shocker01", the instance names of a row joined by commas) and makes
//! the items in `post_init_box` (`Weapon_New("03mob_shocker01","cw_shocker.s")`).
//!
//! **The hook** (on `script_preprocess_file`, in front of enemy_damage.rs): when the chest's
//! script is read and a hero of the party owns a Stun Gun, the two lines are rewritten in the
//! script text after the original appends them: the row becomes "03mob_darts1" and the item
//! `Item_New("03mob_darts1","ca_darts.s")`, one stack of 5 darts like every other in the game.
//! The heroes and their items are objects of the level already when its chest is made
//! (`Runtime/Items.md`, "The observatory's Stun Gun"). Prints `gorky17: stun guns: …` with what it did.
//!
//! **Loading a save** (`load_game`, hooked to know when it runs) compiles the chest's script
//! again, as every object's of every location in the save, while the object list holds no
//! heroes; the chest's items then come from the save, not from `post_init_box`. So the hook
//! leaves the chest alone and says nothing then.

use std::sync::atomic::{AtomicBool, Ordering};

use bridge::items::STUN_GUN;
use bridge::menu::load_game;
use bridge::script::{script_preprocess_file, script_text};
use bridge::world::objects;
use bridge::{Flow, GameStr};

use super::party;

/// A save is being loaded (inside `load_game`).
static LOADING: AtomicBool = AtomicBool::new(false);

/// The chest's script file, as the hook gets it: a location's own file is named with its
/// location after a `?` (an included template without).
const CHEST: &[u8] = b"box01_observatory_itm.itm?03_museum_observator";

/// The chest's lines that change, each with its replacement.
const EDITS: [(&str, &str); 2] = [
    ("itm_1 = \"03mob_shocker01\";", "itm_1 = \"03mob_darts1\";"),
    ("Weapon_New(\"03mob_shocker01\",\"cw_shocker.s\");", "Item_New(\"03mob_darts1\",\"ca_darts.s\");"),
];

/// Whether a hero of the party owns a Stun Gun (one used up and marked deleted does not count,
/// nor one a hero who left the party took along). The heroes are judged by their party flag:
/// the party list itself is rebuilt only after the level's objects are made.
fn party_has_stun_gun() -> bool {
    let party: Vec<Vec<u8>> =
        party::heroes().into_iter().filter(|&hero| party::flag(hero) == 0).filter_map(|hero| hero.name()).map(|name| name.to_bytes()).collect();
    objects(5000).filter_map(|object| object.as_item()).any(|item| {
        item.id().get() == STUN_GUN
            && item.deleted().get() == 0
            && item.owner().get_checked().is_some_and(|owner| party.iter().any(|name| name.eq_ignore_ascii_case(&owner.to_bytes())))
    })
}

/// `text` with every edit made once, or None when a line to change is missing.
fn edited(text: &[u8]) -> Option<Vec<u8>> {
    let mut text = text.to_vec();
    for (old, new) in EDITS {
        let at = text.windows(old.len()).position(|w| w == old.as_bytes())?;
        text.splice(at..at + old.len(), new.bytes());
    }
    Some(text)
}

/// Hook on `load_game`: notes that a save is loading while the original runs. A game exception
/// that left the load by longjmp would leave the mark set; the game's exceptions in a load are
/// broken data, which stops the port anyway.
pub fn load(path: GameStr) -> Flow {
    LOADING.store(true, Ordering::Relaxed);
    load_game::original(path);
    LOADING.store(false, Ordering::Relaxed);
    Flow::Done(())
}

/// Hook on `script_preprocess_file`: the observatory chest's Stun Gun becomes darts for a party
/// that has one; any other file is left to the next hook.
pub fn preprocess(file: GameStr, found: u32) -> Flow {
    if !crate::state().stun_guns || LOADING.load(Ordering::Relaxed) {
        return Flow::RunOriginal;
    }
    // The path is dropped here: a game exception in the call below can jump over this frame
    // (Tools/Recompiler/Design.md, section 15), so nothing that needs dropping lives across it.
    if !file.to_bytes().trim_ascii().eq_ignore_ascii_case(CHEST) {
        return Flow::RunOriginal;
    }
    if !party_has_stun_gun() {
        eprintln!("gorky17: stun guns: the party has none, the observatory chest keeps its Stun Gun");
        return Flow::RunOriginal;
    }
    let Some(text) = script_text() else {
        return Flow::RunOriginal;
    };
    let start = text.len();
    script_preprocess_file::original(file, found);
    let whole = text.to_bytes();
    let Some(tail) = whole.get(start..).and_then(edited) else {
        eprintln!("gorky17: stun guns: the observatory chest's script has changed, kept its Stun Gun");
        return Flow::Done(());
    };
    let new = [&whole[..start], &tail[..]].concat();
    text.set(&new);
    if text.len() == new.len() {
        eprintln!("gorky17: stun guns: the party has one, the observatory chest holds darts instead");
    } else {
        text.set(&whole);
        eprintln!("gorky17: stun guns: no room in the script text, the observatory chest keeps its Stun Gun");
    }
    Flow::Done(())
}

#[cfg(test)]
mod tests {
    use super::edited;

    #[test]
    fn rewrites_the_chest() {
        let chest = b"  itm_1 = \"03mob_shocker01\";\r\n  cnt_itm=3;\r\n  Weapon_New(\"03mob_shocker01\",\"cw_shocker.s\");\r\n";
        let text = edited(chest).expect("both lines found");
        assert_eq!(text, b"  itm_1 = \"03mob_darts1\";\r\n  cnt_itm=3;\r\n  Item_New(\"03mob_darts1\",\"ca_darts.s\");\r\n");
        assert_eq!(edited(b"  itm_1 = \"03mob_shocker01\";"), None);
    }
}

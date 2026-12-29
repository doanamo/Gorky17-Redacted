//! control.rs: our console command `control NAME`, for repros that need one hero to be the player's
//! (a save starts with its own active hero): the hero of the party whose name contains NAME, in
//! any case, becomes the active one, as by a click on it. Prints `gorky17: control: NAME`, or the
//! party's names when none matches.
//!
//! In an input script: `<frame> key backquote`, `<frame> type control mcfadden`, `<frame> key
//! enter`, `<frame> key backquote` (`Source/Verify/Inputs/WalkClicks.txt`).

use bridge::heroes::{PARTY, set_active_hero};
use bridge::windows::WinCall;

/// The placeholder name of our command's function.
const COMMAND_FUNCTION: &str = "GORKY17!console_control";

pub fn register_command() {
    crate::game::menus::console::add_command("control", COMMAND_FUNCTION);
}

/// Our command's function (cdecl, one argument: the rest of the line, the hero's name).
pub fn call(c: &mut WinCall, name: &str) -> bool {
    if name != COMMAND_FUNCTION {
        return false;
    }
    let wanted = c.arg_str(0).map(|t| String::from_utf8_lossy(&t).trim().to_lowercase()).unwrap_or_default();
    let party: Vec<_> = (0..PARTY.count().get().min(8)).filter_map(|i| PARTY.hero(i).get()).collect();
    match party.iter().find(|hero| !wanted.is_empty() && hero.name_text().to_lowercase().contains(&wanted)) {
        Some(&hero) => {
            set_active_hero(hero);
            eprintln!("gorky17: control: {}", hero.name_text());
        }
        None => eprintln!("gorky17: control: no {wanted:?} in the party: {}", party.iter().map(|hero| hero.name_text().to_string()).collect::<Vec<_>>().join(", ")),
    }
    c.ret(0, 0); // cdecl: the caller removes the argument
    true
}

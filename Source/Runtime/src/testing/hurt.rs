//! hurt.rs: our console command `hurt N`, for repros that need hurt heroes (the game's `heal`
//! only refills the active hero): every hero of the party loses N health points (default 50),
//! keeping at least 1. Prints `gorky17: hurt: NAME health A -> B (of MAX)` for each.
//!
//! In an input script: `<frame> key backquote`, `<frame> type hurt 60`, `<frame> key enter`,
//! `<frame> key backquote` (`Source/Verify/Inputs/WalkHeal.txt`).

use bridge::heroes::PARTY;
use bridge::windows::WinCall;

/// The placeholder name of our command's function.
const COMMAND_FUNCTION: &str = "GORKY17!console_hurt";
/// The health taken without a number.
const DEFAULT: i32 = 50;

pub fn register_command() {
    crate::game::menus::console::add_command("hurt", COMMAND_FUNCTION);
}

/// Our command's function (cdecl, one argument: the rest of the line, the health to take).
pub fn call(c: &mut WinCall, name: &str) -> bool {
    if name != COMMAND_FUNCTION {
        return false;
    }
    let amount = c.arg_str(0).and_then(|t| String::from_utf8_lossy(&t).trim().parse::<i32>().ok()).unwrap_or(DEFAULT);
    for hero in (0..PARTY.count().get().min(8)).filter_map(|i| PARTY.hero(i).get()) {
        let Some(fighter) = hero.object().as_character() else { continue };
        let (Some(health_at), Some(max_at)) = (fighter.health().get_checked(), fighter.max_health().get_checked()) else { continue };
        let (health, max) = (health_at.get(), max_at.get());
        let after = (health - amount).max(1);
        health_at.set(after);
        eprintln!("gorky17: hurt: {} health {health} -> {after} (of {max})", hero.name_text());
    }
    c.ret(0, 0); // cdecl: the caller removes the argument
    true
}

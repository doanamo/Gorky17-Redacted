//! weaken.rs: our console command `weaken`, for repros that need an enemy to die: every enemy
//! fighter in the location is left with 1 health point, so the next hit kills it through the
//! game's own death (its animation, the fade-out and the removal), which a set health of 0 would
//! skip.
//!
//! **Which objects:** the level's objects (`world::objects`) that are in play (`enabled`), of
//! the fighters' classes (`WorldObject::is_fighter`) other than the heroes'. Health and its
//! maximum are the character's (`Character::health`, `max_health`).
//! Prints `gorky17: weaken: NAME health A -> 1 (of MAX)` for each.
//!
//! In an input script: `<frame> key backquote`, `<frame> type weaken`, `<frame> key enter`,
//! `<frame> key backquote` (`Source/Verify/Inputs/BattleKill.txt`).

use bridge::windows::WinCall;

/// The placeholder name of our command's function.
const COMMAND_FUNCTION: &str = "GORKY17!console_weaken";

pub fn register_command() {
    crate::features::menus::console::add_command("weaken", COMMAND_FUNCTION);
}

/// Our command's function (cdecl, one argument: the rest of the line, unused).
pub fn call(c: &mut WinCall, name: &str) -> bool {
    if name != COMMAND_FUNCTION {
        return false;
    }
    for object in bridge::world::objects(10_000) {
        if object.enabled().get() == 0 || object.is_hero_class() || !object.is_fighter() {
            continue;
        }
        let Some(fighter) = object.as_character() else { continue };
        let (Some(health_at), Some(max_at)) = (fighter.health().get_checked(), fighter.max_health().get_checked()) else { continue };
        let (health, max) = (health_at.get(), max_at.get());
        if max <= 0 || health <= 1 {
            continue;
        }
        health_at.set(1);
        eprintln!("gorky17: weaken: {} health {health} -> 1 (of {max})", object.name().to_string_lossy());
    }
    c.ret(0, 0); // cdecl: the caller removes the argument
    true
}

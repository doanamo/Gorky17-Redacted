//! weaken.rs: our console command `weaken`, for repros that need an enemy to die: every enemy
//! fighter in the location is left with 1 health point, so the next hit kills it through the
//! game's own death (its animation, the fade-out and the removal), which a set health of 0 would
//! skip.
//!
//! **Which objects:** the level's object list (0x63bcb8, linked by +0x2c0), active ones (+0x5c)
//! of the fighters' classes (`WorldObject::is_fighter`) other than the heroes'
//! (0x50a244). Health is an int pointed to by +0x248a8, its maximum by +0x248ac (as the
//! health label over a fighter reads them, `f_00455d90`; `console_heal`, `f_00410920`).
//! Prints `gorky17: weaken: NAME health A -> 1 (of MAX)` for each.
//!
//! In an input script: `<frame> key backquote`, `<frame> type weaken`, `<frame> key enter`,
//! `<frame> key backquote` (`Source/Verify/Inputs/BattleKill.txt`).

use bridge::raw::{rd32, wr32};
use bridge::windows::WinCall;

const OBJECTS: u32 = 0x0063_bcb8;
const NEXT: u32 = 0x2c0;
const ACTIVE: u32 = 0x5c;
const HERO_CLASS: u32 = 0x0050_a244;
/// Pointers to the current and the maximum health.
const HEALTH: u32 = 0x2_48a8;
const MAX_HEALTH: u32 = 0x2_48ac;
/// The placeholder name of our command's function.
const COMMAND_FUNCTION: &str = "GORKY17!console_weaken";

pub fn register_command() {
    crate::console::add_command("weaken", COMMAND_FUNCTION);
}

/// Our command's function (cdecl, one argument: the rest of the line, unused).
pub fn call(c: &mut WinCall, name: &str) -> bool {
    if name != COMMAND_FUNCTION {
        return false;
    }
    let ok = |p: u32| (0x1_0000..0x7ff0_0000).contains(&p);
    let mut object = rd32(OBJECTS);
    let mut count = 0;
    while ok(object) && count < 10_000 {
        count += 1;
        let here = object;
        object = rd32(here + NEXT);
        let vtable = rd32(here);
        let Some(fighter) = bridge::raw::handle::<bridge::world::WorldObject>(here) else { continue };
        if rd32(here + ACTIVE) == 0 || vtable == HERO_CLASS || !fighter.is_fighter() {
            continue;
        }
        let (at, max_at) = (rd32(here + HEALTH), rd32(here + MAX_HEALTH));
        if !ok(at) || !ok(max_at) {
            continue;
        }
        let (health, max) = (rd32(at) as i32, rd32(max_at) as i32);
        if max <= 0 || health <= 1 {
            continue;
        }
        wr32(at, 1);
        eprintln!("gorky17: weaken: {} health {health} -> 1 (of {max})", fighter.name().to_string_lossy());
    }
    c.ret(0, 0); // cdecl: the caller removes the argument
    true
}

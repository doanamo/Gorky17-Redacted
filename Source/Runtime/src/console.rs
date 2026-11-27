//! console.rs: the game's developer console opens with F11 or the ` ~ key, without the rest of
//! the developer mode.
//!
//! **The original:** `console_keys_update` (`f_00417d20`, from `screen_update` every tick) runs
//! only while the debug flag 0x54c466 is set, which only the command-line switch `anch760722`
//! does (`game_init` `f_0040fa10`). Then game key 0x0b (F11) or 0x60 (` ~) opens and closes the
//! console; while it is open it takes the typed keys (Enter runs a command or sets a tuning
//! variable) and the screen's own update does not run (`DATAMINE.md`, "The developer console").
//! The same flag also arms the developer keys (single letters, F5-F7, - and =, a game log
//! file), which would fire by accident in normal play, so the flag itself stays off.
//!
//! **The hook** (`replace` on `console_keys_update`): sets the flag only while the original
//! runs, then puts it back. `--original-console` turns it off (no console, as in the original).
//!
//! **`--level NAME`** (`start_level`, from the hook on `main_menu_update`): on the main menu's
//! first tick, instead of the menu, `console_level` (`f_00405c30`, cdecl, the name) runs as the
//! console's `level NAME` would: a new game (`new_game_start`), then `change_location` to NAME;
//! then `f_00416100` leaves the menu for the game's screen, as the menu's "new game" does.
//! For repros and checks that need a place straight away (with `--skip-intro-videos`).
//! The hook on `console_keys_update`, on its first call, also registers our own commands (`fps`:
//! fps_overlay.rs; `weaken`: weaken.rs) with `add_command`.

use bridge::raw::call_guest;
use bridge::raw::{Cpu, rd8, rd32, wr32, wr8, write_bytes};
use std::sync::atomic::{AtomicBool, Ordering};

/// `console_keys_update` (fastcall, this = the console in ecx, no stack arguments).
pub const CONSOLE_KEYS_UPDATE: u32 = 0x0041_7d20;
/// The game's debug flag (the switch anch760722).
const DEBUG_FLAG: u32 = 0x0054_c466;

/// Set while our call to the original runs, so the hook lets it through.
static RUNNING: AtomicBool = AtomicBool::new(false);

/// Hook on `console_keys_update`: runs the original with the debug flag set.
pub fn keys_update(c: &mut Cpu) -> bool {
    if RUNNING.load(Ordering::Relaxed) || crate::state().original_console {
        return false;
    }
    // Our own commands, after the game's (registered by its start-up), once.
    static REGISTERED: AtomicBool = AtomicBool::new(false);
    if !REGISTERED.swap(true, Ordering::Relaxed) {
        crate::fps_overlay::register_command();
        crate::weaken::register_command();
    }
    let this = c.ecx;
    let saved = rd8(DEBUG_FLAG);
    wr8(DEBUG_FLAG, 1);
    RUNNING.store(true, Ordering::Relaxed);
    c.ecx = this;
    call_guest(c, CONSOLE_KEYS_UPDATE, &[]);
    RUNNING.store(false, Ordering::Relaxed);
    wr8(DEBUG_FLAG, saved);
    c.esp += 4; // pops the return address; the function has no stack arguments
    true
}

/// `console_level` (cdecl: the place's name).
const CONSOLE_LEVEL: u32 = 0x0040_5c30;
/// `--level` is used once, on the main menu's first tick.
/// `f_00416100`: closes the menu (`f_00415de0`) and switches to the game's screen
/// (`f_00406200(1)`), the end of the menu's "new game" and of the load slots' click.
const MENU_TO_GAME: u32 = 0x0041_6100;
static LEVEL_STARTED: AtomicBool = AtomicBool::new(false);

/// Hook on `main_menu_update` (before the menu's own): with `--level NAME`, the first tick runs
/// `console_level` with NAME instead of the menu. True: done here (the menu's tick skipped).
pub fn start_level(c: &mut Cpu) -> bool {
    let Some(name) = crate::state().level.as_ref() else { return false };
    if LEVEL_STARTED.swap(true, Ordering::Relaxed) {
        return false;
    }
    // The name, zero-terminated, on the guest stack below our caller's (console_level copies it
    // with sscanf into its own buffer of 200 bytes).
    let bytes: Vec<u8> = name.bytes().take(190).chain(std::iter::once(0)).collect();
    let size = (bytes.len() as u32 + 3) & !3;
    let ret = c.esp;
    c.esp -= size;
    let text = c.esp;
    for (i, chunk) in bytes.chunks(4).enumerate() {
        let mut word = [0u8; 4];
        word[..chunk.len()].copy_from_slice(chunk);
        wr32(text + 4 * i as u32, u32::from_le_bytes(word));
    }
    eprintln!("gorky17: --level {name}: a new game, then {name}");
    call_guest(c, CONSOLE_LEVEL, &[text]);
    // Then as the menu's own "new game" ends (0x4133b0): the menu closed, the game's screen on.
    call_guest(c, MENU_TO_GAME, &[]);
    c.esp = ret;
    c.esp += 4; // pops the return address (main_menu_update has no stack arguments)
    true
}

/// The console's command list (`console_command_register`): nodes of name, function, previous,
/// next.
const COMMAND_LIST: u32 = 0x0056_f280;

/// Puts our own command `name` at the head of the console's command list, its function the
/// runtime's placeholder `function` (cdecl, one argument: the rest of the line; answered by the
/// module's `call`). Game thread; each command once.
pub fn add_command(name: &str, function: &str) {
    let heap = &mut crate::state().k32.heap;
    let (Some(node), Some(text)) = (heap.alloc(0, 16, true), heap.alloc(0, name.len() as u32 + 1, true)) else {
        eprintln!("gorky17: warning: no guest memory for the console command {name}");
        return;
    };
    write_bytes(text, &name.bytes().chain(std::iter::once(0)).collect::<Vec<u8>>());
    let head = rd32(COMMAND_LIST);
    wr32(node, text);
    wr32(node + 4, crate::kernel32::placeholder(function));
    wr32(node + 8, 0);
    wr32(node + 0xc, head);
    if head != 0 {
        wr32(head + 8, node);
    }
    wr32(COMMAND_LIST, node);
}

//! console.rs: the game's developer console opens with F11 or the ` ~ key, without the rest of
//! the developer mode.
//!
//! **The original:** `console_keys_update` (`f_00417d20`, from `screen_update` every tick) runs
//! only while the debug flag is set, which only the command-line switch `anch760722`
//! does (`game_init` `f_0040fa10`). Then game key 0x0b (F11) or 0x60 (` ~) opens and closes the
//! console; while it is open it takes the typed keys (Enter runs a command or sets a tuning
//! variable) and the screen's own update does not run (`Datamine.md`, "The developer console").
//! The same flag also arms the developer keys (single letters, F5-F7, - and =, a game log
//! file), which would fire by accident in normal play, so the flag itself stays off.
//!
//! **The hook** (on `console_keys_update`): sets the flag only while the original
//! runs, then puts it back. `--no-easy-console` turns it off (no console, as in the original).
//!
//! **`--level NAME`** (`start_level`, from the hook on `main_menu_update`): on the main menu's
//! first tick, instead of the menu, `console_level` (`f_00405c30`, the name) runs as the
//! console's `level NAME` would: a new game (`new_game_start`), then `change_location` to NAME;
//! then `menu_to_game` (`f_00416100`) leaves the menu for the game's screen, as the menu's "new
//! game" does.
//! For repros and checks that need a place straight away (with `--skip-intro-videos`).
//! **A wrong name** crashes the original's `console_level`: it loads files that are not there. So the
//! name is checked first: `--level` with a wrong or missing one ends the program at the start with
//! exit code 1 (`check_level`), the console's `level` does nothing (`level_command`, the hook on
//! `console_level`); both log the cause.
//! **`--load NAME`** (the same hook, when there is no `--level`): on the main menu's first tick
//! the save `SaveGame\NAME.sav` is loaded as a click on its slot in the load menu does
//! (`continue_game::load_save`), and the menu is left; the launcher's Saves tab starts the game
//! with it. A save that cannot be opened leaves the main menu up.
//! The hook on `console_keys_update`, on its first call, also registers our own commands (`fps`:
//! fps_overlay.rs; `weaken`: weaken.rs; `hurt`: hurt.rs; `control`: control.rs) with `add_command`, through the game's own
//! `console_command_register` (the node and its name from the game's heap: the list keeps both).

use bridge::console::{Console, ConsoleCommand, DEBUG_FLAG, console_command_register, console_keys_update, console_level};
use bridge::menu::menu_to_game;
use bridge::{Flow, GameStr, with_game_str};
use std::sync::atomic::{AtomicBool, Ordering};

/// Hook on `console_keys_update`: runs the original with the debug flag set.
pub fn keys_update(this: Console) -> Flow {
    if crate::state().original_console {
        return Flow::RunOriginal;
    }
    // Our own commands, after the game's (registered by its start-up), once.
    static REGISTERED: AtomicBool = AtomicBool::new(false);
    if !REGISTERED.swap(true, Ordering::Relaxed) {
        crate::testing::fps_overlay::register_command();
        crate::testing::weaken::register_command();
        crate::testing::hurt::register_command();
        crate::testing::control::register_command();
    }
    let saved = DEBUG_FLAG.get();
    DEBUG_FLAG.set(true);
    console_keys_update::original(this);
    DEBUG_FLAG.set(saved);
    Flow::Done(())
}

/// Why `text`, what follows `--level` or the console's `level`, names no place to go to; None if it
/// does. As the game reads it: the first word, and no word is the game's default battle.
fn wrong_level(text: &str) -> Option<String> {
    let name = text.split_ascii_whitespace().next()?;
    let files = &crate::state().files;
    (!files.location_exists(name)).then(|| {
        format!("no location or battle is named {name:?}: the game folder has no dat/{name}/sprite.dat (the names are the folders of dat/, such as 01_port or 01__port_park; a scriptlet's name is not one)")
    })
}

/// At the start, before the game runs: a `--level` that cannot work ends the program (exit code 1).
/// `given`: the switch is on the command line.
pub fn check_level(given: bool) {
    let problem = match crate::state().level.as_deref() {
        Some(name) => wrong_level(name),
        None => given.then(|| "a location's or battle's name must follow it".to_string()),
    };
    if let Some(problem) = problem {
        eprintln!("gorky17: fatal: --level: {problem}");
        std::process::exit(1);
    }
}

/// Hook on `console_level`: the console's `level NAME` with a wrong name does nothing.
pub fn level_command(name: GameStr) -> Flow {
    match wrong_level(&name.to_string_lossy()) {
        Some(problem) => {
            eprintln!("gorky17: error: console command level ignored: {problem}");
            Flow::Done(())
        }
        None => Flow::RunOriginal,
    }
}

/// `--level` or `--load` is used once, on the main menu's first tick.
static LEVEL_STARTED: AtomicBool = AtomicBool::new(false);

/// Hook on `main_menu_update` (before the menu's own): with `--level NAME`, the first tick runs
/// `console_level` with NAME instead of the menu; with `--load NAME`, it loads that save.
pub fn start_level() -> Flow {
    crate::render::upscale_model::every_picture::run(|name| with_game_str(name.as_bytes(), console_level));
    let state = crate::state();
    if state.level.is_none() && state.load.is_none() || LEVEL_STARTED.swap(true, Ordering::Relaxed) {
        return Flow::RunOriginal;
    }
    let Some(name) = state.level.as_ref() else {
        let save = state.load.as_deref().unwrap_or_default();
        if !crate::game::menus::continue_game::save_exists(save) {
            eprintln!("gorky17: --load {save}: no such save, the main menu instead");
            return Flow::RunOriginal;
        }
        eprintln!("gorky17: --load {save}: loading it");
        crate::game::menus::continue_game::load_save(save, true);
        return Flow::Done(());
    };
    eprintln!("gorky17: --level {name}: a new game, then {name}");
    // console_level copies the name into its own buffer of 200 bytes.
    let bytes: Vec<u8> = name.bytes().take(190).collect();
    with_game_str(&bytes, console_level);
    // Then as the menu's own "new game" ends: the menu closed, the game's screen on.
    menu_to_game();
    Flow::Done(())
}

/// Puts our own command `name` at the head of the console's command list, its function the
/// runtime's placeholder `function` (cdecl, one argument: the rest of the line; answered by the
/// module's `call`). Game thread; each command once.
pub fn add_command(name: &str, function: &str) {
    let (Some(node), Some(text)) = (ConsoleCommand::allocate(), GameStr::lasting(name.as_bytes())) else {
        eprintln!("gorky17: warning: no guest memory for the console command {name}");
        return;
    };
    console_command_register(node, text, crate::platform::kernel32::placeholder(function));
}

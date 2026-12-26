//! The developer console and the debug keys.

use bridge_macros::{game_function, game_struct};
use crate::{GameStr, Var};

/// The developer console.
#[game_struct]
pub struct Console {
    /// Not 0 while it shows lines (console_lines_draw draws only then).
    #[at(0x76dc)]
    showing: u8,
}

/// The console's object (console_lines_draw's `this`).
pub const CONSOLE: Var<Option<Console>> = Var::at(0x0056_e260);

/// The developer console's "level NAME": new_game_start, then change_location to NAME (a folder of dat/; default 01__port_bulldozer); copies the name with sscanf into a buffer of 200 bytes. A name with no folder ends in a crash (a throw the port cannot pass on); hooked to refuse it (the runtime's console.rs).
#[game_function(0x0040_5c30, cdecl, sure, hook = replace)]
pub fn console_level(name: GameStr);

/// The game's own frame counter, drawn by location_frame while the console variable fps (0x592794) is set: "%dfps, tm: %.1f MB (%d) %d, %d,  snd:%d" at 0, 0 and a count of the non-zero bytes at 0x63c0fc (512) at 400, 0 (seen in the port).
#[game_function(0x0040_fee0, untyped, sure)]
pub fn fps_counter_draw();

/// The developer console's "heal": the active hero (ACTIVE_HERO) gets its full health (the value at +0x248ac copied to +0x248a8).
#[game_function(0x0041_0920, untyped, sure)]
pub fn console_heal();

/// The developer console: finds a variable by name (list 0x56f27c), prints its value with no argument, else sets it.
#[game_function(0x0041_7750, untyped, guess)]
pub fn console_run_variable();

/// The developer console: finds a command by name (list 0x56f280, case-insensitive) and calls its function with the arguments.
#[game_function(0x0041_77f0, untyped, sure)]
pub fn console_run_command();

/// The developer console's Enter: splits the line into a keyword and arguments, tries the commands, then the variables, else prints "Keyword not found".
#[game_function(0x0041_79e0, untyped, sure)]
pub fn console_execute_line();

/// From screen_update, only with the debug flag 0x54c466: key 0x0b (F11) or 0x60 (` ~) opens and closes the console (this + 0x76dc); while open, typed keys, Enter, Backspace, Tab (completion), page and history keys.
#[game_function(0x0041_7d20, thiscall, sure, hook = replace)]
pub fn console_keys_update(this: Console);

/// The developer console's 20 text lines at x 0, y 16-336 (this + 0xa4), when this + 0x76dc is set (console_keys_update); drawn by draw_screen over every screen.
#[game_function(0x0041_7f40, untyped, sure)]
pub fn console_lines_draw();

/// Adds a tuning variable to the console's list 0x56f27c (through three typed wrappers); the first one loads adjust.dat, or the encrypted adjust.kdt.
#[game_function(0x0041_8120, untyped, guess)]
pub fn console_variable_register();

/// Adds a command (name, function) to the console's list 0x56f280 (heal, level, gamma, vid_mode, help, list, ...).
#[game_function(0x0041_8ca0, thiscall, sure)]
pub fn console_command_register(this: ConsoleCommand, name: GameStr, function: u32);

/// A console command: a node of the list CONSOLE_COMMANDS, made by console_command_register.
#[game_struct]
pub struct ConsoleCommand {
    #[at(0x0)]
    name: Option<GameStr>,
    /// Its function (cdecl, one argument: the rest of the line).
    #[at(0x4)]
    function: u32,
    #[at(0x8)]
    previous: Option<ConsoleCommand>,
    #[at(0xc)]
    next: Option<ConsoleCommand>,
}

impl ConsoleCommand {
    /// A new node from the game's heap, never freed (as the game's own commands').
    pub fn allocate() -> Option<ConsoleCommand> {
        crate::crt::allocate(0x10).map(ConsoleCommand)
    }
}

/// The console's commands, newest first (console_run_command looks a name up here).
pub const CONSOLE_COMMANDS: Var<Option<ConsoleCommand>> = Var::at(0x0056_f280);

/// The tuning variable `fps` (an int, 0 = off): when set, location_frame calls fps_counter_draw, the game's own counter.
pub const FPS_TUNING: Var<u32> = Var::at(0x0059_2794);

/// The game's debug flag (the command-line switch anch760722): arms the console, the developer keys and a log file.
pub const DEBUG_FLAG: Var<bool> = Var::at(0x0054_c466);

/// The developer keys (flag 0x54c466): F7 wins the battle (victory_start), numpad 7 the game over (game_over_start).
#[game_function(0x0045_5340, untyped, guess)]
pub fn debug_keys();

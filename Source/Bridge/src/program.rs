//! The program: WinMain, start-up, the window's messages, the clock, the main loop and the screens.

use bridge_macros::game_function;
use crate::{GameStr, Var};

/// The screen draw_screen draws (1: the location, battles too).
pub const CURRENT_SCREEN: Var<u32> = Var::at(0x0053_d0c8);
pub const SCREEN_LOCATION: u32 = 1;
/// The inventory screen.
pub const SCREEN_INVENTORY: u32 = 2;
/// The menu screen (the main menu and the in-game Escape menu).
pub const SCREEN_MENU: u32 = 3;
/// The ticks main_loop has run (30 a second).
pub const TICKS: Var<u32> = Var::at(0x0054_c46c);
/// The time since the last tick, in ticks (main_loop sets it before drawing; the characters' animation blends by it).
pub const TICK_FRACTION: Var<f32> = Var::at(0x0053_5958);
/// The clock (seconds) main_loop's fraction counts from: the fraction is ((clock - TICK_ZERO) × TICK_RATE) mod 1.
pub const TICK_ZERO: Var<f64> = Var::at(0x0053_5960);
/// Ticks a second (30).
pub const TICK_RATE: Var<f32> = Var::at(0x0051_c7c0);
/// The tick timer: when it started (clock seconds) and how many ticks it has given; tick n is
/// due at TIMER_START + n / TICK_RATE, and runs at main_loop's first look after that.
pub const TIMER_START: Var<f64> = Var::at(0x0053_5770);
pub const TIMER_TICKS: Var<u32> = Var::at(0x0053_5764);
/// Set by whoever kept the game from ticking for long (change_location after its loading):
/// main_loop then starts the tick timer and the fraction anew at its next pass, instead of running
/// every tick missed.
pub const RESTART_CLOCK: Var<bool> = Var::at(0x0053_d0d0);
/// The quit state: 0 running, 1 close asked (the window procedure sets it for WM_CLOSE), 2 ending; the message pump ends the game when it is set.
pub const QUIT: Var<u32> = Var::at(0x0053_5888);
/// The current location's or battle's level (the object its .lev file makes); none while no
/// game is running (the menu then has neither "resume" nor "save").
pub const CURRENT_LEVEL: Var<Option<crate::location::Level>> = Var::at(0x0059_2840);

/// WinMain: builds the device list, shows the driver dialog, runs the game.
#[game_function(0x0040_12a0, untyped, sure, hook = entry)]
pub fn win_main();

/// Handles the window messages waiting (called by game_tick, also while paused).
#[game_function(0x0040_1c60, untyped, guess)]
pub fn pump_messages();

/// Ends the game, with an error message if given ("brak trybu graficznego 640x480").
#[game_function(0x0040_1f20, untyped, guess)]
pub fn exit_with_message();

/// The game's clock in seconds (QueryPerformanceCounter over its frequency, or timeGetTime's milliseconds); the location caption's fade is timed by it.
#[game_function(0x0040_2c00, cdecl, sure)]
pub fn seconds() -> f64;

/// Adds a function to the window procedure's handler list (0x535780, count 0x535884); each sees every message first.
#[game_function(0x0040_3c60, untyped, sure)]
pub fn add_message_handler();

/// Starts the game's clock: the tick rate (ticks a second; 0 = one tick per drawn frame) and an input queue of N messages; hooked (render/caption.rs: play_video's call).
#[game_function(0x0040_3e80, untyped, sure, hook = entry)]
pub fn start_ticks();

/// The game's timer tick: while paused (inactive) waits with WaitMessage; returns which tick it is.
#[game_function(0x0040_3f60, untyped, sure)]
pub fn game_tick();

/// Reads the tick rate (0x51c7c0) from a setting's text and restarts the clock.
#[game_function(0x0040_5410, untyped, guess)]
pub fn read_tick_rate();

/// The game's main loop: screen_update on each tick (30 a second, 0x51c7c0), draw_screen in between with the fraction since the tick (0x535958); counts ticks in 0x54c46c.
#[game_function(0x0040_5ca0, untyped, sure)]
pub fn main_loop();

/// Draws the current screen (0x53d0c8: 3 = the main menu), saves a screenshot if asked (scr%05d.bmp), shows the frame.
#[game_function(0x0040_5e10, cdecl, sure, hook = replace)]
pub fn draw_screen();

/// One tick of the current screen (0x53d0c8: 1 location, 2 inventory, 3 main menu, 5, 6); debug keys 8/7 set the tick rate to 0/30; hooked (scroll_pan.rs, original_look.rs).
#[game_function(0x0040_6040, cdecl, sure, hook = replace)]
pub fn screen_update();

/// Stores its argument in 0x51c7b8, the screen to switch to (menu_to_game asks for 1, the game).
#[game_function(0x0040_6200, untyped, guess)]
pub fn screen_request();

/// The game's start-up: COM, Miles, registry options, the start-up videos.
#[game_function(0x0040_fa10, untyped, sure)]
pub fn game_init();

/// Writes the options to the registry: gamma, shadow, dialog, sound, mvolume (text), cvolume, vvolume, mp3.
#[game_function(0x0041_10f0, untyped, sure)]
pub fn options_save();

/// Reads the options from the registry into the game's globals and applies them: gamma, shadow, dialog, sound (0x523ee8), mvolume (set_master_volume), cvolume and vvolume (kept in 0x51d6c0 and 0x54c798 until the music player exists), mp3.
#[game_function(0x0041_1240, untyped, sure)]
pub fn options_load();

/// Starts a new game: resets the game's state, runs the GameStart script, starts every object, change_location(0).
#[game_function(0x0041_1800, untyped, guess, hook = entry)]
pub fn new_game_start();

/// Reads a value of the game's registry key into a buffer (rmode, 0x84 bytes).
#[game_function(0x0041_7290, untyped, guess)]
pub fn read_registry_value();

/// The path of a game file (kind 0-10: the folder; name), printed into one static buffer that the next call overwrites; inventory_open gets inventory.spr's path with kind 1.
#[game_function(0x0044_a910, cdecl, guess)]
pub fn game_file_path(kind: u32, name: GameStr) -> GameStr;

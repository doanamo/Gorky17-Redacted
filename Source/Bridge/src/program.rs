//! The program: WinMain, start-up, the window's messages, the clock, the main loop and the screens.

game_functions! {
    /// WinMain: builds the device list, shows the driver dialog, runs the game.
    sure 0x0040_12a0 untyped win_main;
    /// Handles the window messages waiting (called by game_tick, also while paused).
    guess 0x0040_1c60 untyped pump_messages;
    /// Ends the game, with an error message if given ("brak trybu graficznego 640x480").
    guess 0x0040_1f20 untyped exit_with_message;
    /// Adds a function to the window procedure's handler list (0x535780, count 0x535884); each sees every message first.
    sure 0x0040_3c60 untyped add_message_handler;
    /// Starts the game's clock: the tick rate (ticks a second; 0 = one tick per drawn frame) and an input queue of N messages.
    sure 0x0040_3e80 untyped start_ticks;
    /// The game's timer tick: while paused (inactive) waits with WaitMessage; returns which tick it is.
    sure 0x0040_3f60 untyped game_tick;
    /// Reads the tick rate (0x51c7c0) from a setting's text and restarts the clock.
    guess 0x0040_5410 untyped read_tick_rate;
    /// The game's main loop: screen_update on each tick (30 a second, 0x51c7c0), draw_screen in between with the fraction since the tick (0x535958); counts ticks in 0x54c46c.
    sure 0x0040_5ca0 untyped main_loop;
    /// Draws the current screen (0x53d0c8: 3 = the main menu), saves a screenshot if asked (scr%05d.bmp), shows the frame.
    sure 0x0040_5e10 untyped draw_screen;
    /// One tick of the current screen (0x53d0c8: 1 location, 2 inventory, 3 main menu, 5, 6); debug keys 8/7 set the tick rate to 0/30.
    sure 0x0040_6040 untyped screen_update;
    /// Stores its argument in 0x51c7b8, the screen to switch to (menu_to_game asks for 1, the game).
    guess 0x0040_6200 untyped screen_request;
    /// The game's start-up: COM, Miles, registry options, the start-up videos.
    sure 0x0040_fa10 untyped game_init;
    /// Writes the options to the registry: gamma, shadow, dialog, sound, mvolume (text), cvolume, vvolume, mp3.
    sure 0x0041_10f0 untyped options_save;
    /// Reads the options from the registry into the game's globals and applies them: gamma, shadow, dialog, sound (0x523ee8), mvolume (set_master_volume), cvolume and vvolume (kept in 0x51d6c0 and 0x54c798 until the music player exists), mp3.
    sure 0x0041_1240 untyped options_load;
    /// Starts a new game: resets the game's state, runs the GameStart script, starts every object, change_location(0).
    guess 0x0041_1800 untyped new_game_start;
    /// Reads a value of the game's registry key into a buffer (rmode, 0x84 bytes).
    guess 0x0041_7290 untyped read_registry_value;
}

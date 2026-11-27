//! The game's scripts and scriptlets (cutscenes), and the script commands.

game_functions! {
    /// Runs one scriptlet command by name (WALKAREA, SETHERO, SOUND, DOLLY, ZOOM, FADE_OUT...; "Unknown scriptlet command: %s").
    guess 0x0047_63f0 untyped run_scriptlet_command;
    /// (name): starts a scriptlet (a cutscene, e.g. city-macfadden_death_B); called by script_start_scriptlet; save_repair.rs calls it for --repair-items "scriptlet NAME".
    guess 0x0047_8e20 untyped start_scriptlet;
    /// Script command StartScriptlet(name): start_scriptlet with the string argument (8-byte {type 4, string} entries); registered with the name at 0x4be311.
    sure 0x004b_f560 untyped script_start_scriptlet;
    /// Script command Item_SetPlace(place): the current item's place through item_set_place.
    sure 0x004c_0f80 untyped script_item_set_place;
    /// Script command EnableHeroes: heroes present again (f_00481e20).
    sure 0x004c_1900 untyped enable_heroes_command;
    /// Script command DisableHeroes: every party hero but the active one set to not present (hero+0x5c = 0), then party_refresh.
    sure 0x004c_1920 untyped disable_heroes_command;
    /// Script command HERO_EnableEnumerate(name, on): the hero's party flag (pointer at hero+0x24a40) = not on, then party_refresh; SETHERO does the same in the script parser.
    sure 0x004c_1970 untyped hero_enable_enumerate_command;
    /// Script command Item_New(name, item script[, owner][, count]): makes an item object, adds it to the level; with an owner: bag and set_item_owner.
    sure 0x004c_1f20 untyped script_item_new;
    /// Script command Weapon_New(name, item script[, owner][, count]): as Item_New for a weapon; used for the heroes' weapons and by save_repair.rs.
    sure 0x004c_2050 untyped script_weapon_new;
    /// Script command Signature(n): signature_show(n), or signature_hide with -1; also run by the scriptlet runner f_004763f0.
    sure 0x004c_2200 untyped signature_command;
    /// Registers a script command (name, handler); the item commands are registered in one long run of calls.
    guess 0x004c_2270 untyped script_register_command;
}

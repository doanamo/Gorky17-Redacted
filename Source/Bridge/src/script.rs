//! The game's scripts and scriptlets (cutscenes), and the script commands.

use bridge_macros::{game_function, game_struct};
use crate::{GameStr, TextBuffer, Var};

/// (file, found): appends a script file's lines to the script text (`script_text`), each
/// `#include` or `#inherit` line replaced by that file's own lines, in place (recursively, so a
/// `.wpn` file's `#include wp_x.ss` puts the template inside its `init` function); `found` is a
/// 128-byte buffer of script_compile's (passed on to the file's opening); "Unable to load script
/// file %s"; hooked (enemy_damage.rs).
#[game_function(0x0044_b570, cdecl, sure, hook = replace)]
pub fn script_preprocess_file(file: GameStr, found: u32);

/// (name, file): registers a named script ("Scripter %s already registered"): allocates the
/// script text (`script_text`), fills it with script_preprocess_file, compiles it (f_0044abe0,
/// which frees the text) and adds the script to the list at 0x64d450.
#[game_function(0x0044_b8a0, untyped, guess)]
pub fn script_compile();

/// Where script_compile keeps the script text it builds: a pointer to a block from the game's
/// heap, left behind when the compiler frees it.
const SCRIPT_TEXT: Var<Option<GameStr>> = Var::at(0x0064_e3f4);
/// The size script_compile allocates for the script text.
const SCRIPT_TEXT_SIZE: u32 = 0x1_0000;

/// The text of the script being built, while script_compile runs (inside
/// script_preprocess_file); outside it the pointer is a freed block's.
pub fn script_text() -> Option<TextBuffer> {
    SCRIPT_TEXT.get_checked().map(|text| TextBuffer::of(text, SCRIPT_TEXT_SIZE))
}

/// Runs one scriptlet command by name (WALKAREA, SETHERO, SOUND, DOLLY, ZOOM, FADE_OUT...; "Unknown scriptlet command: %s").
#[game_function(0x0047_63f0, untyped, guess)]
pub fn run_scriptlet_command();

/// (name): starts a scriptlet (a cutscene, e.g. city-macfadden_death_B); called by script_start_scriptlet; save_repair.rs calls it for --repair-items "scriptlet NAME".
#[game_function(0x0047_8e20, cdecl, guess)]
pub fn start_scriptlet(name: GameStr);

/// Script command StartScriptlet(name): start_scriptlet with the string argument (8-byte {type 4, string} entries); registered with the name at 0x4be311.
#[game_function(0x004b_f560, untyped, sure)]
pub fn script_start_scriptlet();

/// Script command Item_SetPlace(place): the current item's place through item_set_place.
#[game_function(0x004c_0f80, untyped, sure)]
pub fn script_item_set_place();

/// Script command EnableHeroes: heroes present again (f_00481e20).
#[game_function(0x004c_1900, untyped, sure)]
pub fn enable_heroes_command();

/// Script command DisableHeroes: every party hero but the active one set to not present (hero+0x5c = 0), then party_refresh.
#[game_function(0x004c_1920, untyped, sure)]
pub fn disable_heroes_command();

/// Script command HERO_EnableEnumerate(name, on): the hero's party flag (pointer at hero+0x24a40) = not on, then party_refresh; SETHERO does the same in the script parser.
#[game_function(0x004c_1970, untyped, sure)]
pub fn hero_enable_enumerate_command();

/// Script command Item_New(name, item script[, owner][, count]): makes an item object, adds it to the level; with an owner: bag and set_item_owner.
#[game_function(0x004c_1f20, cdecl, sure)]
pub fn script_item_new(args: ScriptArgs);

/// Script command Weapon_New(name, item script[, owner][, count]): as Item_New for a weapon; used for the heroes' weapons and by save_repair.rs.
#[game_function(0x004c_2050, cdecl, sure)]
pub fn script_weapon_new(args: ScriptArgs);

/// A script command's arguments, as its handler gets them: 8-byte entries {kind, value}; an
/// entry of kind 0 ends a list shorter than the handler reads.
#[game_struct]
pub struct ScriptArgs {
    #[at(0x0, stride = 0x8)]
    arg: [ScriptArg],
}

/// One argument of a script command.
#[game_struct]
pub struct ScriptArg {
    /// 1 an integer, 4 a string (`set_integer`, `set_string`), 0 none.
    #[at(0x0)]
    kind: u32,
    #[at(0x4)]
    value: u32,
}

impl ScriptArgs {
    /// `count` arguments from the game's heap, all of kind 0 (none).
    pub fn allocate(count: u32) -> Option<ScriptArgs> {
        crate::crt::allocate(count.checked_mul(8)?).map(ScriptArgs)
    }
}

impl ScriptArg {
    pub fn set_integer(self, value: u32) {
        self.kind().set(1);
        self.value().set(value);
    }
    /// A string argument; the handler may keep the pointer (an object's name), so the string
    /// lasts (`GameStr::lasting`).
    pub fn set_string(self, text: GameStr) {
        self.kind().set(4);
        self.value().set(text.0.get());
    }
}

/// Script command Signature(n): signature_show(n), or signature_hide with -1; also run by the scriptlet runner f_004763f0.
#[game_function(0x004c_2200, untyped, sure)]
pub fn signature_command();

/// Registers a script command (name, handler); the item commands are registered in one long run of calls.
#[game_function(0x004c_2270, untyped, guess)]
pub fn script_register_command();

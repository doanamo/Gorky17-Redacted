//! The game's scripts and scriptlets (cutscenes), and the script commands.

use bridge_macros::{game_function, game_struct};
use crate::{GameStr, TextBuffer, Var};

/// Thiscall on a script instance, (result, name id from `script_name_id`, arguments): runs its
/// function of that name; the result is an 8-byte entry as an argument's.
#[game_function(0x0044_acd0, thiscall, sure)]
pub fn script_call(this: ScriptInstance, result: ScriptArg, name_id: u32, args: ScriptArgs) -> u32;

/// Thiscall on a script instance, (name id from `script_name_id`): its variable of that name
/// with `kind` 1, a pointer to its value (entry + 0x18), or 0.
#[game_function(0x0044_b1f0, thiscall, sure)]
pub fn script_variable(this: ScriptInstance, name_id: u32) -> u32;

impl ScriptInstance {
    /// Runs its function `name` with `args`, as the game does for `UseItem(item, hero)`.
    pub fn run(self, name: GameStr, args: ScriptArgs) {
        crate::value::with_stack_bytes(&[0; 8], |at| script_call(self, ScriptArg(at), script_name_id(name), args));
    }
}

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

/// (name) -> its offset in the game's pool of names (0x659120, 0x19000 bytes; its used length at
/// 0x68b128), the name added when new: script variables are named by this offset.
#[game_function(0x0047_1160, cdecl, sure)]
pub fn script_name_id(name: GameStr) -> u32;

/// Runs one scriptlet command by name (WALKAREA, SETHERO, SOUND, DOLLY, ZOOM, FADE_OUT...; "Unknown scriptlet command: %s").
#[game_function(0x0047_63f0, untyped, guess)]
pub fn run_scriptlet_command();

/// (name): starts a scriptlet (a cutscene, e.g. city-macfadden_death_B); called by script_start_scriptlet; save_repair.rs calls it for --repair-items "scriptlet NAME"; hooked (restored_lines.rs).
#[game_function(0x0047_8e20, cdecl, guess, hook = replace)]
pub fn start_scriptlet(name: GameStr);

/// Script command TestActorMapChange(region, grid): every hero standing in the region of that name goes over to that walk grid (`Character::walk_area`); the locations with two levels run it on every update; hooked (party_level.rs).
#[game_function(0x004b_eea0, cdecl, sure, hook = replace)]
pub fn test_actor_map_change(args: ScriptArgs);

/// Script command SetActorMap(name, grid): puts a hero on a walk grid (`Character::walk_area`).
#[game_function(0x004b_ef70, untyped, sure)]
pub fn set_actor_map();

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
    /// Its string, when it is one.
    pub fn string(self) -> Option<GameStr> {
        (self.kind().get() == 4).then(|| std::num::NonZeroU32::new(self.value().get()).map(GameStr))?
    }
    /// Its integer, when it is one.
    pub fn integer(self) -> Option<u32> {
        (self.kind().get() == 1).then(|| self.value().get())
    }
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

/// An object's script instance (`WorldObject::script`): the variables and functions its script
/// declared, as a list (`script_variable` finds one by name).
#[game_struct]
pub struct ScriptInstance {
    /// The first entry of its list.
    #[at(0x90)]
    first: Option<ScriptEntry>,
}

/// One entry of a script instance's list: one of its variables.
#[game_struct]
pub struct ScriptEntry {
    /// The next entry, or none.
    #[at(0x8)]
    next: Option<ScriptEntry>,
    /// The same number as `value_type` in every entry seen; `script_variable` finds only
    /// entries where it is 1.
    #[at(0xc)]
    kind: u32,
    /// Its name: an offset in the game's pool of names (`script_name_id`, `name_text`).
    #[at(0x10)]
    name_id: u32,
    /// The variable's type: `SCRIPT_INT`, `SCRIPT_FLOAT`, `SCRIPT_STRING`, or 3 (seen only
    /// holding 0, not studied).
    #[at(0x14)]
    value_type: u32,
    /// The variable's value: an int, a float's bits, or a string's address. The fields the game
    /// binds to a variable (`Character::health`, `Unit::accuracy`, ...) point here.
    #[at(0x18)]
    value: u32,
}

/// `ScriptEntry::value_type` of an int.
pub const SCRIPT_INT: u32 = 1;
/// `ScriptEntry::value_type` of a float.
pub const SCRIPT_FLOAT: u32 = 2;
/// `ScriptEntry::value_type` of a string (the value is its address).
pub const SCRIPT_STRING: u32 = 4;

/// The game's pool of names (`script_name_id`): zero-terminated names one after another.
const NAME_POOL: u32 = 0x0065_9120;
/// The pool's size.
const NAME_POOL_SIZE: u32 = 0x1_9000;

impl ScriptEntry {
    /// Its name, from the pool (None for an offset outside it).
    pub fn name_text(self) -> Option<String> {
        let id = self.name_id().get();
        (id < NAME_POOL_SIZE).then(|| String::from_utf8_lossy(&crate::machine::read_cstr(NAME_POOL + id)).into_owned())
    }
    /// Makes a string variable hold `text`, which must last (`GameStr::lasting`).
    pub fn set_text(self, text: GameStr) {
        self.value().set(text.0.get());
    }
}

/// A string variable's text, from its value (an address; empty for 0).
pub fn script_string(value: u32) -> String {
    if value < 0x1_0000 { String::new() } else { String::from_utf8_lossy(&crate::machine::read_cstr(value)).into_owned() }
}

impl ScriptInstance {
    /// Its entries, in list order, at most `limit` of them (a guard against a broken list).
    pub fn entries(self, limit: usize) -> impl Iterator<Item = ScriptEntry> {
        std::iter::successors(self.first().get(), |e| e.next().get()).take(limit)
    }
}

/// Script command Signature(n): signature_show(n), or signature_hide with -1; also run by the scriptlet runner f_004763f0.
#[game_function(0x004c_2200, untyped, sure)]
pub fn signature_command();

/// Registers a script command (name, handler); the item commands are registered in one long run of calls.
#[game_function(0x004c_2270, untyped, guess)]
pub fn script_register_command();

//! Dialogues.

use bridge_macros::{game_function, game_struct};
use crate::GameStr;
use crate::heroes::Hero;

/// The dialogue mode: a whole dialogue (a location's or a battle's, its update advancing it), or
/// one page at a time for a cutscene scriptlet (`DIALOG_DISPLAY`, whose wait advances it). A line
/// is a speaker's block; its text is shown in parts as long as the box holds, each part for its
/// share of the line's speech.
#[game_struct]
pub struct DialogueMode {
    /// The length of the line's speech in seconds; 2 for a line without speech.
    #[at(0x220)]
    speech_seconds: f64,
    /// The box's x (centred on the 640 screen when the dialogue loads).
    #[at(0x2b0)]
    x: i32,
    /// The number of lines.
    #[at(0x2bc)]
    line_count: i32,
    /// The line shown.
    #[at(0x2c0)]
    line: i32,
    /// The part of the line shown.
    #[at(0x2c4)]
    part: i32,
}

/// The walk mode's object, out of battle (`walk_mode_update`).
#[game_struct]
pub struct WalkMode {
    /// The ticks since the player last did something (`walk_mode_idle_check`).
    #[at(0x4)]
    idle_ticks: i32,
}

/// Once the walk mode's `idle_ticks` is above this, the heroes' idle talk starts (a minute).
pub const IDLE_TICKS: i32 = 0x708;

/// Starts Ovitz's idle line (dialogue_start, `idle_ov_01`): `walk_mode_idle_check` queues it on him for after his drink (`Character::queue_callback`).
#[game_function(0x0045_10f0, cdecl, sure)]
pub fn ovitz_idle_line(hero: Hero);

/// The heroes' idle talk, once a tick from walk_mode_update: with an active hero and at least two in the party, counts `idle_ticks`, from 0 again at a mouse button held or a key pressed; past `IDLE_TICKS`, from 0 again and the active hero's line starts (`idle_%s_01` of hero_code; Ovitz plays "medicine" first and speaks after it), true; hooked (idle_lines.rs: the heroes take turns).
#[game_function(0x0045_1110, thiscall, sure, hook = replace)]
pub fn walk_mode_idle_check(mode: WalkMode) -> bool;

/// Reads a dialogue (thiscall, six arguments, ret 18h): its lines, speakers and speech; centres the box on the 640 screen, x = (280h - width) / 2 (+0x2b0; moved per frame by the draws' hooks), y from 0x64f27c (+0x2b4).
#[game_function(0x0045_8910, untyped, guess)]
pub fn dialogue_load();

/// Ends the dialogue (thiscall): keeps its +0x2b8 in 0x651cbc, then f_00458ff0; called after the last line.
#[game_function(0x0045_9160, untyped, guess)]
pub fn dialogue_finish();

/// Shows the line's next part, else the next line (`dialogue_line_start`), else ends a whole dialogue (`dialogue_finish`); false only for a next part. A left click's action, and the speech timer's (`dialogue_tick`).
#[game_function(0x0045_93c0, thiscall, sure)]
pub fn dialogue_next(this: DialogueMode) -> bool;

/// A hero's two-letter code in the dialogues' and speeches' file names, in a buffer of its own: Sullivan su, Ovitz ov, Trantigne tr, Bt bt, MacFadden ma, Hutchens hu, Medusa me, Slavsky sl; a name it doesn't know leaves the code before.
#[game_function(0x0045_94a0, cdecl, guess)]
pub fn hero_code(name: GameStr) -> GameStr;

/// Starts the current line (thiscall): its speech ("%s_%s_%02d.wav", the speech's length at +0x220, 0 when the line has none) and each part's share of it (floats from +0x230), the timer at +0x228 cleared; only when speech is on (0x64f21c).
#[game_function(0x0045_97d0, untyped, sure)]
pub fn dialogue_line_start();

/// Shows the given line as a scriptlet's page (thiscall, the line; ret 4): `dialogue_line_start`.
#[game_function(0x0045_9a00, untyped, sure)]
pub fn dialogue_show_page();

/// The speech timer, once a tick: with speech on, adds 1/30 s (0x508e18) to +0x228 and, once the part's share is up, calls `dialogue_next`; true when the dialogue or page is over. Hooked (testing/dialogue_skip.rs: `--skip-dialogues`).
#[game_function(0x0045_9a20, thiscall, sure, hook = replace)]
pub fn dialogue_tick(this: DialogueMode) -> bool;

/// The dialogue mode's update (vtable 0x508df8, slot 1), for a whole dialogue: `dialogue_tick`, Space ends the dialogue (unless 0x54c465), a left click `dialogue_next`.
#[game_function(0x0045_9ad0, untyped, sure)]
pub fn dialogue_update();

/// The dialogue mode's draw (vtable 0x508df8): the battle panel, then the box, the speaker's portrait, name and wrapped lines (395 wide) from x, y at +0x2b0, +0x2b4.
#[game_function(0x0045_9b40, thiscall, guess, hook = replace)]
pub fn dialogue_draw(this: DialogueMode);

/// The dialogue mode's second draw (vtable 0x508df8, slot 4): while the line shown has a speaker (the line's +0x14) who is in the location (the speaker's +0x5c), a ring under the speaker (`ground_disc_draw`, disturb.3df loaded by `dialogue_load` into +0x2a8, size 350, green pulsing with |sin| of the clock; Medusa's (kind 0x8e) moved while her frame is 0x4a3-0x4dc); then the box's rectangle (f_0040c7d0) at x, y (+0x2b0, +0x2b4), the box's width (0x64f264) and colour.
#[game_function(0x0045_9e60, thiscall, guess, hook = replace)]
pub fn dialogue_box_draw(this: DialogueMode);

/// dialogue_box_draw's call of ground_disc_draw for the ring under the speaker.
pub const SPEAKER_RING: crate::Caller = crate::Caller(0x0045_9fc5);

/// dialogue_draw's call of draw_text for the speaker's name (x + 70, over the portrait's right edge).
pub const SPEAKER_NAME: crate::Caller = crate::Caller(0x0045_9cad);

/// Starts a whole dialogue (dialogue_load on the one dialogue mode, current until it ends): its section, its file, a name (the idle talk's "no name") and two flags (the idle talk's 0, 1).
#[game_function(0x0045_b400, cdecl, sure)]
pub fn dialogue_start(section: GameStr, file: GameStr, name: GameStr, a: u32, b: u32);

/// Draws the scriptlet's dialogue from now on (1), or not (0): `DIALOG_DISPLAY` does the first, the end of its wait the second.
#[game_function(0x0045_b430, cdecl, sure)]
pub fn dialogue_page_visible(visible: u32);

/// A scriptlet's `DIALOG_DISPLAY(n)` (cdecl, the page): `dialogue_show_page` on the scriptlet's dialogue.
#[game_function(0x0045_b440, cdecl, sure)]
pub fn dialogue_page_show(page: i32);

/// The scriptlets' dialogue.
pub const SCRIPTLET_DIALOGUE: DialogueMode = DialogueMode(crate::value::fixed(0x0064_ef40));

/// The scriptlet's wait for its page, once a tick: `dialogue_tick` on the scriptlet's dialogue; true ends the wait.
#[game_function(0x0045_b450, untyped, sure)]
pub fn dialogue_page_tick();

/// The scriptlet's wait for its page, on a left click's release: `dialogue_next` on the scriptlet's dialogue; true ends the wait.
#[game_function(0x0045_b480, untyped, sure)]
pub fn dialogue_page_next();

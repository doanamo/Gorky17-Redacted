//! Battles: the modes the battle is in, the battle panel, the enemies' turn.
//!
//! In a battle the game is in one *mode* at a time (`CURRENT_MODE`); each mode has an update and
//! a draw function in its vtable. The normal mode's update (`battle_mode_update`) first gives the
//! mouse to the battle panel (`battle_panel_update`) and only looks at the battle ground when the
//! panel took nothing. The modes that pick a target (aiming, giving or using an item, ...) have
//! a cancel function that puts the previous mode back.

use bridge_macros::{game_function, game_struct};
use crate::Var;
use crate::heroes::Hero;
use crate::items::Item;

/// A battle mode's object (also the out-of-battle item modes).
#[game_struct]
pub struct BattleMode {}

/// The use mode's object (`use_item_mode_update`): a hero uses an item on a target.
#[game_struct]
pub struct UseItemMode {
    /// The item being used.
    #[at(0x68)]
    item: Option<Item>,
    /// The mode that was current before (its cancel makes it current again).
    #[at(0x6c)]
    previous: Option<BattleMode>,
}

impl BattleMode {
    /// The mode as the use mode, for the use mode's own object (`use_item_mode_update`'s).
    pub fn as_use_item_mode(self) -> UseItemMode {
        UseItemMode(self.0)
    }
}

/// The current mode.
pub const CURRENT_MODE: Var<Option<BattleMode>> = Var::at(0x0065_1cbc);
/// The battle panel is shown (the normal mode tests it before `battle_panel_update`).
pub const PANEL_SHOWN: Var<bool> = Var::at(0x0052_47d0);
/// Non-zero while a battle runs (the inventory and the item list act differently then).
pub const BATTLE_RUNNING: Var<u32> = Var::at(0x0069_6ea0);
/// The action points a hero must keep after its next action's cost; below it, the inventory
/// greys the hero's portrait.
pub const ACTION_POINT_LIMIT: Var<f32> = Var::at(0x0050_8360);

/// A unit on the battle ground: a hero or an enemy.
#[game_struct]
pub struct Unit {
    /// Its countdown, in ticks, for the wait actions (`ACTION_WAIT_*`).
    #[at(0x32bc)]
    action_wait: i32,
    /// Its current action, or none.
    #[at(0x2_4568)]
    action: Option<Action>,
    /// Its square on the battle grid (the planner moves it to each square it tries, then back).
    #[at(0x2_4600)]
    grid_x: i32,
    #[at(0x2_4604)]
    grid_y: i32,
    /// Points at its walk range (`walk_range` in its script): the action points the enemy
    /// planner's search starts with, and how far a hero's threat reaches (`hero_threat_map`).
    #[at(0x2_48b0)]
    walk_range: Option<Var<i32>>,
    /// Non-zero (as for most enemies) while there are points to go to (`GOAL_POINT_COUNT`): the
    /// planner then pulls it to the nearest 10000 times as hard; cleared when it gets there.
    #[at(0x2_4904)]
    heading_to_points: u32,
    /// Points at the script variables that steer the enemy planner (`RUNTIME.md`, "Enemy AI"):
    /// `aiMode` (0 nearest hero, 1 the `aiTarget` hero, 2 no plan, 3 guard a point),
    /// `aicPlayerDist`, `aicGuardDist`, `aicAttack`, `aicDefense`, `moveLock`, `attackLock`.
    #[at(0x2_4a24)]
    ai_mode: Option<Var<i32>>,
    #[at(0x2_4a28)]
    ai_player_distance: Option<Var<i32>>,
    #[at(0x2_4a2c)]
    ai_guard_distance: Option<Var<i32>>,
    #[at(0x2_4a30)]
    ai_attack: Option<Var<i32>>,
    #[at(0x2_4a34)]
    ai_defense: Option<Var<i32>>,
    #[at(0x2_4a38)]
    move_lock: Option<Var<i32>>,
    #[at(0x2_4a3c)]
    attack_lock: Option<Var<i32>>,
}

/// How many points (units, listed at 0x6c1270) the enemies with heading_to_points set go to; 0
/// in most battles.
pub const GOAL_POINT_COUNT: Var<i32> = Var::at(0x006c_1290);

/// The battle grid: cells of 0x30 bytes, each with one threat byte per hero
/// (`hero_threat_map`, `threat_at`).
#[game_struct]
pub struct BattleGrid {
    /// Its cells, row by row: bit 0 of the first byte set on floor a unit can stand on, the unit
    /// standing there at +0xc, the heroes' threat bytes from +0x10.
    #[at(0x98)]
    cells: u32,
    /// Its size in cells.
    #[at(0xa4)]
    width: i32,
    #[at(0xa8)]
    height: i32,
}

/// The battle's grid.
pub const GRID: Var<Option<BattleGrid>> = Var::at(0x0069_6ea8);

/// A cell of the battle grid: floor a unit can stand on, and what stands there.
#[derive(Clone, Copy, Debug)]
pub struct GridCell {
    pub floor: bool,
    pub unit: Option<crate::world::WorldObject>,
}

impl BattleGrid {
    /// The cell at (x, y); none outside the grid.
    pub fn cell(self, x: i32, y: i32) -> Option<GridCell> {
        let (width, height) = (self.width().get(), self.height().get());
        if x < 0 || y < 0 || x >= width || y >= height {
            return None;
        }
        let at = self.cells().get().wrapping_add(((width * y + x) * 0x30) as u32);
        Some(GridCell {
            floor: crate::machine::rd8(at) & 1 != 0,
            unit: std::num::NonZeroU32::new(crate::machine::rd32(at + 0xc)).map(crate::world::WorldObject),
        })
    }
}

/// The enemy planner's best plan so far (`enemy_plan_score` keeps it, `enemy_plan_commit`
/// queues it): its score, `i32::MIN` before the search.
pub const PLAN_SCORE: Var<i32> = Var::at(PLAN_START);
/// Where the best plan starts in memory (its score).
const PLAN_START: u32 = 0x006c_4bc8;
/// The best plan's path: squares (x, y as two ints) from the start, `PLAN_LENGTH` of them.
const PLAN_PATH: u32 = 0x006c_4bcc;
/// The number of squares in the best plan's path (the start included).
pub const PLAN_LENGTH: Var<i32> = Var::at(0x006c_4ccc);
/// The path step the best plan attacks from.
pub const PLAN_ATTACK_STEP: Var<i32> = Var::at(0x006c_4cd8);
/// The attack the best plan makes (an object with the attack's vtable); 0 for none.
pub const PLAN_ATTACK: Var<u32> = Var::at(0x006c_4cdc);
/// The planner's best plan as a whole: score, path, length, target square, attack step and
/// attack (0x6c4bc8 to 0x6c4ce0).
const PLAN_WORDS: usize = 70;

/// A copy of the enemy planner's best plan (`plan_snapshot`).
pub struct PlanSnapshot([u32; PLAN_WORDS]);

/// Copies the enemy planner's best plan.
pub fn plan_snapshot() -> PlanSnapshot {
    PlanSnapshot(std::array::from_fn(|i| crate::machine::rd32(PLAN_START + i as u32 * 4)))
}

impl PlanSnapshot {
    /// Puts the copied plan back.
    pub fn restore(&self) {
        for (i, word) in self.0.iter().enumerate() {
            crate::machine::wr32(PLAN_START + i as u32 * 4, *word);
        }
    }
}

/// The square at `step` of the best plan's path (0: where the enemy stands).
pub fn plan_square(step: i32) -> (i32, i32) {
    let at = PLAN_PATH + step.clamp(0, 31) as u32 * 8;
    (crate::machine::rd32(at) as i32, crate::machine::rd32(at + 4) as i32)
}

/// An action in a unit's queue.
#[game_struct]
pub struct Action {
    /// What it does (`ACTION_WAIT_*`, ...).
    #[at(0x0)]
    kind: u32,
}

/// An action kind: the wait an enemy queues before attacking (15 ticks).
pub const ACTION_WAIT_BEFORE_ATTACK: u32 = 0x32;
/// An action kind: the wait showing the attacker and the target (45 ticks, the camera on them).
pub const ACTION_WAIT_SHOWING_TARGET: u32 = 0x33;

/// Non-zero during the enemies' turn (enemy_turn_start sets it, enemy_turn_end clears it).
pub const ENEMY_TURN_RUNNING: Var<u32> = Var::at(0x006c_4e88);

/// The enemies' turn waits while these countdowns (in ticks) run (`enemy_turn_update`):
/// before the turn's first enemy (80; 90 after a spawning unit's turn).
pub const ENEMY_TURN_START_WAIT: Var<i32> = Var::at(0x006c_4ea0);
/// After an enemy whose plan ends in an attack, before the next enemy (80).
pub const ENEMY_TURN_AFTER_ATTACK_WAIT: Var<i32> = Var::at(0x006c_4ea4);
/// After each start- or end-of-turn effect shown on a unit (60).
pub const ENEMY_TURN_EFFECT_WAIT: Var<i32> = Var::at(0x006c_4ebc);
/// The enemy acting now (none between enemies).
pub const ACTING_ENEMY: Var<Option<Unit>> = Var::at(0x006c_4e8c);

/// A unit's busy countdown (+0x319c) above 0: 3 while it moves, then counts down; enemy_turn_update waits on the acting enemy until it is 0.
#[game_function(0x0042_2590, untyped, sure)]
pub fn unit_busy();

/// Starts a unit's current action (+0x24568) by its kind; the wait actions 0x32 and 0x33 set the countdown +0x32bc to 15 and 45 and the camera mode 0x6c4eac to 90 (enemy_turn.rs).
#[game_function(0x0042_3680, untyped, guess)]
pub fn unit_action_start();

/// One tick of a unit's current action, true when it is done: kind 0x16 counts down its own ticks (an animation's length), 0x32 and 0x33 the countdown +0x32bc.
#[game_function(0x0042_4df0, untyped, guess)]
pub fn unit_action_done();

/// Out of battle, the mode giving an item (the panel's give button, then an item from the list; tooltip 0x1f7/0x20a; this+0x68 the item): a left click on another hero gives it (or opens the count dialog when the hero has more of it), right click cancels; hooked (aim.rs).
#[game_function(0x0045_0770, thiscall, sure, hook = replace)]
pub fn give_item_mode_update(mode: BattleMode) -> u32;

/// Leaves the give mode: back to the previous mode.
#[game_function(0x0045_0a90, thiscall, guess)]
pub fn give_item_mode_cancel(mode: BattleMode);

/// Thiscall on the use mode, (item): remembers the current mode (+0x6c) and the item (+0x68), makes itself current.
#[game_function(0x0045_0ad0, untyped, sure)]
pub fn use_item_mode_enter();

/// Out of battle, the mode using an item (picked in the item list or the hand; tooltip 0x12 healing or 0x4, 0x20b; this+0x68 the item, +0x6c the previous mode): a left click on a hero calls use_healing_item, then the mode ends; hooked (aim.rs, item_reuse.rs: the next item of the kind stays picked).
#[game_function(0x0045_0af0, thiscall, sure, hook = replace)]
pub fn use_item_mode_update(mode: BattleMode) -> u32;

/// Fastcall on the use mode: the previous mode (+0x6c) becomes current again.
#[game_function(0x0045_0e80, thiscall, sure)]
pub fn use_item_mode_cancel(mode: BattleMode);

/// The normal battle mode's per-frame update: gives the mouse to battle_panel_update first, then the ground.
#[game_function(0x0045_1240, untyped, guess)]
pub fn battle_mode_update();

/// Stdcall (x, y): the screen point (only x < 640, y < 480) to a 3D pick (f_00496640) and a map point, then acts on it (f_00427780) with a sound for yes or no; its 640 is fixed (widescreen: clicks right of 640 ignored).
#[game_function(0x0045_1630, untyped, guess)]
pub fn ground_point_act();

/// Starts the battle summary (mode 0x650460, vtable 0x508c40): box at x 10 (a width patch: centred), y 50, the heroes' rows, the scroll bar, the Close rectangle 0x524788 moved once; hooked (widescreen.rs).
#[game_function(0x0045_1d70, thiscall, sure, hook = replace)]
pub fn battle_summary_start(this: BattleSummary);

/// The battle summary's per-frame update (its rows, scroll bar, the Close button at 0x524788); hooked: the box, scroll bar and button re-placed when the frame's width changes (widescreen.rs).
#[game_function(0x0045_1f60, thiscall, sure, hook = replace)]
pub fn battle_summary_update(this: BattleSummary) -> u32;

/// Draws the battle summary from its x, y (+0x260, +0x264): frame, each hero's row (portrait, name, results), Close; hooked as the update.
#[game_function(0x0045_2120, thiscall, sure, hook = replace)]
pub fn battle_summary_draw(this: BattleSummary);

/// The attack aiming mode's per-frame update: right click cancels, left click attacks the tile under the mouse; hooked (aim.rs) so a click on the battle panel cancels.
#[game_function(0x0045_2520, thiscall, sure, hook = replace)]
pub fn aim_mode_update(mode: BattleMode) -> u32;

/// Draws the aiming mode's panel and the crosshair at the mouse (frame 6 + hit chance / 10).
#[game_function(0x0045_26a0, untyped, sure)]
pub fn aim_mode_draw();

/// Leaves the aiming mode: back to the previous mode (and the defend animation if a defend was on).
#[game_function(0x0045_2a00, thiscall, sure)]
pub fn aim_mode_cancel(mode: BattleMode);

/// Per-frame update of a ground-click mode (cursor frame 5, tooltip 0x1fa): right click cancels; hooked (aim.rs).
#[game_function(0x0045_2ac0, thiscall, guess, hook = replace)]
pub fn target_ground_mode_update(mode: BattleMode) -> u32;

/// Leaves the ground-click mode: back to the previous mode.
#[game_function(0x0045_2e50, thiscall, guess)]
pub fn target_ground_mode_cancel(mode: BattleMode);

/// Per-frame update of the mode entered by clicking the active hero: a click on a tile next to it acts; calls the panel but does not stop for it; hooked (aim.rs).
#[game_function(0x0045_2ec0, thiscall, guess, hook = replace)]
pub fn step_mode_update(mode: BattleMode) -> u32;

/// Draws one pulsing arrow (a quad) on the field next to the hero being turned (side 0-3), sized by sin of FACING_ARROW_PHASE.
#[game_function(0x0045_3040, untyped, guess)]
pub fn facing_arrow_draw();

/// Draws facingArrow.3df on the free fields around the hero being turned (its field, from the active hero's +0x24600 and +0x24604); adds FACING_ARROW_STEP to FACING_ARROW_PHASE per call (facing_arrows.rs).
#[game_function(0x0045_3380, cdecl, sure, hook = replace)]
pub fn facing_arrows_draw(field_x: i32, field_y: i32);

/// The facing arrows' pulse, in radians: their size swings with its sine.
pub const FACING_ARROW_PHASE: Var<f32> = Var::at(0x0065_1c9c);
/// What each `facing_arrows_draw` adds to FACING_ARROW_PHASE (a constant, 1.0).
pub const FACING_ARROW_STEP: Var<f32> = Var::at(0x0052_47a0);

/// Leaves the step mode: back to the previous mode.
#[game_function(0x0045_3680, thiscall, guess)]
pub fn step_mode_cancel(mode: BattleMode);

/// give_item_mode_update in a battle (this+0x6c the item, +0x68 the previous mode), with a distance check; hooked (aim.rs).
#[game_function(0x0045_36e0, thiscall, sure, hook = replace)]
pub fn battle_give_item_mode_update(mode: BattleMode) -> u32;

/// Leaves the battle give mode: back to the previous mode.
#[game_function(0x0045_3c80, thiscall, guess)]
pub fn battle_give_item_mode_cancel(mode: BattleMode);

/// use_item_mode_update in a battle (this+0x6c the item, +0x68 the previous mode): battle_use_healing_item, the hero's action for the turn; hooked (aim.rs).
#[game_function(0x0045_3ce0, thiscall, sure, hook = replace)]
pub fn battle_use_item_mode_update(mode: BattleMode) -> u32;

/// Leaves the battle use mode: back to the previous mode.
#[game_function(0x0045_4230, thiscall, guess)]
pub fn battle_use_item_mode_cancel(mode: BattleMode);

/// Makes the game over screen (object 0x64fdc0, vtable 0x508d10) the current mode, 90 ticks to wait, and allocates its picture buffer (0x96064 bytes, 640 x 480); also the debug key 0x67; hooked (widescreen.rs: a buffer for the widest frame).
#[game_function(0x0045_4350, thiscall, sure, hook = replace)]
pub fn game_over_start(this: BattleMode);

/// The game over mode.
pub const GAME_OVER_MODE: BattleMode = BattleMode(crate::value::fixed(0x0064_fdc0));
/// The victory mode (the heroes' victory animation, then the battle summary).
pub const VICTORY_MODE: BattleMode = BattleMode(crate::value::fixed(0x0064_fd68));

/// The game over screen's own fields.
#[game_struct]
pub struct GameOverScreen {
    /// Its picture: a 640 x 480 copy of the screen and a header (game_over_start allocates it).
    #[at(0x10)]
    picture: Option<crate::crt::HeapBlock>,
}
pub const GAME_OVER_SCREEN: GameOverScreen = GameOverScreen(crate::value::fixed(0x0064_fdc0));
/// game_over_draw's call of screen_rect_draw (its picture).
pub const GAME_OVER_PICTURE_DRAW: crate::Caller = crate::Caller(0x0045_46f4);

/// The battle summary (a mode).
#[game_struct]
pub struct BattleSummary {
    /// The box's place.
    #[at(0x260)]
    x: i32,
    #[at(0x264)]
    y: i32,
    /// Its scroll bar's x (the scroll bar object at +0x268 keeps it at its +8).
    #[at(0x270)]
    scroll_x: i32,
}
/// The summary's Close button rectangle, and whether it is still unmoved (battle_summary_start
/// moves it by the box's place the first time).
pub const SUMMARY_CLOSE_RECT: crate::sprites::Rect = crate::sprites::Rect(crate::value::fixed(0x0052_4788));
pub const SUMMARY_CLOSE_RECT_UNMOVED: Var<u32> = Var::at(0x0052_479c);

/// A battle message (the turn texts, the texts at map points).
#[game_struct]
pub struct ScreenMessage {
    /// The point its text is centred on.
    #[at(0x2fc)]
    x: i32,
    /// Set when pinned to the screen (only the turn texts), else at a map point.
    #[at(0x304)]
    pinned: u32,
}

/// The game over mode's update: after the wait fades the location out, copies the screen's 640 x 480 into the buffer (screen_rect_copy; widened by a width patch), then the YES/NO choice by the mouse's y (above 340: yes) and keys.
#[game_function(0x0045_4380, untyped, sure)]
pub fn game_over_update();

/// The game over mode's draw: the copied still (screen_rect_draw at 0, 0); its texts (f_00454620, f_00454700) are centred on x 320.0 with draw_menu_text.
#[game_function(0x0045_46d0, untyped, sure)]
pub fn game_over_draw();

/// A battle won: the heroes play their victory animation (kind 0x12), the victory mode 0x64fd68 becomes current (90 and 150 ticks); --victory calls it.
#[game_function(0x0045_4890, thiscall, sure)]
pub fn victory_start(this: BattleMode);

/// The victory mode's update: counts down, plays the music 'victory', then (or on a click) victory_end.
#[game_function(0x0045_48f0, untyped, guess)]
pub fn victory_update();

/// Leaves the victory mode for the battle summary (battle_summary_start on 0x650460).
#[game_function(0x0045_4a70, untyped, guess)]
pub fn victory_end();

/// Starts the enemy's turn display: makes the "Enemy Turn" screen message (string 0x206) at x 320 (push 140h), y 250, scale 1.5, pinned to the screen.
#[game_function(0x0045_4b10, untyped, guess)]
pub fn enemy_turn_text();

/// The enemy turn mode's per-tick update (vtable 0x508d40): f_00454df0, then enemy_turn_update; hooked (enemy_turn.rs: shorter pauses).
#[game_function(0x0045_4c80, thiscall, sure, hook = replace)]
pub fn enemy_turn_mode_update(mode: BattleMode) -> u32;

/// Makes a unit the selected one (this 0x650710; arg 2 set: the camera glides to it, f_004c9100, and a sound); battle modes call it after a step or a ground action.
#[game_function(0x0045_5490, untyped, guess)]
pub fn unit_select();

/// Starts the player's turn display: the "Player Turn" screen message (string 0x205, x 320, y 250, pinned to the screen) and a camera glide to a point (f_004c9100); from f_00498310, f_00498550 (was battle_message_glide).
#[game_function(0x0045_b1b0, untyped, guess)]
pub fn player_turn_start();

/// Enters the give mode out of battle with an item (f_00450750 on its mode object); the item list's pick.
#[game_function(0x0045_b380, cdecl, sure)]
pub fn enter_give_item_mode(item: Item);

/// Enters the use mode out of battle with an item (use_item_mode_enter on its mode object); the item list's click.
#[game_function(0x0045_b390, cdecl, sure)]
pub fn enter_use_item_mode(item: Item);

/// Enters the give mode in a battle with an item (f_004536c0 on its mode object); the item list's pick.
#[game_function(0x0045_b3a0, cdecl, sure)]
pub fn enter_battle_give_item_mode(item: Item);

/// victory_start on the victory mode 0x64fd68 (from the battle's end f_00498200 and a script command).
#[game_function(0x0045_b3c0, untyped, guess)]
pub fn victory_begin();

/// Enters the use mode in a battle with an item (f_00453cc0 on its mode object); the item list's click on an item that is not a weapon.
#[game_function(0x0045_b3d0, cdecl, sure)]
pub fn enter_battle_use_item_mode(item: Item);

/// Enters the aim mode with a weapon (f_004524d0 on its mode object); the item list's click on a weapon in a battle.
#[game_function(0x0045_b3e0, cdecl, sure)]
pub fn enter_aim_mode(item: Item);

/// The four corner brackets around the active hero (ACTIVE_HERO): frames 0-3 of the sprite set at 0x651ab0, at the hero's screen rectangle (character_screen_rect); called by mode draws; hooked (selection_brackets.rs).
#[game_function(0x0045_b920, cdecl, sure, hook = replace)]
pub fn selection_brackets_draw();

/// Thiscall on the battle grid, (user x, y, target x, y, item): as use_healing_item when the target is near enough, then the user's action is spent; 1 when in reach.
#[game_function(0x0047_ba50, untyped, sure)]
pub fn battle_use_healing_item();

/// Thiscall on a unit, (x, y, unused): takes it off its grid square and puts it on (x, y) (grid_x, grid_y); the enemy planner moves the enemy to each square it tries, then back.
#[game_function(0x0048_eed0, thiscall, sure)]
pub fn unit_grid_move(unit: Unit, x: i32, y: i32, unused: u32);

/// The heroes' threat on a grid square: the sum of its threat bytes, one per hero (hero_threat_map); only the enemy planner's scores call it; hooked (enemy_ai.rs: capped in the second search).
#[game_function(0x0049_4f90, thiscall, sure, hook = replace)]
pub fn threat_at(grid: BattleGrid, x: i32, y: i32) -> i32;

/// Battle tile picking (cdecl: pointers to a screen x, y, overwritten with the ground point): adds the camera's view, unprojects via f_00496790; ignores the zoom (widescreen.rs undoes it first).
#[game_function(0x0049_7b90, cdecl, guess, hook = replace)]
pub fn screen_to_ground(x: Var<i32>, y: Var<i32>) -> u32;

/// (opening) starts the enemies' turn: the EnemyStartTurn script, the turn's flags, the start countdown 0x6c4ea0 (80 ticks; 0 when opening is set: the battle's first turn, the enemies appearing).
#[game_function(0x0049_8310, untyped, sure)]
pub fn enemy_turn_start();

/// Ends the enemies' turn: counters cleared, player_turn_start unless it was the opening turn (returns 1 then).
#[game_function(0x0049_8550, untyped, guess)]
pub fn enemy_turn_end();

/// The enemies' turn, one tick: waits on the countdowns ENEMY_TURN_*_WAIT and the acting enemy (ACTING_ENEMY, unit_busy); picks the next enemy.
#[game_function(0x0049_8650, untyped, sure)]
pub fn enemy_turn_update();

/// Fastcall (enemy): plans the enemy's move and attack (`RUNTIME.md`, "Enemy AI"): lists the heroes and the enemy's attacks, PLAN_SCORE to i32::MIN, enemy_plan_step from its square with its walk range, unit_grid_move back; sets 0x6c4ea4 to 80 when the plan ends in an attack, then enemy_plan_commit (vtable 0xe4). Nothing in aiMode 2.
#[game_function(0x0049_8d30, untyped, sure)]
pub fn enemy_plan();

/// Thiscall on an enemy, (depth, x, y, action points left, then five path values starting 0): the planner's search (vtable 0xdc of every fighter class): with action points left, moves the enemy to (x, y), scores the square (vtable 0xe0: enemy_plan_score or a class's copy of it) and, unless moveLock, goes on to the 8 neighbours it can walk to (1.0 straight, 1.5 diagonal).
#[game_function(0x0049_8ed0, thiscall, sure)]
pub fn enemy_plan_step(unit: Unit, depth: i32, x: i32, y: i32, action_points: f32, a: u32, b: u32, c: u32, d: u32, e: u32);

/// The planner's score of the square a path ends on (vtable 0xe0; 13 classes have copies of it): the best attack along the path × aicAttack, minus threat_at × aicDefense, minus (no attack) or plus (attack) the walking distance to the nearest hero × aicPlayerDist; keeps the best in PLAN_SCORE and the plan after it.
#[game_function(0x0049_9170, untyped, sure)]
pub fn enemy_plan_score();

/// Fastcall (enemy): queues the best plan's actions: the walk along its path, the attack at PLAN_ATTACK_STEP (the waits 0x32, 0x33) when PLAN_ATTACK is set; hooked (enemy_ai.rs: a second search first when the plan has no attack).
#[game_function(0x0049_9770, fastcall, sure, hook = replace)]
pub fn enemy_plan_commit(unit: Unit);

/// Stdcall (x, y): the grid cell is floor with nobody on it (false outside the grid); path_distance's way through the grid and the enemy planner's steps ask it; hooked (enemy_ai.rs: heroes and enemies let through in a second search's distances).
#[game_function(0x0049_a0a0, stdcall, sure, hook = replace)]
pub fn grid_cell_free(x: i32, y: i32) -> bool;

/// Thiscall on the moving enemy, (x, y, target x, target y): the walking distance from a square to next to the target for its size (breadth-first, 1.0 straight, 1.5 diagonal; other units block), -1 when there is no way (the planner then counts 100); hooked (enemy_ai.rs: no way counts the straight distance in the second search).
#[game_function(0x0049_a630, thiscall, sure, hook = replace)]
pub fn path_distance(unit: Unit, x: i32, y: i32, target_x: i32, target_y: i32) -> f64;

/// Thiscall on a hero: fills the hero's threat layer of the battle grid: for every square it can walk to in its walk range, each square its attacks reach gets the hit's strength (the most of any); called for every hero (f_004982e0).
#[game_function(0x0049_af80, untyped, sure)]
pub fn hero_threat_map();

/// The hero whose portrait on the battle panel is under the mouse (0 if none or the panel is hidden).
#[game_function(0x004b_1a20, cdecl, sure, hook = replace)]
pub fn panel_portrait_at_mouse() -> Option<Hero>;

/// The battle panel's update: hover, button presses and releases, hero portraits; true when the mouse is over the panel.
#[game_function(0x004b_2440, cdecl, sure, hook = replace)]
pub fn battle_panel_update() -> bool;

/// Constructor of a battle message at a point (thiscall; x, y, text, ...; ret 10h): x, y at +0x2fc, +0x300 (message_init).
#[game_function(0x004c_8ac0, untyped, sure)]
pub fn screen_message_init();

/// The battle message's common setup: copies the text (+0x2d4, 32 bytes), colour, scale 1.0 (+0x318), state 1, x and y from a map point (+0x304 = 0: moves with the camera).
#[game_function(0x004c_8b50, untyped, guess)]
pub fn message_init();

/// Tick of a battle message such as a damage number (class 0x50925c, drawn by message_draw): fades in, holds, fades out (alpha +0x308) and rises (y in pixels +0x300 += +0x2d0).
#[game_function(0x004c_8c20, untyped, guess)]
pub fn message_update();

/// Draws a battle message: the text in the menu font (draw_menu_text) centred on +0x2fc, +0x300, minus the camera unless +0x304 is set (pinned: only the turn texts), faded by its state; hooked: pinned ones centred in the frame's width every frame (widescreen.rs).
#[game_function(0x004c_8d50, thiscall, sure, hook = replace)]
pub fn message_draw(this: ScreenMessage);

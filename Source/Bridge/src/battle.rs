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

/// The give mode's object out of battle (`GIVE_ITEM_MODE`).
#[game_struct]
pub struct GiveItemMode {
    /// The item being given.
    #[at(0x68)]
    item: Option<Item>,
}

/// The give mode's object in a battle (`BATTLE_GIVE_ITEM_MODE`).
#[game_struct]
pub struct BattleGiveItemMode {
    /// The item being given.
    #[at(0x6c)]
    item: Option<Item>,
}

impl BattleMode {
    /// The mode as the give mode out of battle, for its own object (`GIVE_ITEM_MODE`).
    pub fn as_give_item_mode(self) -> GiveItemMode {
        GiveItemMode(self.0)
    }
    /// The mode as the give mode in a battle, for its own object (`BATTLE_GIVE_ITEM_MODE`).
    pub fn as_battle_give_item_mode(self) -> BattleGiveItemMode {
        BattleGiveItemMode(self.0)
    }
    /// The mode as the use mode, for the use mode's own object (`use_item_mode_update`'s).
    pub fn as_use_item_mode(self) -> UseItemMode {
        UseItemMode(self.0)
    }
    /// The mode as the aiming mode, for the aiming mode's own object (`aim_mode_draw`'s).
    pub fn as_aim_mode(self) -> AimMode {
        AimMode(self.0)
    }
    /// The mode as the normal mode, for the normal mode's own object (`NORMAL_MODE`).
    pub fn as_normal_mode(self) -> NormalMode {
        NormalMode(self.0)
    }
}

/// The battle's normal mode's object (`NORMAL_MODE`).
#[game_struct]
pub struct NormalMode {
    /// While set the draw shows no unit's info (what sets it is not known).
    #[at(0x8)]
    info_off: bool,
    /// The object under the mouse, none while the mouse is on the panel or its popups (each
    /// update); its info is drawn last, over the panel, when its class shows one
    /// (`cursor_text_draw`).
    #[at(0x12d8)]
    pointed: Option<Unit>,
}

/// The aiming mode's object (`enter_aim_mode`): the weapon, the tiles it reaches, the tiles its
/// hit covers at the tile under the mouse.
#[game_struct]
pub struct AimMode {
    /// The weapon aimed.
    #[at(0x6c)]
    weapon: Option<Item>,
    /// How many tiles it reaches from the active hero (`weapon_reach`, on entering the mode).
    #[at(0x74)]
    reach_count: i32,
    #[at(0x78, stride = 4)]
    reach: [ReachTile],
    /// How many tiles a hit at the tile under the mouse covers (`weapon_area`, each update; 0
    /// off the battle ground).
    #[at(0x398)]
    area_count: i32,
    #[at(0x39c, stride = 2)]
    area: [AreaTile],
}

/// A tile a weapon reaches.
#[game_struct]
pub struct ReachTile {
    #[at(0x0)]
    x: i8,
    #[at(0x1)]
    y: i8,
    /// Which of the weapon's hit shapes (0-3) a hit there has (`weapon_area`).
    #[at(0x2)]
    shape: u8,
    /// The share of the weapon's damage a hit there does, in percent: 100 at the weapon's best
    /// range, less nearer or further (the crosshair's frame shows it in tenths).
    #[at(0x3)]
    efficiency: u8,
}

/// The tiles a weapon reaches, as `weapon_reach` writes them.
#[game_struct]
pub struct ReachList {
    #[at(0x0, stride = 4)]
    tile: [ReachTile],
}

/// A tile a hit covers.
#[game_struct]
pub struct AreaTile {
    #[at(0x0)]
    x: i8,
    #[at(0x1)]
    y: i8,
}

/// The current mode.
pub const CURRENT_MODE: Var<Option<BattleMode>> = Var::at(0x0065_1cbc);
/// The battle panel is shown (the normal mode tests it before `battle_panel_update`).
pub const PANEL_SHOWN: Var<bool> = Var::at(0x0052_47d0);
/// Non-zero while a battle runs (the inventory and the item list act differently then).
pub const BATTLE_RUNNING: Var<u32> = Var::at(0x0069_6ea0);
/// The action points a step takes: a hero with fewer left is out of moves.
pub const ACTION_POINT_LIMIT: Var<f32> = Var::at(0x0050_8360);

/// A unit on the battle ground: a hero or an enemy.
#[game_struct]
pub struct Unit {
    /// Its kind's id (its template's; the bestiary is keyed by it).
    #[at(0x58)]
    id: u32,
    /// Non-zero while a cutscene hides it ("away").
    #[at(0x3114)]
    away: u32,
    /// Non-zero from its action queue's first step (kind 1) to its last (kind 2): its busy
    /// countdown stays at 3 meanwhile.
    #[at(0x3194)]
    queue_running: u32,
    /// Its busy countdown (`unit_busy`): above 0 while it moves (3), then counting down.
    #[at(0x319c)]
    busy: i32,
    /// The item in its hand (a hero's weapon; a counter-attack needs one).
    #[at(0x3250)]
    hand: Option<Item>,
    /// Its armour, an item: a hero's worn armour, an enemy's from its template (the armour's
    /// value and immunities, `Item::armour_value`, `Item::immune`).
    #[at(0x3258)]
    armour: Option<Item>,
    /// Its countdown, in ticks, for the wait actions (`ACTION_WAIT_*`).
    #[at(0x32bc)]
    action_wait: i32,
    /// Its current action, or none.
    #[at(0x2_4568)]
    action: Option<Action>,
    /// Set by the script command AIEnemyAppear (from, to): the enemy is to walk in to its
    /// target square (appear_x, appear_y) while the enemies appear (`ENEMIES_APPEARING`);
    /// enemy_turn_update clears it as it queues the walk.
    #[at(0x2_45e8)]
    appear_pending: u32,
    #[at(0x2_45ec)]
    appear_x: i32,
    #[at(0x2_45f0)]
    appear_y: i32,
    /// Its square on the battle grid (the planner moves it to each square it tries, then back).
    #[at(0x2_4600)]
    grid_x: i32,
    #[at(0x2_4604)]
    grid_y: i32,
    /// Set once `enemy_turn_update`'s effect phases have handled it this turn (its start- or
    /// end-of-turn effects, f_004903d0).
    #[at(0x2_48a0)]
    effects_done: u32,
    /// Points at its fighting kind (an int): hits on kind 5 get no side or back bonus, every
    /// attack at a unit of kind 0x12 misses unless the attacker stands on tile 10, 18
    /// (`weapon_attack_roll`, `fighter_take_hit`).
    #[at(0x2_48a4)]
    kind: Option<Var<i32>>,
    /// Points at its walk range (`walk_range` in its script): the action points the enemy
    /// planner's search starts with, and how far a hero's threat reaches (`hero_threat_map`).
    #[at(0x2_48b0)]
    walk_range: Option<Var<i32>>,
    /// Points at its accuracy (a float, percent): the hit chance of its attacks with a weapon
    /// that can miss (`Item::can_miss`).
    #[at(0x2_48b4)]
    accuracy: Option<Var<f32>>,
    /// Points at its critical chance (`luck` in its script, the stats popup's Luck; a float,
    /// percent, at most 100): a hero's hit of more than 3 damage is critical (1.2 times) when
    /// two rolls of 0-100 both come out below it.
    #[at(0x2_48b8)]
    critical: Option<Var<f32>>,
    /// Points at its counter-attack chance (`counterAttack` in its script, a float, percent):
    /// a hero hit in the enemies' turn counters when `rand() % 1000` is at most 10 times it
    /// (`fighter_take_hit`; the heroes' scripts set 5 or 10).
    #[at(0x2_48bc)]
    counter_attack: Option<Var<f32>>,
    /// Points at its count of damaging hits taken toward rage (`rage` in its script):
    /// `fighter_take_hit` adds 1 per hit of more than 0 when `max_rage` is above 0, and at
    /// `max_rage` sets enraged and starts again from 0.
    #[at(0x2_48c0)]
    rage: Option<Var<i32>>,
    /// Points at the hits that enrage it (`max_rage` in its script, the stats popup's
    /// Calmness; 0: never). The script's own `calmness` variable is read by nothing.
    #[at(0x2_48c4)]
    max_rage: Option<Var<i32>>,
    /// Points at its own armour (an int): used instead of its armour item's value when higher.
    #[at(0x2_48d4)]
    armour_bonus: Option<Var<i32>>,
    /// Turns left burning (as `Character::burning`).
    #[at(0x2_48dc)]
    burning: i32,
    /// Turns left frozen (as `Character::frozen`): hits on it do 1.5 times the damage.
    #[at(0x2_48e0)]
    frozen: i32,
    /// Turns left flammable (fighter_start_state: 3, one more in the enemies' turn; not started
    /// while burning, which it refreshes instead): a hit of an attack in
    /// `items::IGNITING_ATTACK_KINDS` or of most of the heroes' guns and explosives sets it
    /// burning (unless its kind or armour is immune to fire; flammable_fire.rs) and clears it.
    #[at(0x2_48ec)]
    flammable: i32,
    /// Non-zero while it defends: hits on it do half the damage.
    #[at(0x2_48f0)]
    defending: u32,
    /// Above 0 when enraged (after `max_rage` hits taken, set to 1; the pills set 2): its
    /// attacks hit half as often and do twice the damage. A hero's end of turn (f_0048f790)
    /// takes 1 off, so rage set in the enemies' turn lasts the hero's next turn.
    #[at(0x2_48fc)]
    enraged: i32,
    /// Set by `fighter_take_hit` when its counter-attack roll succeeds (with a count at
    /// COUNTER_REQUESTS); `enemy_turn_update` then hands the hero to the player
    /// (`counter_attack_start`) and clears it.
    #[at(0x2_4900)]
    counter_pending: u32,
    /// Non-zero (as for most enemies) while there are points to go to (`GOAL_POINT_COUNT`): the
    /// planner then pulls it to the nearest 10000 times as hard; cleared when it gets there.
    #[at(0x2_4904)]
    heading_to_points: u32,
    /// Its action in this enemies' turn: 0 not yet, 1 done; 2 after the first of two (classes
    /// whose kind is 0xb or 0xc act twice a turn). `enemy_turn_update` lists the enemies not at 1.
    #[at(0x2_4908)]
    acted: i32,
    /// Points at how exposed it is (an int): each point closes a tenth of the gap between an
    /// attacker's accuracy and 100. It is the unit's size too: 1, 4 or 9 grid squares (1×1, 2×2
    /// or 3×3 from grid_x, grid_y up; `unit_grid_move`).
    #[at(0x2_4a14)]
    exposed: Option<Var<i32>>,
    /// Points at the script variables that steer the enemy planner (`Runtime/EnemyAI.md`, "Enemy AI"):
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

/// The units the enemies with heading_to_points set go to (GOAL_POINT_COUNT of them, at most 8):
/// the Decoys' Distractors, listed at each enemies' turn start (`enemy_turn_start`).
const GOAL_POINTS: u32 = 0x006c_1270;

/// The Decoys' Distractors made since the program started: the Decoy's hit (`f_004bdb40`) adds 1
/// and names the new one `Distractor<count>`. Neither saved nor reset, so the names depend on
/// the Decoys used before in that run of the program.
pub const DISTRACTOR_COUNT: Var<i32> = Var::at(0x006c_7ea8);

/// The `index`th unit the enemies with heading_to_points set go to (a Decoy's Distractor); none
/// past GOAL_POINT_COUNT.
pub fn goal_point(index: i32) -> Option<Unit> {
    if !(0..GOAL_POINT_COUNT.get().min(8)).contains(&index) {
        return None;
    }
    std::num::NonZeroU32::new(crate::machine::rd32(GOAL_POINTS + index as u32 * 4)).map(Unit)
}

/// The shared fighter class's vtable (the fighter constructor's, `f_0048e0a0`): its score
/// (vtable 0xe0) is `enemy_plan_score`.
const SHARED_FIGHTER_VTABLE: u32 = 0x0050_a128;

/// How many entries a fighter class's vtable has (58, up to the commit at 0xe4).
const FIGHTER_VTABLE_ENTRIES: u32 = 58;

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

impl GridCell {
    /// The unit standing there, as a battle unit.
    pub fn battle_unit(self) -> Option<Unit> {
        self.unit.map(|o| Unit(o.0))
    }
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

    /// Runs `f` with the units `lift` picks taken off their cells, and puts them back after: the
    /// game's reads of the grid (`grid_cell_free`) see those cells empty meanwhile. Only the
    /// cells change; the units keep their own squares.
    pub fn with_units_lifted<T>(self, lift: impl Fn(crate::world::WorldObject) -> bool, f: impl FnOnce() -> T) -> T {
        let (cells, count) = (self.cells().get(), (self.width().get() * self.height().get()).max(0) as u32);
        let mut lifted = Vec::new();
        for i in 0..count {
            let at = cells.wrapping_add(i * 0x30 + 0xc);
            if let Some(unit) = std::num::NonZeroU32::new(crate::machine::rd32(at)).map(crate::world::WorldObject)
                && lift(unit)
            {
                lifted.push((at, unit.0.get()));
                crate::machine::wr32(at, 0);
            }
        }
        let result = f();
        for (at, unit) in lifted {
            crate::machine::wr32(at, unit);
        }
        result
    }
}

/// How many units the enemy planner measures its distance to (`enemy_plan` lists them before
/// its search, in object-list order: each enabled unit that is a hero or the `aiTarget` unit and
/// not away; the score takes the nearest, or in aiMode 1 only `PLAN_AI_TARGET`).
pub const PLAN_HERO_COUNT: Var<i32> = Var::at(0x006c_4a84);
/// Where `enemy_plan` lists them: 8 places before its list of the enemy's attacks (0x6c4aa8,
/// counted at 0x6c4a80); it checks no bound.
const PLAN_HEROES: u32 = 0x006c_4a88;

/// The `index`th unit the enemy planner measures its distance to; none past PLAN_HERO_COUNT.
pub fn plan_hero(index: i32) -> Option<Unit> {
    if !(0..PLAN_HERO_COUNT.get().min(8)).contains(&index) {
        return None;
    }
    std::num::NonZeroU32::new(crate::machine::rd32(PLAN_HEROES + index as u32 * 4)).map(Unit)
}

/// The unit an enemy in aiMode 1 hunts (its `aiTarget` name, looked up by `enemy_plan`; the
/// enemy turns to aiMode 0 when no unit has that name).
pub const PLAN_AI_TARGET: Var<Option<Unit>> = Var::at(0x006c_4e90);

/// The enemy planner's best plan so far (`enemy_plan_score` keeps it, `enemy_plan_commit`
/// queues it): its score, `i32::MIN` before the search.
pub const PLAN_SCORE: Var<i32> = Var::at(PLAN_START);
/// Where the best plan starts in memory (its score).
const PLAN_START: u32 = 0x006c_4bc8;
/// The best plan's path: squares (x, y as two ints) from the start, `PLAN_LENGTH` of them.
const PLAN_PATH: u32 = 0x006c_4bcc;
/// The number of squares in the best plan's path (the start included).
pub const PLAN_LENGTH: Var<i32> = Var::at(0x006c_4ccc);
/// The square the best plan attacks (its target).
pub const PLAN_TARGET_X: Var<i32> = Var::at(0x006c_4cd0);
pub const PLAN_TARGET_Y: Var<i32> = Var::at(0x006c_4cd4);
/// The path step the best plan attacks from.
pub const PLAN_ATTACK_STEP: Var<i32> = Var::at(0x006c_4cd8);
/// The attack the best plan makes (the enemy's weapon); none without an attack.
pub const PLAN_ATTACK: Var<Option<Item>> = Var::at(0x006c_4cdc);
/// How many squares the committed plan's attack covers (`enemy_plan_commit` fills them from
/// the weapon's area method, vtable 0x108, before `attack_start`).
pub const PLAN_AREA_COUNT: Var<i32> = Var::at(0x006c_4ec8);
/// Where the committed plan's attack squares are: x, y as two signed bytes each.
const PLAN_AREA: u32 = 0x006c_3310;

/// The square `index` of the committed plan's attack (`PLAN_AREA_COUNT` of them).
pub fn plan_area_square(index: i32) -> (i32, i32) {
    let at = PLAN_AREA + index.clamp(0, 1023) as u32 * 2;
    (crate::machine::rd8(at) as i8 as i32, crate::machine::rd8(at + 1) as i8 as i32)
}
/// The battle's square overlays (`battle_overlays_draw`) switched on: the enemy's reach and
/// its own squares (set by the queued step 0x32), the hit area (0x33; both off when that wait
/// ends) and the move range (0x31, off at 0x32). The lists are filled by the enemy commit, and
/// the area, by the planner too.
pub const SHOW_REACH: Var<u32> = Var::at(0x006c_4ed0);
pub const SHOW_AREA: Var<u32> = Var::at(0x006c_4ed4);
pub const SHOW_MOVE_RANGE: Var<u32> = Var::at(0x006c_4ed8);

/// One of the square lists `battle_overlays_draw` draws.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Overlay {
    /// The squares the enemy can walk to, from where it stands (x, y as two words each).
    MoveRange,
    /// The squares its attack reaches from the attack square (x, y as signed bytes, 4 bytes
    /// each).
    Reach,
    /// The squares it covers on the attack square (x, y as two words each).
    Attacker,
    /// The squares the attack hits (`plan_area_square`).
    Area,
}

/// A list's contents, kept to be put back (`Overlay::save`).
pub struct SavedOverlay {
    list: Overlay,
    count: i32,
    bytes: Vec<u8>,
}

impl Overlay {
    /// Where the list and its count are, its entry size, how many entries fit (up to the next
    /// list), and whether its coordinates are bytes.
    const fn place(self) -> (u32, u32, u32, u32, bool) {
        match self {
            Overlay::MoveRange => (0x006c_13d0, 0x006c_4ecc, 8, 1000, false),
            Overlay::Reach => (0x006c_3ae0, 0x006c_4ec4, 4, 1000, true),
            Overlay::Attacker => (0x006c_12d0, 0x006c_12cc, 8, 32, false),
            Overlay::Area => (PLAN_AREA, 0x006c_4ec8, 2, 1000, true),
        }
    }
    fn count(self) -> u32 {
        let (_, count, _, capacity, _) = self.place();
        (crate::machine::rd32(count) as i32).clamp(0, capacity as i32) as u32
    }
    /// Its squares now.
    pub fn squares(self) -> Vec<(i32, i32)> {
        use crate::machine::{rd32, rd8};
        let (list, _, size, _, bytes) = self.place();
        (0..self.count())
            .map(|i| {
                let at = list + i * size;
                if bytes { (rd8(at) as i8 as i32, rd8(at + 1) as i8 as i32) } else { (rd32(at) as i32, rd32(at + 4) as i32) }
            })
            .collect()
    }
    /// Puts `squares` in the list (as many as fit).
    pub fn set_squares(self, squares: &[(i32, i32)]) {
        use crate::machine::{wr32, wr8};
        let (list, count, size, capacity, bytes) = self.place();
        let squares = &squares[..squares.len().min(capacity as usize)];
        for (i, &(x, y)) in squares.iter().enumerate() {
            let at = list + i as u32 * size;
            if bytes {
                wr8(at, x as i8 as u8);
                wr8(at + 1, y as i8 as u8);
            } else {
                wr32(at, x as u32);
                wr32(at + 4, y as u32);
            }
        }
        wr32(count, squares.len() as u32);
    }
    /// Its contents, to be put back with `restore`.
    pub fn save(self) -> SavedOverlay {
        let (list, count, size, _, _) = self.place();
        let bytes = (0..self.count() * size).map(|i| crate::machine::rd8(list + i)).collect();
        SavedOverlay { list: self, count: crate::machine::rd32(count) as i32, bytes }
    }
}

impl SavedOverlay {
    /// Puts the saved contents back.
    pub fn restore(&self) {
        let (list, count, _, _, _) = self.list.place();
        crate::machine::write_bytes(list, &self.bytes);
        crate::machine::wr32(count, self.count as u32);
    }
}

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

impl Hero {
    /// The hero as a battle unit.
    pub fn as_unit(self) -> Unit {
        Unit(self.0)
    }
}

impl Unit {
    /// A fighter (a world object that `is_fighter`) as a battle unit; none for anything else.
    pub fn of(object: crate::world::WorldObject) -> Option<Unit> {
        object.is_fighter().then(|| Unit(object.0))
    }
    /// An obstacle (`is_obstacle`: it has a fighter's fields and stands on the grid as one) as a
    /// battle unit; none for anything else.
    pub fn of_obstacle(object: crate::world::WorldObject) -> Option<Unit> {
        object.is_obstacle().then(|| Unit(object.0))
    }
    /// True when its class queues its plan with a commit of its own (vtable 0xe4; three fighter
    /// classes, 0x50d290, 0x50d378 and 0x50d718: one queues up to two attacks, one is put on its
    /// last square at the commit), not `enemy_plan_commit`.
    pub fn commits_own_way(self) -> bool {
        !self.object().has_entry(0xe4, enemy_plan_commit::FUNCTION)
    }
    /// Runs `search` with the planner scoring this unit's squares by `enemy_plan_score`, which
    /// follows a Decoy, when its class differs from the shared fighter class only in its own
    /// copy of the score (vtable 0xe0, which ignores Decoys) and its destructor (0x1c): the
    /// Garcia's class (classType 1; the other classes with a copy resist Decoys). The unit's
    /// vtable is the shared class's while `search` runs. Returns false, without running it,
    /// for any other class that has its own score.
    pub fn with_shared_score(self, search: impl FnOnce()) -> bool {
        use crate::machine::{rd32, wr32};
        let at = self.0.get();
        let own = rd32(at);
        if own == SHARED_FIGHTER_VTABLE {
            search();
            return true;
        }
        let differs_only_in_score = own != 0
            && (0..FIGHTER_VTABLE_ENTRIES)
                .map(|i| i * 4)
                .filter(|&slot| slot != 0xe0 && slot != 0x1c)
                .all(|slot| rd32(own + slot) == rd32(SHARED_FIGHTER_VTABLE + slot));
        if !differs_only_in_score {
            return false;
        }
        wr32(at, SHARED_FIGHTER_VTABLE);
        search();
        wr32(at, own);
        true
    }
    /// The unit as a world object.
    pub fn object(self) -> crate::world::WorldObject {
        crate::world::WorldObject(self.0)
    }
    /// The unit as a character (its place and angle).
    pub fn character(self) -> crate::characters::Character {
        crate::characters::Character(self.0)
    }
}

/// The battle tile under a screen point (`screen_to_ground`, its hooks included).
pub fn tile_at(x: i32, y: i32) -> (i32, i32) {
    let bytes: Vec<u8> = [x, y].iter().flat_map(|v| v.to_le_bytes()).collect();
    crate::value::with_stack_bytes(&bytes, |at| {
        let (x, y) = (Var::<i32>::at(at.get()), Var::<i32>::at(at.get() + 4));
        screen_to_ground(x, y);
        (x.get(), y.get())
    })
}

/// The unit under the mouse in the target modes (`unit_under_mouse` sets it each update; none
/// over an empty tile, a hidden or a deleted unit).
pub const HOVERED_UNIT: Var<Option<Unit>> = Var::at(0x0065_19e8);

/// What the player has found out about each kind of enemy: per kind, whether it is immune to
/// each of 8 damage types and its armour class, each hidden until a hit shows it (the icons
/// under its name, `cursor_text_draw`).
#[game_struct]
pub struct Bestiary {
    /// One entry per kind met, in the order met (`kind_count` of them, room for 50).
    #[at(0x0, stride = 0x30)]
    kind: [BestiaryKind],
    #[at(0x960)]
    kind_count: i32,
}
pub const BESTIARY: Bestiary = Bestiary(crate::value::fixed(0x006d_2070));

/// What the bestiary keeps for one kind.
#[game_struct]
pub struct BestiaryKind {
    /// The kind's id (`Unit::id`).
    #[at(0x0)]
    id: u32,
    /// Slots 1-8 (index 0-7, the `pr*` order of the scripts): 0 not immune, 1 immune, 2 immune
    /// and shown; then the armour class + 1 (`BESTIARY_ARMOUR`, negative until shown).
    #[at(0x4)]
    slot: [i32],
}
/// `bestiary_known`'s slot for the armour class (slots 1-8 are the immunities, in the order of
/// `Item::immune`).
pub const BESTIARY_ARMOUR: u32 = 9;
/// The bestiary's immunity slot for fire: the damage type and burning.
pub const IMMUNITY_FIRE: u32 = 1;
/// The bestiary's immunity slots for the two states that take turns away: freezing (frozen, the
/// liquid nitrogen thrower) and the tranquilizer (darts, the stun grenade, the stun gun).
pub const IMMUNITY_FREEZE: u32 = 5;
pub const IMMUNITY_TRANQUILIZER: u32 = 6;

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
/// An action kind: an enemy attack's last step: done once the attack's effects are over and any
/// counter-attack it brought has been played (COUNTERS_DUE, COUNTER_HERO).
pub const ACTION_AWAIT_COUNTERS: u32 = 0x34;
/// An action kind: a walk to the next path square (a world point): each tick a step of the
/// walk's speed; within 1.22 steps of the point it is put onto it and the step is done.
pub const ACTION_WALK: u32 = 0x11;
/// An action kind: a walk to a point over the walking grid (`character_walk_step` each tick),
/// out of battle; done within 1.22 steps of the point, which it is not put onto.
pub const ACTION_WALK_FREELY: u32 = 0x0;
/// An action kind: a turn on the spot to an angle (`character_turn_step` each tick).
pub const ACTION_TURN: u32 = 0x12;

/// Non-zero during the enemies' turn (enemy_turn_start sets it, enemy_turn_end clears it).
pub const ENEMY_TURN_RUNNING: Var<u32> = Var::at(0x006c_4e88);

/// The enemies' turn waits while these countdowns (in ticks) run (`enemy_turn_update`):
/// before the turn's first enemy (80), and 90 after each explosion of the turn's start
/// (`ENEMY_TURN_EXPLOSIONS`).
pub const ENEMY_TURN_START_WAIT: Var<i32> = Var::at(0x006c_4ea0);
/// The pause `enemy_turn_update` sets in `ENEMY_TURN_START_WAIT` after each explosion.
pub const EXPLOSION_PAUSE: i32 = 90;
/// The explosions at the enemies' turn's start (`enemy_turn_update`, before the start-of-turn
/// effects): 1 from enemy_turn_start (not the battle's first turn) while the objects are still to
/// go through: each time bomb (kind 0x1c, vtable +0xe8) and Incubus mine (kind 3,
/// `incubus_mine_explode`) not yet done this turn, in list order, the camera square
/// (`EXPLOSION_SQUARE_X`, `_Y`) set to its square first; one that explodes sets 2 and the pause
/// `EXPLOSION_PAUSE`, and the next update goes on to the next. 0 once none is left.
pub const ENEMY_TURN_EXPLOSIONS: Var<u32> = Var::at(0x006c_12c8);
/// The square of the last time bomb or mine `enemy_turn_update` went to (x): the camera's while
/// `ENEMY_TURN_EXPLOSIONS` is 2 (`enemy_turn_camera`).
pub const EXPLOSION_SQUARE_X: Var<i32> = Var::at(0x006c_12c4);
/// The square of the last time bomb or mine `enemy_turn_update` went to (y).
pub const EXPLOSION_SQUARE_Y: Var<i32> = Var::at(0x006c_12c0);
/// The square the acting enemy attacks (x), which `enemy_turn_camera` frames with the enemy while
/// its attack shows: set by `enemy_plan_commit` and the Messiah's own commit (0x4df8e0) from
/// `PLAN_TARGET_X`; the Schizo's (0x4e0d70) and the Puppet's (0x4e17b0) leave it as it was.
pub const ENEMY_CAMERA_TARGET_X: Var<i32> = Var::at(0x006c_4eb0);
/// The square the acting enemy attacks (y; `ENEMY_CAMERA_TARGET_X`).
pub const ENEMY_CAMERA_TARGET_Y: Var<i32> = Var::at(0x006c_4eb4);
/// After an enemy whose plan ends in an attack, before the next enemy (80).
pub const ENEMY_TURN_AFTER_ATTACK_WAIT: Var<i32> = Var::at(0x006c_4ea4);
/// After each start- or end-of-turn effect shown on a unit (60).
pub const ENEMY_TURN_EFFECT_WAIT: Var<i32> = Var::at(0x006c_4ebc);
/// The enemy acting now (none between enemies), or the unit whose start- or end-of-turn effect
/// shows (a hero too); while that unit is dead the effect phases wait until fighter_tick clears
/// it at the end of its fade-out (death_wait.rs).
pub const ACTING_ENEMY: Var<Option<Unit>> = Var::at(0x006c_4e8c);
/// The enemies' turn's effect phase: 1 the start-of-turn effects on the enemies (before their moves), 2 the end-of-turn effects on the heroes (after them, then the turn ends), 0 between (the main phase and the enemies appearing).
pub const ENEMY_EFFECT_PHASE: Var<u32> = Var::at(0x006c_4eb8);
/// Set while the enemies the battle's script adds this turn appear (CombatEnemiesAppear, after the main phase): each walks in, one after the other.
pub const ENEMIES_APPEARING: Var<u32> = Var::at(0x006c_4e9c);
/// 1 from enemy_turn_update's main phase (the enemies' own moves) to its next tick; 0 in its other phases. fighter_take_hit rolls a hero's counter-attack only while it is set.
pub const ENEMY_MAIN_PHASE: Var<u32> = Var::at(0x006c_4ee8);
/// How many heroes have a counter-attack due (fighter_take_hit counts each successful roll; enemy_turn_update counts them again as it hands them over).
pub const COUNTER_REQUESTS: Var<i32> = Var::at(0x006c_1294);
/// Set while counter-attacks are due: an attack's last step (kind `ACTION_AWAIT_COUNTERS`) sets it and waits, and enemy_turn_update hands the heroes over instead of planning.
pub const COUNTERS_DUE: Var<u32> = Var::at(0x0059_2a6c);
/// The hero counter-attacking now (none when none).
pub const COUNTER_HERO: Var<Option<Unit>> = Var::at(0x006c_4ee4);
/// Where `aim_mode_act` leaves the aim mode after the attack has started (its call of
/// `aim_mode_cancel` returns here).
pub const AIM_ACT_CANCEL: crate::Caller = crate::Caller(0x0045_269b);
/// Where `fighter_take_hit` rolls a hit hero's counter-attack (its call of `rand` returns here).
pub const COUNTER_ROLL: crate::Caller = crate::Caller(0x0049_14a4);
/// The facing mode's call of `fighter_face` (the player turning a hero; the game also turns
/// heroes by itself).
pub const FACING_MODE_FACE: crate::Caller = crate::Caller(0x0045_2fd0);

/// A unit's busy countdown (+0x319c) above 0: 3 while it moves, then counts down; enemy_turn_update waits on the acting enemy until it is 0; hooked (enemy_moves.rs: an enemy whose plan goes on by itself lets the turn move on).
#[game_function(0x0042_2590, fastcall, sure, hook = replace)]
pub fn unit_busy(unit: Unit) -> bool;

/// Takes the next step from a unit's action queue (queue_read) as its current action (+0x24568; none when the queue is empty) and starts it by its kind; the wait actions 0x32 and 0x33 set the countdown +0x32bc to 15 and 45 and the camera mode 0x6c4eac to 90 (enemy_turn.rs); character_update calls it when there is no current action or the current one is done; hooked (enemy_moves.rs: holds a step back).
#[game_function(0x0042_3680, fastcall, sure, hook = replace)]
pub fn unit_action_start(unit: Unit);

/// One tick of a unit's current action, true when it is done: `ACTION_WAIT` (0x16) counts down its own ticks, 0x32 and 0x33 the countdown +0x32bc, an animation step of kind 0x13 waits for its animation's end.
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

/// The walk mode's per-frame update (out of battle, the mode object 0x651c90): gives the mouse to battle_panel_update first, then the ground (its keys f_00451510).
#[game_function(0x0045_1240, untyped, sure)]
pub fn walk_mode_update();

/// The walk mode's draw (thiscall on the mode, vtable +8): the brackets, the panel while shown,
/// and over an object the player can use, the cursor from the set at 0x651b4c (centred on the
/// mouse) and its name, else the pointer.
#[game_function(0x0045_12b0, thiscall, guess)]
pub fn walk_mode_draw(mode: BattleMode);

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

/// The aim mode's click on a tile (thiscall on the mode, (hero, x, y)): attack_start from the hero's square at (x, y) with the mode's weapon (+0x6c), flag 1; when the attack starts (0) the mode is cancelled (aim_mode_cancel); hooked (battle_replay).
#[game_function(0x0045_2660, thiscall, sure, hook = replace)]
pub fn aim_mode_act(mode: BattleMode, hero: Unit, x: i32, y: i32);

/// Draws the aiming mode's panel, the hovered unit's info (cursor_text_draw) and the crosshair at the mouse (frame 6 + the tile's range efficiency / 10); hooked (attack_preview.rs).
#[game_function(0x0045_26a0, thiscall, sure, hook = replace)]
pub fn aim_mode_draw(mode: BattleMode);

/// Leaves the aiming mode: back to the previous mode (and the defend animation if a defend was on): a right click, the mode's weapon gone, or an attack that has started (AIM_ACT_CANCEL); in the enemies' turn it declines the counter-attack; hooked (battle_replay).
#[game_function(0x0045_2a00, thiscall, sure, hook = replace)]
pub fn aim_mode_cancel(mode: BattleMode);

/// Per-frame update of a ground-click mode (cursor frame 5, tooltip 0x1fa): right click cancels; hooked (aim.rs).
#[game_function(0x0045_2ac0, thiscall, guess, hook = replace)]
pub fn target_ground_mode_update(mode: BattleMode) -> u32;

/// Leaves the ground-click mode: back to the previous mode.
#[game_function(0x0045_2e50, thiscall, guess)]
pub fn target_ground_mode_cancel(mode: BattleMode);

/// Per-frame update of the mode entered by clicking the active hero: a click on a tile next to it acts; calls the panel but does not stop for it; hooked (aim.rs).
#[game_function(0x0045_2ec0, thiscall, guess, hook = replace)]
pub fn facing_mode_update(mode: BattleMode) -> u32;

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

/// Leaves the facing mode: back to the previous mode.
#[game_function(0x0045_3680, thiscall, guess)]
pub fn facing_mode_cancel(mode: BattleMode);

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

/// The battle's normal mode (vtable 0x508c20, its update battle_mode_update): the heroes' turn while no target is being picked.
pub const NORMAL_MODE: BattleMode = BattleMode(crate::value::fixed(0x0065_0710));
/// The aim mode (vtable 0x508c64, its update aim_mode_update): enter_aim_mode and counter_attack_start make it current with a weapon.
pub const AIM_MODE: BattleMode = BattleMode(crate::value::fixed(0x0064_ff30));
/// The give mode out of battle (its update give_item_mode_update): enter_give_item_mode makes it current with an item.
pub const GIVE_ITEM_MODE: BattleMode = BattleMode(crate::value::fixed(0x0065_1c18));
/// The give mode in a battle (its update battle_give_item_mode_update): enter_battle_give_item_mode makes it current with an item.
pub const BATTLE_GIVE_ITEM_MODE: BattleMode = BattleMode(crate::value::fixed(0x0064_fe48));
/// The end-of-turn mode (vtable 0x508d74): end_turn_mode_enter, end_turn_mode_update.
pub const END_TURN_MODE: BattleMode = BattleMode(crate::value::fixed(0x0064_fd24));
/// The game over mode.
pub const GAME_OVER_MODE: BattleMode = BattleMode(crate::value::fixed(0x0064_fdc0));
/// The victory mode (the heroes' victory animation, then the battle summary).
pub const VICTORY_MODE: BattleMode = BattleMode(crate::value::fixed(0x0064_fd68));

/// The game over screen's own fields.
#[game_struct]
pub struct GameOverScreen {
    /// The ticks left before the copy is taken; GAME_OVER_STILL once it is.
    #[at(0x8)]
    wait: i32,
    /// Its picture: a 640 x 480 copy of the screen and a header (game_over_start allocates it).
    #[at(0x10)]
    picture: Option<crate::crt::HeapBlock>,
}
pub const GAME_OVER_SCREEN: GameOverScreen = GameOverScreen(crate::value::fixed(0x0064_fdc0));
/// GameOverScreen's wait once the location has faded out and the copy is taken: game_over_draw draws it, the choices are up.
pub const GAME_OVER_STILL: i32 = -10;
/// game_over_draw's call of screen_rect_draw (its picture).
pub const GAME_OVER_PICTURE_DRAW: crate::Caller = crate::Caller(0x0045_46f4);

/// The enemies of one kind a hero defeated, as the battle summary shows them.
#[game_struct]
pub struct SummaryKill {
    /// The kind's picture (`icons\\` by the table at 0x523f00), none without one.
    #[at(0x0)]
    picture: Option<crate::sprites::SpriteSet>,
    /// The kind's id (`Unit::id`).
    #[at(0x4)]
    kind: u32,
    #[at(0x8)]
    count: i32,
}

/// A hero's row of the battle summary.
#[game_struct]
pub struct SummaryRow {
    #[at(0x0, stride = 0xc)]
    kill: [SummaryKill],
}

/// The battle summary (a mode).
#[game_struct]
pub struct BattleSummary {
    /// What each hero of the party defeated (`battle_summary_start` fills in as many kills as
    /// the hero's list has, the rest are left from an earlier battle).
    #[at(0x4, stride = 0x78)]
    row: [SummaryRow],
    /// The box's place.
    #[at(0x260)]
    x: i32,
    #[at(0x264)]
    y: i32,
    /// Its scroll bar's x (the scroll bar object at +0x268 keeps it at its +8).
    #[at(0x270)]
    scroll_x: i32,
}

/// The most heroes the summary has rows for, and the kinds a row has room for.
const SUMMARY_ROWS: u32 = 5;
const SUMMARY_KILLS: u32 = 10;

impl BattleSummary {
    /// Whether it is the current mode.
    pub fn is_open(self) -> bool {
        CURRENT_MODE.get().is_some_and(|m| m.0 == self.0)
    }
    /// The kinds of enemy whose picture `set` is (two kinds can share one).
    pub fn kinds_shown_by(self, set: crate::sprites::SpriteSet) -> impl Iterator<Item = u32> {
        let kills = (0..SUMMARY_ROWS).flat_map(move |r| (0..SUMMARY_KILLS).map(move |k| self.row(r).kill(k)));
        kills.filter(move |k| k.picture().get() == Some(set)).map(|k| k.kind().get())
    }
    /// Its scroll bar (a widget inside the mode; one hero's row per step, 102 pixels apart).
    pub fn scroll(self) -> crate::panel::ScrollWidget {
        crate::panel::ScrollWidget(self.0.saturating_add(0x268))
    }
}

/// The battle summary mode (vtable 0x508c40).
pub const BATTLE_SUMMARY: BattleSummary = BattleSummary(crate::value::fixed(0x0065_0460));
/// The summary's Close button rectangle, and whether it is still unmoved (battle_summary_start
/// moves it by the box's place the first time).
pub const SUMMARY_CLOSE_RECT: crate::sprites::Rect = crate::sprites::Rect(crate::value::fixed(0x0052_4788));
pub const SUMMARY_CLOSE_RECT_UNMOVED: Var<u32> = Var::at(0x0052_479c);

/// A battle message (the turn texts, the texts at map points such as damage numbers).
#[game_struct]
pub struct ScreenMessage {
    /// The point its text is centred on, in pixels (a map point's are the camera's plus the
    /// screen's).
    #[at(0x2fc)]
    x: i32,
    #[at(0x300)]
    y: i32,
    /// Set when pinned to the screen (only the turn texts), else at a map point.
    #[at(0x304)]
    pinned: u32,
}

impl crate::world::WorldObject {
    /// The object as a battle message, when it is one (its draw, vtable +0x54, is message_draw).
    pub fn as_screen_message(self) -> Option<ScreenMessage> {
        self.has_entry(0x54, message_draw::FUNCTION).then(|| ScreenMessage(self.0))
    }
}

/// The game over mode's update: after the wait fades the location out, copies the screen's 640 x 480 into the buffer (screen_rect_copy; widened by a width patch), then the YES/NO choice by the mouse's y (above 340: yes) and keys.
#[game_function(0x0045_4380, untyped, sure)]
pub fn game_over_update();

/// The game over mode's text draw (vtable 0x508d10): its text faded in, centred on x 320.0 with draw_menu_text; hooked (widescreen.rs: the text centred in a wide frame).
#[game_function(0x0045_4620, thiscall, guess, hook = replace)]
pub fn game_over_text_draw(this: BattleMode);

/// The game over mode's draw: the copied still (screen_rect_draw at 0, 0); its texts are game_over_text_draw's and game_over_choices_draw's.
#[game_function(0x0045_46d0, untyped, sure)]
pub fn game_over_draw();

/// The game over's choices draw: four draw_menu_text lines centred on x 320.0; hooked as game_over_text_draw.
#[game_function(0x0045_4700, thiscall, guess, hook = replace)]
pub fn game_over_choices_draw(this: BattleMode);

/// A battle won: the heroes play their victory animation (kind 0x12), the victory mode 0x64fd68 becomes current (90 and 150 ticks); --victory calls it.
#[game_function(0x0045_4890, thiscall, sure)]
pub fn victory_start(this: BattleMode);

/// The victory mode's update: counts down, plays the music 'victory', then (or on a click) victory_end.
#[game_function(0x0045_48f0, untyped, guess)]
pub fn victory_update();

/// The victory mode's draw (vtable slot of 0x64fd68's class): the "victory" text (string 0x1f5) faded in, centred on x 320.0 with draw_menu_text; hooked as game_over_text_draw.
#[game_function(0x0045_49c0, thiscall, sure, hook = replace)]
pub fn victory_draw(this: BattleMode);

/// Leaves the victory mode for the battle summary (battle_summary_start on 0x650460).
#[game_function(0x0045_4a70, untyped, guess)]
pub fn victory_end();

/// Starts the enemy's turn display: makes the "Enemy Turn" screen message (string 0x206) at x 320 (push 140h), y 250, scale 1.5, pinned to the screen.
#[game_function(0x0045_4b10, untyped, guess)]
pub fn enemy_turn_text();

/// The enemy turn mode's per-tick update (vtable 0x508d40): f_00454df0, then enemy_turn_update; hooked (enemy_turn.rs: shorter pauses).
#[game_function(0x0045_4c80, thiscall, sure, hook = replace)]
pub fn enemy_turn_mode_update(mode: BattleMode) -> u32;

/// The camera in the enemies' turn (cdecl, no arguments; each tick): on the square of the time bomb or mine that just exploded while ENEMY_TURN_EXPLOSIONS is 2, else eases between ACTING_ENEMY and its target square (ENEMY_CAMERA_TARGET_X, _Y) while the attack framing countdown 0x6c4eac runs, else follows ACTING_ENEMY (camera_follow); hooked (enemy_moves.rs: the attacking or walking enemy while several act).
#[game_function(0x0045_4cb0, cdecl, sure, hook = replace)]
pub fn enemy_turn_camera();

/// The end-of-turn mode's start (thiscall on END_TURN_MODE, its vtable's first entry): makes it the current mode; every way of ending the heroes' turn comes here (the panel's button, a key, a script command); hooked (battle_replay).
#[game_function(0x0045_4d50, thiscall, sure, hook = replace)]
pub fn end_turn_mode_enter(mode: BattleMode);

/// The end-of-turn mode's update: waits until no hero of the party is busy, then each hero's end of turn (f_0048f790) and the enemies' turn (enemy_turn_text on its mode object); 1 once it has moved on; hooked (battle_replay).
#[game_function(0x0045_4d60, thiscall, sure, hook = replace)]
pub fn end_turn_mode_update(mode: BattleMode) -> u32;

/// Fastcall on the interface object 0x650710: the unit on the tile under the mouse into HOVERED_UNIT (none for an empty tile, a deleted or away unit); the target modes call it each update.
#[game_function(0x0045_4eb0, untyped, sure)]
pub fn unit_under_mouse();

/// The battle's normal mode's per-frame update (NORMAL_MODE): the battle keys (f_00455340), battle_panel_update, then the ground: a left click on the active hero enters the facing mode, on another hero selects it (set_active_hero), on the ground walks (hero_walk_to).
#[game_function(0x0045_4fb0, untyped, sure)]
pub fn battle_mode_update();

/// Thiscall on the normal mode: its left click on the object under the mouse (+0x12d8): on the
/// active hero (unless it is busy) the facing mode, on another hero `set_active_hero`
/// (`HERO_CLICK_SELECT`), then the click's other uses for the object.
#[game_function(0x0045_5200, untyped, sure)]
pub fn normal_mode_click_object();

/// `normal_mode_click_object`'s call of `set_active_hero`: the player clicked a hero.
pub const HERO_CLICK_SELECT: crate::Caller = crate::Caller(0x0045_5252);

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

/// The push button's action (`PUSH_BUTTON`, and game key 0x70 in the battle's normal mode): enters
/// the push mode (the ground-click mode, `target_ground_mode_update`; f_00452aa0 makes it current
/// with the current one as its previous); hooked (walk_heal.rs: out of battle it heals the party).
#[game_function(0x0045_b3f0, cdecl, sure, hook = replace)]
pub fn push_mode_enter();

/// The end-of-turn button's action (`END_TURN_BUTTON`; also a script command's): END_TURN_MODE becomes the current mode (end_turn_mode_enter).
#[game_function(0x0045_b490, cdecl, sure)]
pub fn end_turn_button();

/// The four corner brackets around the active hero (ACTIVE_HERO): frames 0-3 of the sprite set at 0x651ab0, at the hero's screen rectangle (character_screen_rect); called by mode draws; hooked (screen_rects.rs).
#[game_function(0x0045_b920, cdecl, sure, hook = replace)]
pub fn selection_brackets_draw();
/// Cdecl (hero): the hero's counter-attack in the enemies' turn (enemy_turn_update, for a hero with counter_pending): the camera on it, its "defend_end" animation, then the aim mode with its weapon (or its fists), so the player picks the target.
#[game_function(0x0045_bd70, untyped, sure)]
pub fn counter_attack_start();

/// Thiscall on the battle grid, (user x, y, target x, y, item): as use_healing_item when the target is near enough, then the user's action is spent; 1 when in reach; the battle's use mode calls it; hooked (battle_replay).
#[game_function(0x0047_ba50, thiscall, sure, hook = replace)]
pub fn battle_use_healing_item(grid: Var<Option<BattleGrid>>, user_x: i32, user_y: i32, x: i32, y: i32, item: Item) -> u32;

/// Thiscall on the battle grid, (hero x, y, target x, y): the push of the unit on the target square away from the hero; 1 when it happens; the push mode (target_ground_mode_update) calls it; hooked (battle_replay).
#[game_function(0x0047_bb60, thiscall, sure, hook = replace)]
pub fn battle_push(grid: Var<Option<BattleGrid>>, from_x: i32, from_y: i32, x: i32, y: i32) -> u32;

/// An attack (this: the battle, whose first field is GRID's grid; the last argument is 1 from the aiming mode): the weapon's reach and ammo (vtable 0x104, 0xcc), its targets (0xe8), weapon_attack_roll (0xec), the attacker's steps (attack_queue_steps); 0 when it starts, 1-3 when refused (messages 0x201, 0x202, 0x20d); heroes' and enemies' attacks alike; hooked (attack_cards.rs).
#[game_function(0x0047_c120, thiscall, sure, hook = replace)]
pub fn attack_start(this: u32, attacker: Option<Unit>, from_x: i32, from_y: i32, to_x: i32, to_y: i32, weapon: Option<Item>, flag: u32) -> u32;

/// Draws the frame of a battle square (x, y) in a colour (red, green and blue 0-1): the normal
/// mode's draw, at the square under the mouse in the colour at 0x651a7c; hooked (bare_screen.rs).
#[game_function(0x0047_cf70, cdecl, guess, hook = replace)]
pub fn square_frame_draw(x: i32, y: i32, red: f32, green: f32, blue: f32);

/// Draws one battle square see-through in a colour (x, y; red, green and blue 0-1; raised by
/// `height`; a flag): the move range, the overlays and the battle modes' squares all go through
/// it; with the Software Renderer its translucency is a stipple pattern (`set_stipple_opacity`).
/// Hooked (original_look.rs).
#[game_function(0x0047_d0e0, cdecl, guess, hook = replace)]
pub fn battle_square_draw(x: i32, y: i32, red: f32, green: f32, blue: f32, height: f32, flag: u32);

/// Works out the 50 orange dots running around a battle square (x, y), the active hero's, once a
/// tick: the square's corners into 0x6979f8 on, the dots from 0x697228 on;
/// `selection_marks_draw` draws them. Hooked (bare_screen.rs, square_marks.rs).
#[game_function(0x0047_d9a0, cdecl, sure, hook = replace)]
pub fn square_marks_draw(x: i32, y: i32);

/// Draws the marks `square_marks_draw` worked out, with the texture sel.3df (loaded at its first
/// call), each frame from the battle modes' draws; hooked (bare_screen.rs, square_marks.rs).
#[game_function(0x0047_de60, cdecl, sure, hook = replace)]
pub fn selection_marks_draw();

/// Queues an attack's steps on the attacker (attacker, weapon, from x, y, to x, y), by the weapon's class: `ACTION_ATTACK_BEGIN`, a turn to the target, the animation (`ACTION_PLAY`, such as the soldiers' "attack_sniper"), an `ACTION_WAIT` of a tuning variable's ticks, the hit (`ACTION_CALL` of attack_effect_start with the attack kind, the squares and the weapon), the effects (`ACTION_EFFECT`, the muzzle flash) and waits around it, `ACTION_ATTACK_END`. The Invisible's (class 0x78): "short_attack", a call that makes it opaque (`fighter_set_opacity`, 255), `ACTION_DRAW_STATE` 6 (its fade-in), the wait to the hit (tuning variable at 0x6b5cd4), the hit, a wait of 40 ticks, `ACTION_DRAW_STATE` 6 (its fade-out, over in about 17 ticks), a wait of 80 ticks, `ACTION_END_STATE`, a call that makes it unseen (`fighter_set_opacity`, 0).
#[game_function(0x0048_96b0, untyped, sure)]
pub fn attack_queue_steps();

/// Cdecl (character, opacity): sets the character's `opacity`; the Invisible's attack steps call
/// it (`ACTION_CALL`, `QueuedAction::sets_opacity`).
#[game_function(0x0048_d810, untyped, sure)]
pub fn fighter_set_opacity();

/// A fighter's start when it is put in the object list (vtable +0x20 of every fighter class): the base object's start, a few fields cleared, then heading_to_points set (`Runtime/EnemyAI.md`, "The Decoy stops attacks").
#[game_function(0x0048_e840, untyped, sure)]
pub fn fighter_start();

/// A fighter's update (thiscall; its class's vtable, three slots before fighter_tick): sets its
/// body's animation `held` to whether it is frozen, `character_update`, then counts its ticks
/// (+0x24af0).
#[game_function(0x0048_e940, untyped, sure)]
pub fn fighter_update();

/// A fighter's tick (its class's vtable): f_004269b0, then, once its fade-out has ended
/// (+0x60 set, `Character::fading`), clears ACTING_ENEMY when it is this one.
#[game_function(0x0048_e970, untyped, sure)]
pub fn fighter_tick();

/// Thiscall on a unit, (x, y, unused): puts it on (x, y) (grid_x, grid_y) and the squares its size covers, wherever it was before (it leaves no other square: `unit_grid_move` does); a hero's action cost (+0x2460c) becomes 0.
#[game_function(0x0048_eb70, thiscall, sure)]
pub fn unit_grid_place(unit: Unit, x: i32, y: i32, unused: u32);

/// Fastcall on a unit: takes it off the grid squares it covers (its size from `exposed`: 1, 4 or 9) and sets its grid_x and grid_y to -1. Only for a unit on the grid: the game doesn't check, and for one off it clears memory outside the grid. A hero's action cost (+0x2460c) becomes 0.
#[game_function(0x0048_ed20, fastcall, sure)]
pub fn unit_grid_remove(unit: Unit);

/// Thiscall on a unit, (x, y, unused): takes it off its grid square and puts it on (x, y) (grid_x, grid_y); the enemy planner moves the enemy to each square it tries, then back. Only for a unit on the grid, as `unit_grid_remove`; `unit_grid_place` for one off it.
#[game_function(0x0048_eed0, thiscall, sure)]
pub fn unit_grid_move(unit: Unit, x: i32, y: i32, unused: u32);

/// Thiscall on a fighter (vtable 0xd4 of the fighter classes), (x, y, at_once): turns it to face the square, its angle toward the square's centre snapped to a quarter turn (its own square: the angle it has); at_once sets the angle, 0 turns it with the turning animation (f_00425150). The facing mode (facing_mode_update) calls it for the active hero with 0; hooked (battle_replay, turn_speed.rs).
#[game_function(0x0048_f110, thiscall, sure, hook = replace)]
pub fn fighter_face(this: Unit, x: i32, y: i32, at_once: u32);

/// Thiscall on a hero, (x, y): walks it to the square along its path when its action points reach (the walk queued, the points spent); true when it walks; the normal mode's click on the ground; hooked (battle_replay, walk_camera.rs).
#[game_function(0x0048_f610, thiscall, sure, hook = replace)]
pub fn hero_walk_to(this: Unit, x: i32, y: i32) -> bool;

/// A hero's reset at the heroes' turn start (called for each member of the party, also from the "Player Turn" display): ends its defending ("defend_end"), sets heading_to_points again and resets its turn's counters.
#[game_function(0x0048_f6f0, untyped, sure)]
pub fn hero_turn_reset();

/// Thiscall on a hero: it defends (defending set, its "defend" animation, the action cost set to its action points, then f_0048f790); defend_button calls it for the active hero.
#[game_function(0x0048_f7e0, thiscall, sure)]
pub fn hero_defend(this: Unit);

/// Fastcall on a fighter: it can attack now (not attackLock, not frozen, not tranquilized); the enemy planner's scores and the counter-attack roll in fighter_take_hit ask it.
#[game_function(0x0048_f990, fastcall, sure)]
pub fn unit_can_attack(unit: Unit) -> bool;
/// A fighter's skill with a weapon (by id), in percent: 10 x its level with it (item_level_for_hero; 100 below level 1); weapon_attack_roll's damage clusters at this share.
#[game_function(0x0048_fe10, thiscall, sure)]
pub fn fighter_weapon_skill(this: Unit, weapon_id: u32) -> i32;

/// A fighter's death (thiscall, two arguments): its states cleared, `character_die` (vtable
/// 0xc4), then an enemy's death checks for the battle's end (f_00498200: victory_begin when no
/// enemy is left alive).
#[game_function(0x0049_0570, untyped, guess)]
pub fn fighter_death();

/// Thiscall on a fighter (its vtable 0xcc), (damage, weapon, attacker, apply): nothing when away; fighter_take_hit when apply is set, then the hit's effects.
#[game_function(0x0049_0e80, untyped, guess)]
pub fn fighter_hit();

/// Thiscall on a fighter, (damage, weapon, attacker): what a hit does to it: +2 from the side and +4 from behind (unless its kind is 5), 0 when immune to the weapon's damage type (the bestiary or its armour item; bestiary_reveal), a hero's armour subtracted, an enemy's armour class taking the weapon's light, medium or heavy share, half while defending, 1.5 times while frozen; then the health, rage and the summary's counts. A hero hit in the main phase may roll a counter-attack (COUNTER_ROLL); hooked (enemy_moves.rs: that roll decided ahead).
#[game_function(0x0049_0f10, thiscall, sure, hook = replace)]
pub fn fighter_take_hit(this: Unit, damage: i32, weapon: Option<Item>, attacker: Option<Unit>) -> u32;

/// The heroes' threat on a grid square: the sum of its threat bytes, one per hero (hero_threat_map); only the enemy planner's scores call it; hooked (enemy_ai.rs: capped in the second search).
#[game_function(0x0049_4f90, thiscall, sure, hook = replace)]
pub fn threat_at(grid: BattleGrid, x: i32, y: i32) -> i32;

/// Thiscall on the grid, (x, y): sets a tile burning for three rounds (its byte +5) and its fuel (+4) used up, and so on each neighbour that has fuel; it checks no bound of x, y itself.
#[game_function(0x0049_53c0, thiscall, sure)]
pub fn grid_tile_ignite(grid: BattleGrid, x: i32, y: i32);

/// The battle grid in the world (set with the grid): a point is origin + x × X axis + y × Y
/// axis for a grid place x, y (tile x, y spans x to x + 1), as f_00497a80 works it out;
/// `screen_to_ground` divides a world point's offset from the origin back onto each axis.
pub const GRID_ORIGIN: crate::world::Point = crate::world::Point(crate::value::fixed(0x006b_6bf8));
pub const GRID_X_AXIS: crate::world::Point = crate::world::Point(crate::value::fixed(0x006b_6be8));
pub const GRID_Y_AXIS: crate::world::Point = crate::world::Point(crate::value::fixed(0x006b_6bd8));
/// The ground's height the tile picking puts a screen point on (`screen_to_world`'s last argument).
pub const PICK_GROUND_Z: Var<f32> = Var::at(0x0059_2764);

/// The world point on the ground under a screen point (the camera's view added, as
/// `screen_to_ground` passes it): `screen_to_world` on stack floats.
pub fn world_at(x: f32, y: f32) -> [f32; 3] {
    let bytes: Vec<u8> = [x, y, 0.0].iter().flat_map(|v| v.to_le_bytes()).collect();
    crate::value::with_stack_bytes(&bytes, |at| {
        let [x, y, z] = [0, 4, 8].map(|o| Var::<f32>::at(at.get() + o));
        screen_to_world(x, y, z, PICK_GROUND_Z.get());
        [x.get(), y.get(), z.get()]
    })
}

/// Cdecl (x, y, z: pointers to floats; ground height): the world point on the ground under a screen point (the camera's view added), written over x, y and z; with perspective (battles) the point truncated to whole pixels, then f_00496a80 and f_00496640 (the camera's ray to the ground), without it a rotation and scale; `screen_to_ground` calls it with PICK_GROUND_Z.
#[game_function(0x0049_6790, cdecl, guess)]
pub fn screen_to_world(x: Var<f32>, y: Var<f32>, z: Var<f32>, ground: f32);

/// Battle tile picking (cdecl: pointers to a screen x, y, overwritten with the ground point): adds the camera's view, unprojects via f_00496790; ignores the zoom (widescreen.rs undoes it first).
#[game_function(0x0049_7b90, cdecl, guess, hook = replace)]
pub fn screen_to_ground(x: Var<i32>, y: Var<i32>) -> u32;

/// Draws the battle's square overlays switched on (SHOW_REACH, SHOW_AREA, SHOW_MOVE_RANGE) from
/// their lists (`Overlay`), each in its own colour, raised by `height`; called by the battle's
/// draw. Hooked (enemy_moves.rs: the lists of the enemies moving at the same time).
#[game_function(0x0049_7f60, cdecl, sure, hook = replace)]
pub fn battle_overlays_draw(height: f32);

/// (opening) starts the enemies' turn: the EnemyStartTurn script, the turn's flags, the start countdown 0x6c4ea0 (80 ticks; 0 when opening is set: the battle's first turn, the enemies appearing).
#[game_function(0x0049_8310, untyped, sure)]
pub fn enemy_turn_start();

/// Ends the enemies' turn: counters cleared, player_turn_start unless it was the opening turn (returns 1 then); hooked (enemy_ai.rs: the Decoy expires).
#[game_function(0x0049_8550, untyped, guess, hook = entry)]
pub fn enemy_turn_end();

/// The enemies' turn, one tick: waits on the countdowns ENEMY_TURN_*_WAIT and the acting enemy (ACTING_ENEMY, unit_busy; in the effect phases, on a dead one until it is cleared); picks the next enemy; hooked (enemy_moves.rs).
#[game_function(0x0049_8650, cdecl, sure, hook = replace)]
pub fn enemy_turn_update() -> u32;

/// Fastcall (enemy): plans the enemy's move and attack (`Runtime/EnemyAI.md`, "Enemy AI"): lists the heroes and the enemy's attacks, PLAN_SCORE to i32::MIN, enemy_plan_step from its square with its walk range, unit_grid_move back; sets 0x6c4ea4 to 80 when the plan ends in an attack, then enemy_plan_commit (vtable 0xe4). Nothing in aiMode 2; hooked (fire_combo.rs: notes the flammable heroes while it runs; attack_camera.rs: the camera's target square after it).
#[game_function(0x0049_8d30, fastcall, sure, hook = replace)]
pub fn enemy_plan(unit: Unit);

/// Thiscall on an enemy, (depth, x, y, action points left, then five path values starting 0): the planner's search (vtable 0xdc of every fighter class): with action points left, moves the enemy to (x, y), scores the square (vtable 0xe0: enemy_plan_score or a class's copy of it) and, unless moveLock, goes on to the 8 neighbours it can walk to (1.0 straight, 1.5 diagonal).
#[game_function(0x0049_8ed0, thiscall, sure)]
pub fn enemy_plan_step(unit: Unit, depth: i32, x: i32, y: i32, action_points: f32, a: u32, b: u32, c: u32, d: u32, e: u32);

/// The planner's score of the square a path ends on (vtable 0xe0; 13 classes have copies of it, which ignore Decoys): the best attack along the path × aicAttack, minus threat_at × aicDefense, minus (no attack) or plus (attack) the walking distance to the nearest hero × aicPlayerDist; keeps the best in PLAN_SCORE and the plan after it.
#[game_function(0x0049_9170, untyped, sure)]
pub fn enemy_plan_score();

/// Fastcall (enemy): queues the best plan's actions: the walk along its path, the attack at PLAN_ATTACK_STEP (the waits 0x32, 0x33) when PLAN_ATTACK is set; hooked (enemy_ai.rs: a second search first when the plan has no attack).
#[game_function(0x0049_9770, fastcall, sure, hook = replace)]
pub fn enemy_plan_commit(unit: Unit);

/// Stdcall (x, y): the grid cell is floor with nobody on it (false outside the grid); path_distance's way through the grid and the enemy planner's steps ask it (up to 60 times a square, for the unit's footprint), so it is not hooked: a way through units lifts them off the grid instead (`BattleGrid::with_units_lifted`).
#[game_function(0x0049_a0a0, stdcall, sure)]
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

/// `battle_panel_update`'s call of `set_active_hero`: the player clicked a hero's portrait.
pub const PORTRAIT_CLICK_SELECT: crate::Caller = crate::Caller(0x004b_278b);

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

/// Thiscall on the bestiary, (unit, slot): looks up the unit's kind; slot 1-8 is an immunity, true when immune, the first time also floating `string.tab` 800 + slot ("Osłona przed …") over the unit and marking it shown (2); 9 the armour class, made known. Called by fighter_take_hit (the damage type), fighter_start_state (the states), enemy_plan (3, a Decoy) and two energy weapons' hits (4); hooked (immunity_messages.rs: the message every time; flammable_fire.rs: no fire immunity while flammable).
#[game_function(0x004c_aa80, thiscall, sure, hook = replace)]
pub fn bestiary_reveal(this: Bestiary, unit: Unit, slot: u32) -> u32;

/// What the player knows of the unit's kind (BESTIARY): slots 1-8 1 when known to be immune to that damage type, else 0; slot 9 (BESTIARY_ARMOUR) its armour class once known, else -1. Reads only; called by cursor_text_draw alone (its icons); hooked (stun_resistance.rs: a stun an enemy has had shows as that immunity; flammable_fire.rs: no fire immunity while flammable).
#[game_function(0x004c_acf0, thiscall, sure, hook = replace)]
pub fn bestiary_known(this: Bestiary, unit: Unit, slot: u32) -> i32;

/// Thiscall on a weapon (vtable 0x100), (x, y, tiles, count, stop, a flag not studied): the tiles it reaches from x, y with their hit shape and range efficiency, each line stopping after a square that holds a unit when `stop` is set (`weapon_reach_at` sets it; the grid cell's unit is all it reads), written to `tiles` and their count to `count`; returns 1. AimMode's reach; enemy_plan_score weighs each tile's hit by its efficiency and keeps only its x, y; hooked (gun_falloff.rs: a soldier's gun first gets the heroes' guns' efficiencies in its pattern, `Item::reach_step`; fire_combo.rs: while an enemy plans, the tiles where its attack would set a flammable hero on fire count more; time_bombs.rs: a line goes on past a hero's Time Bomb).
#[game_function(0x004c_e3f0, thiscall, sure, hook = replace)]
pub fn weapon_reach(this: Item, x: i32, y: i32, tiles: Option<ReachList>, count: Option<Var<i32>>, stop: i32, b: i32) -> u32;

/// Thiscall on a weapon (vtable 0x104), (from x, y, to x, y, efficiency out): the hit shape at the target tile and its range efficiency, -1 when out of reach.
#[game_function(0x004c_e710, untyped, guess)]
pub fn weapon_reach_at();

/// Thiscall on a weapon (vtable 0x108), (from x, y, to x, y, tiles, count, shape): the tiles a hit at the target covers (the shape's pattern); returns the range efficiency.
#[game_function(0x004c_e7b0, untyped, sure)]
pub fn weapon_area();

/// Thiscall on a weapon (vtable 0xe8), (from x, y, to x, y, units, count): the units a hit covers (weapon_area's tiles); returns the range efficiency; hooked (uzi_burst.rs: a burst's later hits reach one unit only).
#[game_function(0x004c_ebe0, thiscall, sure, hook = replace)]
pub fn weapon_targets(this: Item, x: i32, y: i32, to_x: i32, to_y: i32, units: Option<TargetList>, count: Option<Var<i32>>) -> i32;

/// The units `weapon_targets` lists: their pointers one after another, as many as its count says.
#[game_struct]
pub struct TargetList {
    #[at(0x0)]
    first: Option<Unit>,
}

impl TargetList {
    /// Takes every unit but `unit` off a list of `count`.
    pub fn keep_only(self, count: Var<i32>, unit: Unit) {
        let listed = (0..count.get().max(0) as u32).any(|i| Var::<Option<Unit>>::at(self.0.get() + 4 * i).get() == Some(unit));
        if listed {
            self.first().set(Some(unit));
        }
        count.set(listed as i32);
    }
}

/// Thiscall on a weapon (vtable 0xec), (attacker, its x, y, target x, y): rolls the attack: a miss (only weapons that can miss: accuracy, exposure, rage), then the damage (+0x1a9c, `Item::rolled_damage`, below 0 for a miss): range efficiency x damage, rolled around the attacker's weapon skill capped at 100 (not attack kinds 9 and 0x12), critical hits, rage last; 0 when out of reach; hooked (weapon_levels.rs: the damage past level 10).
#[game_function(0x004c_ed30, thiscall, sure, hook = replace)]
pub fn weapon_attack_roll(this: Item, attacker: Option<Unit>, x: i32, y: i32, to_x: i32, to_y: i32) -> u32;

/// Thiscall on a weapon (vtable 0xf0), (attacker, its x, y, target x, y, apply): one impact: unless the roll missed (rolled damage below 0), each unit weapon_targets lists takes the rolled damage (+0x1a9c, `Item::rolled_damage`) through the weapon's hit method (vtable 0xdc, mostly fighter_hit with `apply`) or shows a miss (+0x1a94 set); then the damage for the next impact varies by -17, -10, +10 or +17 percent. attack_effect_start calls it at the attack's effect (melee kinds at once, projectiles on arrival); 0 when it missed or the target is out of reach; hooked (double_hit.rs).
#[game_function(0x004c_f210, thiscall, sure, hook = replace)]
pub fn weapon_hit(this: Item, attacker: u32, x: i32, y: i32, to_x: i32, to_y: i32, apply: u32) -> u32;

/// The Garcia class's copy of enemy_plan_score (vtable 0xe0 of class 0x50de58, classType 1): weighs a secondary attack (`Item::secondary`, its Long Attack) only below SECONDARY_ATTACK_HEALTH of its maximum health, and the others (its Short Attack) only from there up; never reads heading_to_points or GOAL_POINT_COUNT, so it ignores a Decoy (enemy_ai.rs scores a lured Garcia by enemy_plan_score instead).
#[game_function(0x004d_fe40, untyped, sure)]
pub fn garcia_plan_score();

/// Grandma (class 0x50dc88, a fighter): focuses her attacks on whoever killed one of her
/// children (`grandma_child_died`, `grandma_plan_score`).
#[game_struct]
pub struct Grandma {
    /// The unit she targets after one of her children dies (`grandma_plan_score` weighs attacks
    /// only on this unit; `grandma_child_died` sets it from the child's last direct attacker at
    /// +0x24aec).
    #[at(0x2_4af8)]
    target: Option<Unit>,
}

impl Grandma {
    /// Grandma as a battle unit.
    pub fn as_unit(self) -> Unit {
        Unit(self.0)
    }
}

/// Grandma Child's death (vtable +0xc4 of class 0x50dba0): calls character_die, looks up "grandma" (f_0042b140) and, if found, calls grandma_child_died with this unit's last direct attacker (+0x24aec).
#[game_function(0x004e_08d0, untyped, sure)]
pub fn grandma_child_die();

/// Grandma's copy of enemy_plan_score (vtable 0xe0 of class 0x50dc88): weighs attacks only on her vengeance target (`Grandma::target`, +0x24af8).
#[game_function(0x004e_3110, untyped, sure)]
pub fn grandma_plan_score();

/// Thiscall on Grandma, (killer): sets her vengeance target (`Grandma::target`, +0x24af8) and calls end_turn_button; called only by grandma_child_die. Hooked (grandma_turn.rs: keeps the turn when the enemies' turn already runs or Grandma is already dead).
#[game_function(0x004e_35b0, thiscall, sure, hook = replace)]
pub fn grandma_child_died(grandma: Grandma, killer: Option<Unit>);

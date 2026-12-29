//! The battle panel's popups (weapon skills, character stats, item list) and its other functions.

use bridge_macros::{game_function, game_struct, vtable};
use crate::{GameStr, Var};
use crate::battle::BattleMode;
use crate::heroes::Hero;
use crate::items::Item;
use crate::sprites::{Rect, SpriteSet};
use crate::value::fixed;

/// The battle panel's item list (the backpack button's popup).
#[game_struct]
pub struct ItemList {
    /// How many entries it has.
    #[at(0x4)]
    count: i32,
    /// Its entries (`count` of them; sorted when it opens).
    #[at(0xc)]
    entries: Option<ItemListEntries>,
    /// Its place's x (83).
    #[at(0x18)]
    x: f32,
    /// Its place's y (185).
    #[at(0x1c)]
    y: f32,
    /// Its sprite set, item_list.spr (frame 0: the panel, 101 x 227; frame 1: the scroll handle).
    #[at(0x24)]
    sprites: Option<SpriteSet>,
}

impl ItemList {
    /// Its scroll bar (a widget inside the list object).
    pub fn scroll(self) -> ScrollWidget {
        ScrollWidget(self.0.saturating_add(0x28))
    }
}

/// The item list's entries.
#[game_struct]
pub struct ItemListEntries {
    #[at(0x0)]
    entry: [Option<ItemListEntry>],
}

/// An entry of the item list: one sort of item the hero has.
#[game_struct]
pub struct ItemListEntry {
    /// How many the hero has.
    #[at(0x0)]
    count: i32,
    /// The item (the first of them).
    #[at(0x4)]
    item: Option<Item>,
    /// The active hero can't use it: `hero_weapon_listed` (`f_00481f50`) when the list is filled.
    /// The list marks it, and a click takes it in hand without the aim.
    #[at(0x8)]
    unusable: bool,
}

/// A scroll bar widget (all the game's are vertical: its +0x18 is 1).
#[game_struct]
pub struct ScrollWidget {
    /// Its x on screen.
    #[at(0x8)]
    x: i32,
    /// Its y on screen.
    #[at(0xc)]
    y: i32,
    /// Its track's width in pixels.
    #[at(0x10)]
    width: i32,
    /// Its track's length in pixels (less the handle's height).
    #[at(0x14)]
    track: i32,
    /// Its handle's width and height in pixels.
    #[at(0x1c)]
    handle_width: i32,
    #[at(0x20)]
    handle_height: i32,
    /// How far one step moves.
    #[at(0x24)]
    step: i32,
    /// The largest position.
    #[at(0x30)]
    max: i32,
    /// The position: the first item shown (`scroll_widget_position`).
    #[at(0x34)]
    position: i32,
    /// Where its handle is along the track, in pixels (`scroll_widget_set` moves it).
    #[at(0x38)]
    handle: i32,
}

#[vtable]
impl ScrollWidget {
    /// Draws the widget: its arrows and handle (vtable +0).
    #[slot(0x0)]
    pub fn draw(self);
}

/// Where the first row of item list cells is, relative to the list's place (74 x 52 pixels;
/// the rows are 53 apart).
pub const ITEM_LIST_CELL: Rect = Rect(fixed(0x0052_b338));

/// The rectangle of the battle panel's weapon slot (the active hero's weapon in hand; 68 x 55
/// pixels): the ammo or charges at its lower left.
pub const WEAPON_SLOT: Rect = Rect(fixed(0x0052_b3a8));

/// The rectangles of the hero portraits on a screen (battle panel, inventory), one per party place.
#[game_struct]
pub struct PortraitRects {
    /// The rectangle of party place `index`.
    #[at(0x0, stride = 16)]
    rect: [Rect],
}

/// The battle panel's portrait rectangles.
pub const PORTRAIT_RECTS: PortraitRects = PortraitRects(fixed(0x0052_b3e8));
/// The battle panel's sprite set (frame 2: the strip under each portrait; frame 3: the active
/// hero's border; frame 0x2b: the item list's picked mark).
pub const PANEL_SPRITES: Var<Option<SpriteSet>> = Var::at(0x006c_61dc);
/// Where the panel image (PANEL_SPRITES frame 0, 640 x 68) is drawn: 0, 412; lower while it
/// slides away.
pub const PANEL_X: Var<i32> = Var::at(0x006c_6030);
pub const PANEL_Y: Var<i32> = Var::at(0x006c_6034);

/// The battle panel's buttons' rectangles on screen (the panel's init moves them from the
/// panel's corner to its place), by index: 0 inventory, 1 give, 2 the weapon slot, 3 the item
/// list, 4 push (`PUSH_BUTTON`), 5 defend, 6-11 the party's places, 12 end of turn, 13 weapon
/// skills, 14 character stats.
#[game_struct]
pub struct PanelButtons {
    /// The rectangle of button `index`.
    #[at(0x0, stride = 16)]
    rect: [Rect],
}

/// The battle panel's button rectangles.
pub const PANEL_BUTTONS: PanelButtons = PanelButtons(fixed(0x0052_b388));
/// The inventory button: out of battle the panel offers it whenever a hero is active, no mode
/// holds the panel and no item waits for its target (`panel_button_available`).
pub const INVENTORY_BUTTON: u32 = 0;
/// The push button (the hand pushing to the left): in a battle it enters the push mode
/// (`push_mode_enter`); out of battle the panel keeps it shut.
pub const PUSH_BUTTON: u32 = 4;
/// The defend button.
pub const DEFEND_BUTTON: u32 = 5;
/// The end-of-turn button (`end_turn_button`).
pub const END_TURN_BUTTON: u32 = 12;
/// The button under the mouse (-1 for none, or one the panel does not offer now).
pub const HOVERED_BUTTON: Var<i32> = Var::at(0x0052_b380);
/// The button the left mouse button went down on (-1 for none); it acts when released over it.
pub const PRESSED_BUTTON: Var<i32> = Var::at(0x0052_b384);

/// A button's shutter: it slides shut over a button the panel does not offer
/// (`panel_button_available`), one frame of `sprites` a tick between `open_frame` and
/// `closed_frame` (4 and 9 of game_box.spr for the small buttons), drawn last by
/// `battle_panel_draw`.
#[game_struct]
pub struct ButtonShutter {
    /// The sprite set its frames are in (none: the button has no shutter).
    #[at(0x0)]
    sprites: Option<SpriteSet>,
    /// Set while the button is not offered: the shutter closes.
    #[at(0x4)]
    closed: bool,
    /// The frame when open and when closed.
    #[at(0x8)]
    open_frame: i32,
    #[at(0xc)]
    closed_frame: i32,
    /// Where it is drawn (the button's corner).
    #[at(0x10)]
    x: i32,
    #[at(0x14)]
    y: i32,
    /// The frame it shows now (moves 1 a tick toward the open or closed one).
    #[at(0x18)]
    frame: f32,
}

/// The shutters of the panel's buttons, by button index.
#[game_struct]
pub struct ButtonShutters {
    /// The shutter of button `index`.
    #[at(0x0, stride = 28)]
    shutter: [ButtonShutter],
}

/// The battle panel's button shutters.
pub const BUTTON_SHUTTERS: ButtonShutters = ButtonShutters(fixed(0x006c_6038));

/// A popup state's target place (whole pixels).
#[game_struct]
pub struct PopupPlace {
    #[at(0x0)]
    x: i32,
    #[at(0x4)]
    y: i32,
}

/// The target places of a popup's states: the popup slides toward its state's.
#[game_struct]
pub struct PopupPlaces {
    /// The place of state `index`.
    #[at(0x0, stride = 8)]
    state: [PopupPlace],
}

/// The weapon skills popup (`weapon_skills_open` opens it at the left edge).
#[game_struct]
pub struct WeaponSkillsPopup {
    /// Its state: 0 closing, 1 open (its target place in WEAPON_SKILLS_PLACES).
    #[at(0x8)]
    state: u32,
    /// Its place's x.
    #[at(0x14)]
    x: f32,
    /// Its place's y.
    #[at(0x18)]
    y: f32,
    /// The weapon list's x (whole pixels; the update puts it WEAPON_LIST_OFFSET from the popup).
    #[at(0x2c)]
    list_x: i32,
    /// The weapon list's y.
    #[at(0x30)]
    list_y: i32,
}

impl WeaponSkillsPopup {
    /// Its scroll bar (a widget inside the popup).
    pub fn scroll(self) -> ScrollWidget {
        ScrollWidget(self.0.saturating_add(0x24))
    }
}

/// The weapon skills popup's rows: the rectangles of the three weapons it shows, relative to its
/// place (99 x 68 pixels, 69 apart).
#[game_struct]
pub struct WeaponSkillRows {
    /// The rectangle of shown row `index`.
    #[at(0x0, stride = 16)]
    rect: [Rect],
}
pub const WEAPON_SKILL_ROWS: WeaponSkillRows = WeaponSkillRows(fixed(0x0052_aac8));
/// How many rows the weapon skills popup shows.
pub const WEAPON_SKILL_ROW_COUNT: u32 = 3;

/// The battle panel's weapon skills popup.
pub const WEAPON_SKILLS: WeaponSkillsPopup = WeaponSkillsPopup(fixed(0x006c_5b58));
/// The weapon skills popup's target places.
pub const WEAPON_SKILLS_PLACES: PopupPlaces = PopupPlaces(fixed(0x0052_aaa8));
/// The weapon skills popup's open state (reaching state 0's place closes it).
pub const WEAPON_SKILLS_OPEN_STATE: u32 = 1;
/// How far right of and below the weapon skills popup its weapon list is (117).
pub const WEAPON_LIST_OFFSET: Var<f32> = Var::at(0x0050_b644);

/// The character stats popup (`stats_popup_open` opens it at the right edge); also the level-up
/// screen, which makes it the current mode.
#[game_struct]
pub struct StatsPopup {
    /// Its place's x.
    #[at(0x4)]
    x: f32,
    /// Its place's y.
    #[at(0x8)]
    y: f32,
    /// The hero it shows (the level-up's: the active hero when it opened).
    #[at(0x14)]
    hero: Option<Hero>,
    /// It slides only while this is set.
    #[at(0x18)]
    sliding: bool,
    /// Set for the level-up screen (opened with points to spend): its rows' - and + buttons and
    /// Accept work, after `pause`.
    #[at(0x19)]
    level_up: bool,
    /// The level-up's points to spend.
    #[at(0x20)]
    points: i32,
    /// The points left: `points` less the sum of the rows' points, each counted as a positive
    /// number (`level_up_add_point` and `level_up_take_point` keep it from going below 0).
    #[at(0x24)]
    points_left: i32,
    /// Its state: 9 closing, 10 open (its target place in STATS_PLACES).
    #[at(0x28)]
    state: u32,
    /// The points the level-up puts into each row (0-6; rows 1-6 are the stats with buttons:
    /// LEVEL_UP_ROWS), below 0 for a stat lowered; Accept (`level_up_accept`) adds them to the
    /// hero's stats.
    #[at(0x30)]
    row_points: [i32],
    /// The level-up's pause: its update does nothing else while this counts down (150 ticks
    /// from the opening).
    #[at(0x50)]
    pause: i32,
}

/// The level-up screen's rows with - and + buttons: 1 to 6.
pub const LEVEL_UP_ROWS: std::ops::RangeInclusive<u32> = 1..=6;

/// The battle panel's character stats popup.
pub const STATS_POPUP: StatsPopup = StatsPopup(fixed(0x006c_5fd0));
/// The character stats popup's target places.
pub const STATS_PLACES: PopupPlaces = PopupPlaces(fixed(0x0052_ab40));
/// The character stats popup's open state (reaching state 9's place closes it).
pub const STATS_OPEN_STATE: u32 = 10;

impl StatsPopup {
    /// The popup as a battle mode (the level-up screen makes it the current mode).
    pub fn mode(self) -> BattleMode {
        BattleMode(self.0)
    }
}

/// The battle panel's one item list.
pub const ITEM_LIST: ItemList = ItemList(fixed(0x006c_61e0));
/// The item list is open.
pub const ITEM_LIST_OPEN: Var<bool> = Var::at(0x006c_6248);
/// The weapon skills popup is open.
pub const WEAPON_SKILLS_OPEN: Var<bool> = Var::at(0x006c_6249);
/// The character stats popup is open.
pub const STATS_OPEN: Var<bool> = Var::at(0x006c_624a);
/// An item picked from the item list waits for its target.
pub const ITEM_PICKING: Var<bool> = Var::at(0x006c_624b);
/// The hero the panel showed last (`panel_hero_changed` keeps it).
pub const LAST_HERO: Var<Option<Hero>> = Var::at(0x006c_6028);
/// Sets a scroll bar widget's position, clamped to its range, and moves the handle there.
#[game_function(0x004a_e8f0, thiscall, guess)]
pub fn scroll_widget_set(this: ScrollWidget, position: i32);

/// A scroll bar widget's position (this+0x34): the first item shown; hooked (bag_rows.rs: the bag's scroll bar counts rows).
#[game_function(0x004a_e970, thiscall, sure, hook = replace)]
pub fn scroll_widget_position(this: ScrollWidget) -> i32;

/// A scroll bar widget's per-frame update: a click on the track moves it a step toward the click, the handle drags, the arrow keys move the handle 10 pixels; no mouse wheel (the game never reads WM_MOUSEWHEEL); true when it acted. Users: the inventory's bag, the battle summary, the weapon skills popup, the item list; hooked (scroll_pan.rs).
#[game_function(0x004a_ea50, thiscall, sure, hook = replace)]
pub fn scroll_widget_update(this: ScrollWidget) -> bool;

/// Opens the battle panel's weapon skills popup (thiscall on 0x6c5b58; x 5, y 0x28): it slides in from the left edge; battle_panel_update calls it for the pistol button, flag 0x6c6249.
#[game_function(0x004a_f020, untyped, sure)]
pub fn weapon_skills_open();

/// The weapon skills popup's per-frame update (slide, scroll bar, mouse; 2 when closed); replaced (popup_slide.rs: the slide on a timed curve; widescreen.rs: the frame's mouse in a wide frame).
#[game_function(0x004a_f110, thiscall, sure, hook = replace)]
pub fn weapon_skills_update(this: WeaponSkillsPopup) -> u32;

/// Draws the weapon skills popup (the hero's portrait and name, the weapons with their levels, a scroll bar); battle_panel_draw calls it first when 0x6c6249 is set, the inventory screen over its bag; hooked (fonts.rs: its text ignores the bag's item pictures under it).
#[game_function(0x004a_f450, thiscall, sure, hook = replace)]
pub fn weapon_skills_draw(this: WeaponSkillsPopup);

/// Opens the battle panel's character stats popup (thiscall on 0x6c5fd0; x 450, y 60): it slides in from the right edge; battle_panel_update calls it for the chart button, flag 0x6c624a.
#[game_function(0x004a_f780, untyped, sure)]
pub fn stats_popup_open();

/// The character stats popup's per-frame update (slide, mouse; 2 when closed); replaced (popup_slide.rs: the slide on a timed curve; widescreen.rs: the frame's mouse in a wide frame).
#[game_function(0x004a_f890, thiscall, sure, hook = replace)]
pub fn stats_popup_update(this: StatsPopup) -> u32;

/// Thiscall on the stats popup, (at once): sets its closing state; while it slides and not at
/// once, it slides out (a sound) and the slide's end calls this again at once, which frees its
/// sprite and, for the level-up, makes the mode before it current again and the music too.
#[game_function(0x004a_fcd0, thiscall, sure)]
pub fn stats_popup_close(this: StatsPopup, at_once: u32);

/// Draws the character stats popup (portrait, name, level, experience, HP, walk range, luck, accuracy, counter attack, calmness bars); battle_panel_draw calls it when 0x6c624a is set.
#[game_function(0x004a_fe00, thiscall, sure, hook = replace)]
pub fn stats_popup_draw(this: StatsPopup);

/// Thiscall on the stats popup, (row): the level-up's + button: a point more in the row
/// (`row_points`), unless no point is left or, for luck, accuracy and counter attack, the stat
/// would pass its limit (luck's 100); health and calmness have none, walk range takes none.
#[game_function(0x004b_0980, thiscall, sure)]
pub fn level_up_add_point(this: StatsPopup, row: u32);

/// Thiscall on the stats popup, (row): the level-up's - button: a point less in the row, unless
/// the stat would go below its limit or no point is left (a stat lowered costs a point too).
#[game_function(0x004b_0a90, thiscall, sure)]
pub fn level_up_take_point(this: StatsPopup, row: u32);

/// The level-up's Accept: adds each row's points (`row_points`, times the row's step, 1 for
/// all) to the hero's stats (maximum health, luck, accuracy, counter attack, max_rage; the
/// current health stays); the update then plays "invgive" and starts closing
/// (`stats_popup_close` with 0). Replaced (battle_replay: the points noted).
#[game_function(0x004b_0bc0, thiscall, sure, hook = replace)]
pub fn level_up_accept(this: StatsPopup);

/// The level-up's Accept sound ("invgive").
pub const LEVEL_UP_ACCEPT_SOUND: GameStr = GameStr(fixed(0x0051_f630));

/// Opens the item list panel (item_list.spr at 83,185; sorts the entries, sets the scroll bar); vtable 0x50b698 entry 0.
#[game_function(0x004b_0ed0, thiscall, sure)]
pub fn item_list_open(this: ItemList);

/// The item list's per-frame update: tooltip, a click uses or picks the item, right click closes, true when the mouse is over it; replaced (item_list.rs).
#[game_function(0x004b_0f90, thiscall, sure, hook = replace)]
pub fn item_list_update(this: ItemList) -> u32;

/// Closes the item list: clears ITEM_LIST_OPEN and lets go of its sprite set.
#[game_function(0x004b_1240, thiscall, guess)]
pub fn item_list_close(this: ItemList);

/// Draws the item list: background, scroll bar, the items with their counts; replaced (item_list.rs).
#[game_function(0x004b_12f0, thiscall, sure, hook = replace)]
pub fn item_list_draw(this: ItemList);

/// Fills the item list with the active hero's bag items (weapons, ammo with a count, kinds 0x14 (healing) and 0x1e (armour); one entry per id, counted, the "can't use" flag from hero_weapon_listed), then orders them: each weapon followed by its ammo, the other ammo, the rest, each in the location's object order; hooked (item_order.rs).
#[game_function(0x004b_1510, thiscall, sure, hook = replace)]
pub fn item_list_fill_and_sort(this: ItemList);

/// Whether the battle panel offers button `index` now (`PANEL_BUTTONS`): none without an active
/// hero; only end of turn (12) while the current mode is the one at 0x64feb8; none of 0-5 while an
/// item waits for its target (ITEM_PICKING). Out of battle (BATTLE_RUNNING 0) 4, 5 and 12 never,
/// the others always; in a battle 0-5 not while the hero has a turn record or f_00422590 says so,
/// 4 and 5 not for the hero with id 0x77 or one whose +0x24580 value is 1. 6-11 a party place that
/// has a hero, 13 and 14 always. Each tick `battle_panel_update` slides each button's shutter
/// toward closed or open by it, and lets only an offered button be hovered or pressed; hooked
/// (walk_heal.rs: the push button out of battle).
#[game_function(0x004b_18a0, cdecl, sure, hook = replace)]
pub fn panel_button_available(index: u32) -> bool;

/// Clears the battle panel's popup flags: item list 0x6c6248, weapon skills 0x6c6249, stats 0x6c624a; called at the panel's init (0x4b1ac5).
#[game_function(0x004b_1a90, untyped, sure)]
pub fn panel_close_popups();

/// Draws the battle panel: open popups (item list), portraits with HP bars, the pressed button, the weapon in hand with its ammo (frame 0x2c) and charges (item vtable 0xd0 has charges, 0xd8 how many; frames 0x2d/0x2e).
#[game_function(0x004b_1d50, cdecl, sure, hook = replace)]
pub fn battle_panel_draw();

/// The defend button's action (`DEFEND_BUTTON`, and game key 0x64 in the battle's normal mode): the active hero defends (`hero_defend`: defending set, its "defend" animation, its action points spent), then it is selected again; hooked (battle_replay).
#[game_function(0x004b_2400, cdecl, sure, hook = replace)]
pub fn defend_button();

/// The battle panel after a hero change: closes the item list (0x4b2c3a), reopens an open stats or weapon skills popup for a new hero, panel_ammo_refresh(true), LAST_HERO; replaced (panel_hero.rs: the list stays open).
#[game_function(0x004b_2c30, cdecl, sure, hook = replace)]
pub fn panel_hero_changed(hero: Hero);

/// Refreshes the ammo count shown for the active hero's weapon in hand (0x6c624c, from the hero's own stack of its ammo id): every 16th call, or at once when `now`.
#[game_function(0x004b_2ca0, cdecl, sure)]
pub fn panel_ammo_refresh(now: bool);

//! portrait.rs: the battle panel marks hero portraits as the inventory screen does (user
//! request, Phase 4): bars across the portrait when the hero's turn record is set
//! (hero + 0x24610), and the portrait greyed when its points are also below the limit.
//!
//! The inventory screen's draw (`f_0042ed90`) gives a hero's portrait to `draw_portrait`
//! (`f_0047d6e0`: rectangle, sprite, state) with state 3 (the diagonal bars) instead of 2 when
//! a battle is running (0x696ea0), the hero has a turn record (hero + 0x24610) and
//! `(float)**(hero + 0x248b0) - *(float*)(hero + 0x2460c)` is below the limit at 0x508360 (what
//! the hero has left of its action points, less what the next attack costs). The battle panel's
//! draw (`f_004b1d50`) never makes that test.
//!
//! **The hook** (`replace` on `f_0047d6e0`, called with the panel's own portrait rectangles
//! 0x52b3e8 + 16 * i): when the state is 2 and the same test holds for hero i, the state on the
//! stack is changed to 3 and the original runs, so the game's own code draws the mark.

use crate::call_guest;
use crate::cpu::{Cpu, rd32, wr32};
use std::sync::atomic::{AtomicU32, Ordering};

/// The panel's portrait rectangles (x, y, ... 16 bytes each), one per hero.
const PANEL_RECTS: u32 = 0x0052_b3e8;
/// The heroes (pointers) and how many there are.
const HEROES: u32 = 0x006b_4e78;
const HERO_COUNT: u32 = 0x006b_4e90;
/// Non-zero while a battle is running.
const IN_BATTLE: u32 = 0x0069_6ea0;
/// The limit (float) the inventory compares the hero's remaining action points against.
const LIMIT: u32 = 0x0050_8360;

/// `draw_portrait` (f_0047d6e0) has been called. Always returns false: the original runs, with
/// the state argument possibly changed.
pub fn draw(c: &mut Cpu) -> bool {
    let rect = rd32(c.esp + 4);
    let state_at = c.esp + 12;
    if rd32(state_at) != 2 || rect < PANEL_RECTS || (rect - PANEL_RECTS) % 16 != 0 {
        return false;
    }
    let i = (rect - PANEL_RECTS) / 16;
    if i >= rd32(HERO_COUNT) || rd32(IN_BATTLE) == 0 {
        return false;
    }
    let hero = rd32(HEROES + 4 * i);
    if hero == 0 || rd32(hero + 0x24610) == 0 {
        return false;
    }
    let points = rd32(rd32(hero + 0x248b0)) as i32 as f32;
    let spent = f32::from_bits(rd32(hero + 0x2460c));
    if points - spent < f32::from_bits(rd32(LIMIT)) {
        wr32(state_at, 3);
    }
    false
}

/// The battle panel's sprite set (frame 2 is the strip under each portrait; frame 3 the border
/// of the active hero).
const PANEL_SPRITES: u32 = 0x006c_61dc;
/// `draw_sprite_frame` (f_0041b920): ecx = the sprite set, then x, y, frame, rectangle.
const DRAW_SPRITE_FRAME: u32 = 0x0041_b920;
/// What `inventory_open` (f_0042dce0) does to load inventory.spr: `f_0044a910(1, 0x51f5cc)`
/// gives the file, `f_004169e0` (ecx = 0x571708) loads it.
const FIND_SPRITE_FILE: u32 = 0x0044_a910;
const SPRITE_NAME: u32 = 0x0051_f5cc;
const LOAD_SPRITES: u32 = 0x0041_69e0;
const LOADER: u32 = 0x0057_1708;
/// Where the bars sit relative to the portrait's rectangle.
const BARS_DX: u32 = 1;
const BARS_DY: u32 = 1;
/// Our own copy of inventory.spr (0 until first needed): the inventory screen loads it only
/// while it is open, and it holds the bars (frame 3).
static INVENTORY_SPRITES: AtomicU32 = AtomicU32::new(0);

/// `draw_sprite_frame` has been called. The battle panel draws, after each portrait, the strip
/// under it (frame 2 of its set, at the portrait's x + 2, y + 0x32): that is where the inventory
/// screen's bars (frame 3 of inventory.spr, at x + 1, y + 1: bars across the portrait and a gold
/// frame) go for a hero the inventory marks (a battle is running and hero + 0x24610 is set).
/// Always returns false: the call itself goes on.
pub fn bars(c: &mut Cpu) -> bool {
    let set = c.ecx;
    if set == 0 || set != rd32(PANEL_SPRITES) || rd32(c.esp + 12) != 2 {
        return false;
    }
    let (x, y, rect) = (rd32(c.esp + 4), rd32(c.esp + 8), rd32(c.esp + 16));
    if rect == 0 || rd32(IN_BATTLE) == 0 {
        return false;
    }
    let Some(i) = (0..rd32(HERO_COUNT)).find(|i| {
        let r = PANEL_RECTS + 16 * i;
        x == rd32(r).wrapping_add(2) && y == rd32(r + 4).wrapping_add(0x32)
    }) else {
        return false;
    };
    let hero = rd32(HEROES + 4 * i);
    if hero == 0 || rd32(hero + 0x24610) == 0 {
        return false;
    }
    let (edx, esi, edi) = (c.edx, c.esi, c.edi);
    let mut sheet = INVENTORY_SPRITES.load(Ordering::Relaxed);
    if sheet == 0 {
        let file = call_guest(c, FIND_SPRITE_FILE, &[1, SPRITE_NAME]);
        c.ecx = LOADER;
        sheet = call_guest(c, LOAD_SPRITES, &[file]);
        INVENTORY_SPRITES.store(sheet, Ordering::Relaxed);
    }
    if sheet != 0 {
        c.ecx = sheet;
        call_guest(c, DRAW_SPRITE_FRAME, &[rd32(PANEL_RECTS + 16 * i).wrapping_add(BARS_DX), rd32(PANEL_RECTS + 16 * i + 4).wrapping_add(BARS_DY), 3, 0]);
    }
    c.ecx = set;
    (c.edx, c.esi, c.edi) = (edx, esi, edi);
    false
}

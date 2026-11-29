//! walk_heal.rs: out of battle, the panel's push button becomes a heal button: one click heals
//! every hurt hero of the party with the party's healing items, the weakest that do the job, and
//! never more than a hero lacks.
//!
//! **The original** (`RUNTIME.md`, "The panel's buttons"): the panel has 15 buttons, and
//! `panel_button_available` (`f_004b18a0`) says which it offers; out of battle it never offers the
//! push (4), defend (5) or end of turn (12), whose shutters stay shut. Healing out of battle is
//! one item at a time: picked from the item list, then clicked on a hero (`item_reuse.rs`).
//!
//! **Here** (`--original-push-button` turns it off), out of battle only:
//! - **Offered** when the inventory button is (an active hero, no mode holding the panel, no item
//!   waiting for its target) and the plan below heals anyone; the shutter opens and closes by it.
//! - **The plan:** the items are the healing items that only heal (`HEALS`) in the bags of the
//!   party's heroes. Each heal's user is MacFadden while she is in the party (the game adds
//!   ceil(value × 0.15) to the heals she gives, `hero_apply_healing_item`; using an item from
//!   another hero's bag is what giving it to her first and using it would do), else the item's
//!   owner. The hurt heroes are taken least hurt first (only small items fit them); each gets the
//!   set of the items left that heals the most without going past its maximum, and of those the
//!   one with the smallest sum of squared values: the weakest items, the medical kits kept for
//!   battles.
//! - **The tooltip** is "Heal the party +N HP" (`texts.txt`), N the plan's total.
//! - **A click** (the panel calls `push_mode_enter`) makes the plan and applies it through the
//!   game's own `use_healing_item`, one heal every `STEP_TICKS` ticks, so each hero's "+N" and
//!   the healing sound come one after another. A step whose item, heroes or room has changed
//!   meanwhile is skipped; a battle stops the rest.
//! - **The face:** the push button's face from the panel's picture (game_box.spr frame 0), its
//!   icon painted over with the face's own background (a Coons patch from the pixels around it),
//!   then the round lid badge of the Medical Kit's picture (icons\ultrahealer.spr), its
//!   perspective undone and its colours brought to the panel icons' pale green, with the icons'
//!   shadow. Pressed, the face is darker, shadowed at the top and left, and the badge one pixel
//!   down and right, as the game's pressed buttons. Built from the release's own pictures once
//!   per panel sprite set; drawn after the panel, then the button's shutter again over it.

use crate::state;
use bridge::Flow;
use bridge::battle::BATTLE_RUNNING;
use bridge::heroes::{Hero, PARTY};
use bridge::interface::TOOLTIP_TEXT;
use bridge::items::{Item, KIND_PLAIN, PLACE_BAG, use_healing_item};
use bridge::panel::{
    BUTTON_SHUTTERS, HOVERED_BUTTON, INVENTORY_BUTTON, PANEL_BUTTONS, PANEL_SPRITES, PRESSED_BUTTON, PUSH_BUTTON, panel_button_available,
};
use bridge::program::game_file_path;
use bridge::renderer::SCREEN_FORMAT;
use bridge::sprites::{SPRITE_CLIP, SPRITE_LIBRARY, SPRITE_TARGET, SpriteSet, draw_sprite_frame, load_sprite_set};
use bridge::with_game_str;
use bridge::world::{self, WorldObject};
use std::sync::Mutex;

/// The healing items whose use only heals (`hero_apply_healing_item`; kind 0x14,
/// `Tools/Analysis/Scripts/HealingItems.py`): food 20, adhesive tape 30, bandage 35, painkillers
/// 10 (they also end the rage), crazy tablets 40, healing ointment 50, medical kit 80. Left out:
/// the pills (100, they enrage), the unknown drug (120, a random effect) and the two antidotes
/// (they cure without healing).
const HEALS: [u32; 7] = [69, 72, 71, 83, 1042, 1045, 1048];
/// MacFadden's hero id: heals she gives add ceil(value × HEALER_BONUS).
const HEALER_ID: u32 = 0x18;
const HEALER_BONUS: f64 = 0.15;
/// Ticks (30 a second) between two heals of a click.
const STEP_TICKS: u32 = 8;
/// At most this many objects are walked in the level's list (a guard against a broken list).
const MAX_OBJECTS: usize = 100_000;

/// One heal: `user` uses `item` on `target`, which gains `amount`.
#[derive(Clone, Copy)]
struct Heal {
    user: Hero,
    target: Hero,
    item: Item,
    amount: i32,
}

/// The heals of the last click still to come, and the ticks to wait before the next.
struct Queue {
    heals: std::collections::VecDeque<Heal>,
    wait: u32,
}
static QUEUE: Mutex<Option<Queue>> = Mutex::new(None);

/// A hero's health and maximum.
fn health(hero: Hero) -> Option<(i32, i32)> {
    let c = hero.object().as_character()?;
    Some((c.health().get_checked()?.get(), c.max_health().get_checked()?.get()))
}

/// The party's heroes.
fn party() -> Vec<Hero> {
    (0..PARTY.count().get().min(8)).filter_map(|i| PARTY.hero(i).get()).filter(|h| h.deleted().get() == 0).collect()
}

/// What `value` heals when `user` uses it.
fn amount(user: Hero, value: i32) -> i32 {
    if user.id().get() == HEALER_ID { value + (value as f64 * HEALER_BONUS).ceil() as i32 } else { value }
}

/// An item that can be used: one of `HEALS`, in a bag, not used up.
fn usable(item: Item) -> bool {
    item.deleted().get() == 0
        && item.kind_number() == KIND_PLAIN
        && item.place().get_checked().is_some_and(|p| p.get() == PLACE_BAG)
        && item.healing().get_checked().is_some_and(|v| v.get() > 0)
}

/// The heals that bring the party up as far as its items allow without wasting any (see the top
/// of the file).
fn plan() -> Vec<Heal> {
    let party = party();
    let healer = party.iter().copied().find(|h| h.id().get() == HEALER_ID);
    let names: Vec<(Hero, Vec<u8>)> = party.iter().filter_map(|&h| Some((h, h.name()?.to_bytes()))).collect();
    // The items, each with its value and user. Id and deleted mark are every object's: they are
    // checked before asking the game whether the object is an item.
    let mut stock: Vec<(Item, i32, Hero)> = world::objects(MAX_OBJECTS)
        .filter(|o| HEALS.contains(&o.id().get()) && o.deleted().get() == 0)
        .filter_map(WorldObject::as_item)
        .filter(|&i| usable(i))
        .filter_map(|i| {
            let owner = i.owner().get_checked()?;
            let (hero, _) = names.iter().find(|(_, n)| owner.eq_ignore_ascii_case(n))?;
            Some((i, i.healing().get_checked()?.get(), healer.unwrap_or(*hero)))
        })
        .collect();
    // Weakest first; equal ones keep the level's object order (a stable sort).
    stock.sort_by_key(|&(_, v, _)| v);
    let mut hurt: Vec<(Hero, i32)> =
        party.iter().filter_map(|&h| health(h).filter(|&(hp, max)| hp > 0 && hp < max).map(|(hp, max)| (h, max - hp))).collect();
    hurt.sort_by_key(|&(_, missing)| missing);
    let mut heals = Vec::new();
    for (target, missing) in hurt {
        let amounts: Vec<(i32, i32)> = stock.iter().map(|&(_, v, user)| (amount(user, v), v)).collect();
        let mut chosen = best_set(&amounts, missing);
        chosen.sort_unstable_by(|a, b| b.cmp(a));
        for i in chosen {
            let (item, _, user) = stock.remove(i);
            heals.push(Heal { user, target, item, amount: amounts[i].0 });
        }
    }
    heals
}

/// The items (amount healed, value) to use for `missing`: the set with the largest total of
/// amounts not above `missing`, and of those the smallest sum of squared values; their indices.
fn best_set(items: &[(i32, i32)], missing: i32) -> Vec<usize> {
    let room = missing.max(0) as usize;
    // cost[i][h]: the least cost of a set of the first i items healing exactly h.
    let mut cost = vec![vec![None::<u64>; room + 1]; items.len() + 1];
    cost[0][0] = Some(0);
    for (i, &(amount, value)) in items.iter().enumerate() {
        let (a, c) = (amount.max(0) as usize, (value as u64).pow(2));
        for h in 0..=room {
            let skip = cost[i][h];
            let take = if amount > 0 && h >= a { cost[i][h - a].map(|x| x + c) } else { None };
            cost[i + 1][h] = match (skip, take) {
                (Some(s), Some(t)) => Some(s.min(t)),
                (s, t) => s.or(t),
            };
        }
    }
    let Some(mut h) = (1..=room).rev().find(|&h| cost[items.len()][h].is_some()) else { return Vec::new() };
    let mut chosen = Vec::new();
    for i in (0..items.len()).rev() {
        // Prefer leaving item i out when that costs the same.
        if cost[i][h] == cost[i + 1][h] {
            continue;
        }
        chosen.push(i);
        h -= items[i].0 as usize;
    }
    chosen
}

/// Hook on `panel_button_available`: out of battle the push button is offered when the
/// inventory button is and the plan heals anyone.
pub fn available(index: u32) -> Flow<bool> {
    if index != PUSH_BUTTON || state().original_push_button || BATTLE_RUNNING.get() != 0 {
        return Flow::RunOriginal;
    }
    Flow::Done(panel_button_available::original(INVENTORY_BUTTON) && !plan().is_empty())
}

/// Hook on `push_mode_enter`: out of battle, heals the party (the steps come with `tick`).
pub fn enter() -> Flow {
    if state().original_push_button || BATTLE_RUNNING.get() != 0 {
        return Flow::RunOriginal;
    }
    let heals = plan();
    let total: i32 = heals.iter().map(|h| h.amount).sum();
    eprintln!("gorky17: walk heal: {} items, +{total} HP", heals.len());
    *QUEUE.lock().unwrap() = Some(Queue { heals: heals.into(), wait: 0 });
    Flow::Done(())
}

/// After `battle_panel_update`: the heal button's tooltip.
pub fn after_panel_update() {
    if state().original_push_button || BATTLE_RUNNING.get() != 0 || HOVERED_BUTTON.get() != PUSH_BUTTON as i32 {
        return;
    }
    let total: i32 = plan().iter().map(|h| h.amount).sum();
    let mut text = state().texts.get(crate::game::texts::HEAL_PARTY).to_vec();
    text.extend(format!("<cyan> +{total} HP").bytes());
    TOOLTIP_TEXT.set(&text);
}

/// Every location tick: the next heal of a click, when its time has come.
pub fn tick() {
    let mut queue = QUEUE.lock().unwrap();
    let Some(q) = queue.as_mut() else { return };
    if BATTLE_RUNNING.get() != 0 {
        *queue = None;
        return;
    }
    if q.wait > 0 {
        q.wait -= 1;
        return;
    }
    while let Some(heal) = q.heals.pop_front() {
        let party = party();
        let room = health(heal.target).map_or(0, |(hp, max)| if hp > 0 { max - hp } else { 0 });
        let still = party.contains(&heal.user)
            && party.contains(&heal.target)
            && usable(heal.item)
            && heal.item.healing().get_checked().is_some_and(|v| amount(heal.user, v.get()) == heal.amount)
            && heal.amount <= room;
        if !still {
            eprintln!("gorky17: walk heal: a heal for {} skipped (changed meanwhile)", heal.target.name_text());
            continue;
        }
        let used = use_healing_item(heal.user, heal.target, heal.item);
        eprintln!(
            "gorky17: walk heal: {} +{} (item {}, used by {}){}",
            heal.target.name_text(),
            heal.amount,
            heal.item.id().get(),
            heal.user.name_text(),
            if used == 0 { ": refused" } else { "" }
        );
        q.wait = STEP_TICKS;
        return;
    }
    *queue = None;
}

/// The face's place in the panel's picture: the push button's inside, x 190-219, y 22-60 (the
/// button's rectangle starts at x 188, y 21).
const FACE_X: i32 = 190;
const FACE_Y: i32 = 22;
const FACE_W: usize = 30;
const FACE_H: usize = 39;
const BUTTON_X: i32 = 188;
const BUTTON_Y: i32 = 21;
/// The push icon's box in the face (x 192-215, y 29-57 of the picture), painted over from the
/// pixels just around it.
const PATCH: (usize, usize, usize, usize) = (1, 6, 26, 36);
/// The Medical Kit picture's lid badge (frame 0, 152 x 94): an ellipse around (79, 29) with
/// radii 29 and 13; its cross leans by SHEAR (x per y) and TILT (y per x).
const BADGE_CENTRE: (f64, f64) = (79.0, 29.0);
const BADGE_RADII: (f64, f64) = (29.0, 13.0);
const SHEAR: f64 = 0.35;
const TILT: f64 = -0.12;
/// The badge's diameter in the face and where it goes (its corner in the face).
const BADGE: usize = 22;
const BADGE_AT: (usize, usize) = (4, 8);
/// The panel icons' colours from dark to light (the push icon's own range), by brightness.
const RAMP: [(f64, [f64; 3]); 4] = [(0.0, [24.0, 28.0, 16.0]), (0.45, [90.0, 104.0, 80.0]), (0.8, [156.0, 174.0, 148.0]), (1.0, [204.0, 222.0, 198.0])];
/// The Medical Kit's picture and the kind `game_file_path` takes for it.
const ICON_FILE: &[u8] = b"icons\\ultrahealer.spr";
const SPRITE_FILE_KIND: u32 = 1;

/// The faces made for a panel sprite set: plain and pressed, FACE_W × FACE_H screen pixels.
struct Faces {
    set: SpriteSet,
    plain: Vec<u16>,
    pressed: Vec<u16>,
}
static FACES: Mutex<Option<Faces>> = Mutex::new(None);
/// Our own reference to the Medical Kit's picture (None until first needed).
static ICON: Mutex<Option<SpriteSet>> = Mutex::new(None);

/// The screen format's channels as (bits, shift): blue, green, red (red shifted furthest left).
fn channels() -> [(u32, u32); 3] {
    let mut channels: Vec<(u32, u32)> = (0..3)
        .map(|k| {
            let channel = SCREEN_FORMAT.channel(k);
            (8 - (channel.right().get() & 31).min(8), channel.left().get() & 31)
        })
        .collect();
    channels.sort_by_key(|c| c.1);
    [channels[0], channels[1], channels[2]]
}

/// A pixel as red, green, blue (0-255).
fn to_rgb(pixel: u16, format: [(u32, u32); 3]) -> [f64; 3] {
    let [b, g, r] = format.map(|(bits, at)| (((pixel as u32 >> at) & ((1 << bits) - 1)) << (8 - bits)) as f64);
    [r, g, b]
}

/// Red, green, blue (0-255) as a pixel.
fn to_pixel(rgb: [f64; 3], format: [(u32, u32); 3]) -> u16 {
    let [r, g, b] = rgb;
    [b, g, r].iter().zip(format).map(|(&v, (bits, at))| ((v.clamp(0.0, 255.0) as u32 >> (8 - bits)) << at) as u16).fold(0, |a, v| a | v)
}

fn brightness(c: [f64; 3]) -> f64 {
    0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2]
}

/// Fills the inside of the box (x0, y0)-(x1, y1) of `face` from its edges (a Coons patch).
fn patch(face: &mut [[f64; 3]], (x0, y0, x1, y1): (usize, usize, usize, usize)) {
    let at = |x: usize, y: usize| y * FACE_W + x;
    let edges = face.to_vec();
    for y in y0 + 1..y1 {
        for x in x0 + 1..x1 {
            let (u, v) = ((x - x0) as f64 / (x1 - x0) as f64, (y - y0) as f64 / (y1 - y0) as f64);
            for k in 0..3 {
                let side = |x, y| edges[at(x, y)][k];
                face[at(x, y)][k] = (1.0 - u) * side(x0, y) + u * side(x1, y) + (1.0 - v) * side(x, y0) + v * side(x, y1)
                    - ((1.0 - u) * (1.0 - v) * side(x0, y0) + u * (1.0 - v) * side(x1, y0) + (1.0 - u) * v * side(x0, y1) + u * v * side(x1, y1));
            }
        }
    }
}

/// The badge: BADGE × BADGE colours (None outside the round), from the Medical Kit's frame 0.
fn badge(icon: &crate::platform::mac::cursor::Frame, format: [(u32, u32); 3]) -> Vec<Option<[f64; 3]>> {
    const SAMPLES: usize = 4;
    let mut badge = vec![None; BADGE * BADGE];
    for (i, out) in badge.iter_mut().enumerate() {
        let (tx, ty) = (i % BADGE, i / BADGE);
        let (mut sum, mut hits, mut inside) = ([0.0; 3], 0, 0);
        for s in 0..SAMPLES * SAMPLES {
            let u = (tx as f64 + ((s % SAMPLES) as f64 + 0.5) / SAMPLES as f64) / BADGE as f64 * 2.0 - 1.0;
            let v = (ty as f64 + ((s / SAMPLES) as f64 + 0.5) / SAMPLES as f64) / BADGE as f64 * 2.0 - 1.0;
            if u * u + v * v > 1.0 {
                continue;
            }
            inside += 1;
            let x = BADGE_CENTRE.0 + u * BADGE_RADII.0 + SHEAR * v * BADGE_RADII.1;
            let y = BADGE_CENTRE.1 + v * BADGE_RADII.1 + TILT * u * BADGE_RADII.0;
            if x < 0.0 || y < 0.0 || x as usize >= icon.width || y as usize >= icon.height {
                continue;
            }
            if let Some(p) = icon.pixels[y as usize * icon.width + x as usize] {
                let c = to_rgb(p, format);
                (0..3).for_each(|k| sum[k] += c[k]);
                hits += 1;
            }
        }
        if inside > 0 && hits * 2 >= SAMPLES * SAMPLES {
            *out = Some(sum.map(|v| v / hits as f64));
        }
    }
    // Its brightness, stretched over its own range, picks the colour on the icons' ramp.
    let lights: Vec<f64> = badge.iter().flatten().map(|&c| brightness(c)).collect();
    let (low, high) = lights.iter().fold((f64::MAX, f64::MIN), |(l, h), &v| (l.min(v), h.max(v)));
    badge.iter().map(|c| c.map(|c| ramp(((brightness(c) - low) / (high - low).max(1.0)).clamp(0.0, 1.0)))).collect()
}

/// The icons' colour at `t` (0 dark, 1 light).
fn ramp(t: f64) -> [f64; 3] {
    for pair in RAMP.windows(2) {
        let ((a, ca), (b, cb)) = (pair[0], pair[1]);
        if t <= b {
            let f = (t - a) / (b - a);
            return [0, 1, 2].map(|k| ca[k] + (cb[k] - ca[k]) * f);
        }
    }
    RAMP[RAMP.len() - 1].1
}

/// The face with the badge at `(x, y)`: its shadow one pixel down and left (the background
/// halved where the badge doesn't cover it), then the badge.
fn with_badge(face: &[[f64; 3]], badge: &[Option<[f64; 3]>], (x, y): (usize, usize)) -> Vec<[f64; 3]> {
    let mut out = face.to_vec();
    let covered = |bx: i64, by: i64| bx >= 0 && by >= 0 && (bx as usize) < BADGE && (by as usize) < BADGE && badge[by as usize * BADGE + bx as usize].is_some();
    for by in 0..BADGE as i64 {
        for bx in 0..BADGE as i64 {
            let (sx, sy) = (bx - 1, by + 1);
            if covered(bx, by) && !covered(sx, sy) {
                let at = (y as i64 + sy) as usize * FACE_W + (x as i64 + sx) as usize;
                out[at] = out[at].map(|v| v / 2.0);
            }
        }
    }
    for (i, c) in badge.iter().enumerate() {
        if let Some(c) = c {
            out[(y + i / BADGE) * FACE_W + x + i % BADGE] = *c;
        }
    }
    out
}

/// The Medical Kit's picture, loaded the first time.
fn icon() -> Option<SpriteSet> {
    let loaded = *ICON.lock().unwrap();
    loaded.or_else(|| {
        let icon = with_game_str(ICON_FILE, |file| load_sprite_set(SPRITE_LIBRARY, game_file_path(SPRITE_FILE_KIND, file)));
        *ICON.lock().unwrap() = icon;
        icon
    })
}

/// Makes the faces from the panel's picture and the Medical Kit's.
fn make_faces(set: SpriteSet) -> Option<Faces> {
    use crate::platform::mac::cursor::guest_frame;
    let format = channels();
    let panel = guest_frame(set, 0)?;
    let medkit = guest_frame(icon()?, 0)?;
    if panel.width < FACE_X as usize + FACE_W || panel.height < FACE_Y as usize + FACE_H {
        return None;
    }
    let mut face = Vec::with_capacity(FACE_W * FACE_H);
    for y in 0..FACE_H {
        for x in 0..FACE_W {
            face.push(to_rgb(panel.pixels[(FACE_Y as usize + y) * panel.width + FACE_X as usize + x]?, format));
        }
    }
    patch(&mut face, PATCH);
    let badge = badge(&medkit, format);
    let plain = with_badge(&face, &badge, BADGE_AT);
    // Pressed: darker, and darker still in the top three rows and left three columns.
    let dark: Vec<[f64; 3]> = face
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let f = if i / FACE_W < 3 || i % FACE_W < 3 { 0.5 } else { 0.78 };
            c.map(|v| v * f)
        })
        .collect();
    let pressed = with_badge(&dark, &badge, (BADGE_AT.0 + 1, BADGE_AT.1 + 1));
    let pack = |v: Vec<[f64; 3]>| v.into_iter().map(|c| to_pixel(c, format)).collect();
    Some(Faces { set, plain: pack(plain), pressed: pack(pressed) })
}

/// After `battle_panel_draw`, out of battle: the heal button's face over the push button's, then
/// its shutter again.
pub fn draw() {
    if state().original_push_button || BATTLE_RUNNING.get() != 0 {
        return;
    }
    let Some(set) = PANEL_SPRITES.get() else { return };
    let mut faces = FACES.lock().unwrap();
    if faces.as_ref().is_none_or(|f| f.set != set) {
        *faces = make_faces(set);
        if faces.is_none() {
            eprintln!("gorky17: walk heal: no face made (pictures not as expected)");
        }
    }
    let Some(f) = faces.as_ref() else { return };
    let pressed = PRESSED_BUTTON.get() == PUSH_BUTTON as i32 && HOVERED_BUTTON.get() == PUSH_BUTTON as i32;
    let pixels = if pressed { &f.pressed } else { &f.plain };
    let button = PANEL_BUTTONS.rect(PUSH_BUTTON);
    let (left, top) = (button.left().get() + FACE_X - BUTTON_X, button.top().get() + FACE_Y - BUTTON_Y);
    let clip = SPRITE_CLIP;
    let (cl, ct, cr, cb) = (clip.left().get(), clip.top().get(), clip.right().get(), clip.bottom().get());
    for (i, &v) in pixels.iter().enumerate() {
        let (x, y) = (left + (i % FACE_W) as i32, top + (i / FACE_W) as i32);
        if (cl..=cr).contains(&x)
            && (ct..=cb).contains(&y)
            && let Some(pixel) = SPRITE_TARGET.pixel(x, y)
        {
            pixel.set(v);
        }
    }
    let shutter = BUTTON_SHUTTERS.shutter(PUSH_BUTTON);
    if let Some(sprites) = shutter.sprites().get() {
        draw_sprite_frame(sprites, shutter.x().get(), shutter.y().get(), shutter.frame().get() as u32, None);
    }
}

#[cfg(test)]
mod tests {
    use super::best_set;

    fn total(items: &[(i32, i32)], set: &[usize]) -> i32 {
        set.iter().map(|&i| items[i].0).sum()
    }

    #[test]
    fn most_healing_without_waste() {
        // 34 missing: the tape (30) beats the food (20).
        let items = [(20, 20), (30, 30)];
        assert_eq!(total(&items, &best_set(&items, 34)), 30);
        // 45 missing: bandage 35 and painkillers 10.
        let items = [(10, 10), (20, 20), (35, 35), (80, 80)];
        assert_eq!(total(&items, &best_set(&items, 45)), 45);
        // Nothing fits.
        assert!(best_set(&[(80, 80)], 50).is_empty());
    }

    #[test]
    fn weakest_items_first() {
        // 40 missing: two foods, not crazy tablets (40).
        let items = [(20, 20), (20, 20), (40, 40)];
        let mut set = best_set(&items, 40);
        set.sort();
        assert_eq!(set, vec![0, 1]);
    }
}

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
//!   owner. No heal goes past a hero's maximum. The heroes are healed evenly, so that items
//!   running short never leave one hero low while the others are full: of a few candidate plans
//!   the one whose lowest health after it is the highest wins (then the next lowest, and so on;
//!   then the most health healed; then the weakest items). The candidates: the items handed out
//!   one at a time, each to the hero with the least health (then the smallest share of its
//!   maximum) that an item left still fits, as the strongest item of that hero's best set; and
//!   the heroes filled in turn, each with its best set (least hurt first, least health first,
//!   most hurt first). A hero's best set from the items left is the set that heals it the most
//!   without going past its maximum, and of those the one with the smallest sum of squared
//!   values: the weakest items, the medical kits kept for battles.
//! - **The tooltip** is "Heal the party +N HP" (`texts.txt`), N the plan's total.
//! - **A click** (the panel calls `push_mode_enter`) makes the plan and applies it through the
//!   game's own `use_healing_item`, one heal every `STEP_TICKS` ticks, so each hero's "+N" and
//!   the healing sound come one after another. A step whose item, heroes or room has changed
//!   meanwhile is skipped; a battle stops the rest.
//! - **The face:** the push button's face from the panel's picture (game_box.spr frame 0), its
//!   icon painted over with the face's own background (a Coons patch from the pixels around it),
//!   then a raised cross drawn here in the panel icons' pale green (lit from above, a bevel light
//!   at the top and left, dark at the bottom and right) over a soft dark shadow down and left of
//!   it, as the icons have. Pressed, the face is darker, shadowed at the top and left, and the
//!   cross one pixel down and right, as the game's pressed buttons. Made once per panel sprite
//!   set; drawn after the panel, then the button's shutter again over it.

use crate::state;
use bridge::Flow;
use bridge::battle::BATTLE_RUNNING;
use bridge::heroes::{Hero, PARTY};
use bridge::interface::TOOLTIP_TEXT;
use bridge::items::{Item, KIND_PLAIN, PLACE_BAG, use_healing_item};
use bridge::panel::{
    BUTTON_SHUTTERS, HOVERED_BUTTON, INVENTORY_BUTTON, PANEL_BUTTONS, PANEL_SPRITES, PRESSED_BUTTON, PUSH_BUTTON, panel_button_available,
};
use bridge::renderer::SCREEN_FORMAT;
use bridge::sprites::{SPRITE_CLIP, SPRITE_TARGET, SpriteSet, draw_sprite_frame};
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
    let hurt: Vec<(Hero, (i32, i32))> = party.iter().filter_map(|&h| health(h).filter(|&(hp, max)| hp > 0 && hp < max).map(|v| (h, v))).collect();
    let healths: Vec<(i32, i32)> = hurt.iter().map(|&(_, v)| v).collect();
    let items: Vec<(i32, i32)> = stock.iter().map(|&(_, v, user)| (amount(user, v), v)).collect();
    share_out(&healths, &items)
        .into_iter()
        .map(|(hero, i)| {
            let (item, _, user) = stock[i];
            Heal { user, target: hurt[hero].0, item, amount: items[i].0 }
        })
        .collect()
}

/// Whether any item can heal anyone without going past a maximum (the button's test, cheaper
/// than the plan).
fn any_heal() -> bool {
    let party = party();
    let healer = party.iter().copied().find(|h| h.id().get() == HEALER_ID);
    let most = party.iter().filter_map(|&h| health(h).filter(|&(hp, _)| hp > 0).map(|(hp, max)| max - hp)).max().unwrap_or(0);
    if most <= 0 {
        return false;
    }
    let names: Vec<Vec<u8>> = party.iter().filter_map(|h| Some(h.name()?.to_bytes())).collect();
    world::objects(MAX_OBJECTS)
        .filter(|o| HEALS.contains(&o.id().get()) && o.deleted().get() == 0)
        .filter_map(WorldObject::as_item)
        .filter(|&i| usable(i) && i.owner().get_checked().is_some_and(|o| names.iter().any(|n| o.eq_ignore_ascii_case(n))))
        .filter_map(|i| i.healing().get_checked().map(|v| v.get()))
        .any(|v| healer.map_or(v, |h| amount(h, v)) <= most)
}

/// Shares the items (amount healed, value) out among the heroes (health, maximum), evenly: the
/// most even of the candidate plans (see the top of the file), as (hero, item) indices in the
/// order the heals are given.
fn share_out(heroes: &[(i32, i32)], items: &[(i32, i32)]) -> Vec<(usize, usize)> {
    let by = |key: &dyn Fn(usize) -> i32| {
        let mut order: Vec<usize> = (0..heroes.len()).collect();
        order.sort_by_key(|&h| (key(h), h));
        in_turn(heroes, items, &order)
    };
    let candidates = [
        one_at_a_time(heroes, items),
        by(&|h| heroes[h].1 - heroes[h].0),
        by(&|h| heroes[h].0),
        by(&|h| heroes[h].0 - heroes[h].1),
    ];
    // The score: the healths after it from the lowest up, the health healed, minus the cost.
    let score = |plan: &Vec<(usize, usize)>| {
        let mut health: Vec<i32> = heroes.iter().map(|h| h.0).collect();
        for &(h, i) in plan {
            health[h] += items[i].0;
        }
        health.sort_unstable();
        let healed: i32 = plan.iter().map(|&(_, i)| items[i].0).sum();
        let cost: i64 = plan.iter().map(|&(_, i)| (items[i].1 as i64).pow(2)).sum();
        (health, healed, -cost)
    };
    // The first of the best: `max_by_key` keeps the last of equals, so the list goes in reverse.
    candidates.into_iter().rev().max_by_key(score).unwrap_or_default()
}

/// The items handed out one at a time, each to the hero with the least health (then the
/// smallest share of its maximum) that an item left still fits, as the strongest item of its
/// best set.
fn one_at_a_time(heroes: &[(i32, i32)], items: &[(i32, i32)]) -> Vec<(usize, usize)> {
    let mut health: Vec<i32> = heroes.iter().map(|&(hp, _)| hp).collect();
    let mut left: Vec<usize> = (0..items.len()).collect();
    let mut heals = Vec::new();
    loop {
        let mut order: Vec<usize> = (0..heroes.len()).filter(|&h| health[h] < heroes[h].1).collect();
        order.sort_by(|&a, &b| {
            let share = |h: usize| health[h] as f64 / heroes[h].1 as f64;
            health[a].cmp(&health[b]).then(share(a).total_cmp(&share(b))).then(a.cmp(&b))
        });
        let candidates: Vec<(i32, i32)> = left.iter().map(|&i| items[i]).collect();
        let next = order.into_iter().find_map(|h| {
            let set = best_set(&candidates, heroes[h].1 - health[h]);
            set.into_iter().max_by_key(|&k| (candidates[k].0, k)).map(|k| (h, k))
        });
        let Some((hero, k)) = next else { return heals };
        let item = left.remove(k);
        health[hero] += items[item].0;
        heals.push((hero, item));
    }
}

/// The heroes filled in turn, in `order`, each with its best set of the items left.
fn in_turn(heroes: &[(i32, i32)], items: &[(i32, i32)], order: &[usize]) -> Vec<(usize, usize)> {
    let mut left: Vec<usize> = (0..items.len()).collect();
    let mut heals = Vec::new();
    for &h in order {
        let candidates: Vec<(i32, i32)> = left.iter().map(|&i| items[i]).collect();
        let mut set = best_set(&candidates, heroes[h].1 - heroes[h].0);
        set.sort_unstable_by(|a, b| b.cmp(a));
        for k in set {
            heals.push((h, left.remove(k)));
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
    Flow::Done(panel_button_available::original(INVENTORY_BUTTON) && any_heal())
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
/// The cross: CROSS × CROSS pixels with arms ARM wide, its corner in the face (centred on the
/// button's inside).
const CROSS: usize = 20;
const ARM: usize = 8;
const CROSS_AT: (usize, usize) = (5, 9);
/// Its shadow: the cross moved 2 left and 2 down, the face darkened to SHADOW under it and to
/// SHADOW_EDGE one pixel around that.
const SHADOW_OFFSET: (i64, i64) = (-2, 2);
const SHADOW: f64 = 0.35;
const SHADOW_EDGE: f64 = 0.65;
/// The panel icons' colours from dark to light (the push and defend icons' own range), by
/// brightness.
const RAMP: [(f64, [f64; 3]); 4] = [(0.0, [24.0, 28.0, 16.0]), (0.45, [90.0, 104.0, 80.0]), (0.8, [156.0, 174.0, 148.0]), (1.0, [214.0, 230.0, 206.0])];

/// The faces made for a panel sprite set: plain and pressed, FACE_W × FACE_H screen pixels.
struct Faces {
    set: SpriteSet,
    plain: Vec<u16>,
    pressed: Vec<u16>,
}
static FACES: Mutex<Option<Faces>> = Mutex::new(None);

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

/// Whether (x, y) of the cross's box is on the cross.
fn on_cross(x: i64, y: i64) -> bool {
    let (size, arm) = (CROSS as i64, ARM as i64);
    let band = |v: i64| ((size - arm) / 2..(size + arm) / 2).contains(&v);
    (0..size).contains(&x) && (0..size).contains(&y) && (band(x) || band(y))
}

/// The cross's brightness at (x, y), 0-1: lit from above, its top and left edges light, its
/// bottom and right edges dark (a raised bevel two pixels deep).
fn cross_light(x: i64, y: i64) -> f64 {
    let mut t = 0.82 - 0.30 * y as f64 / (CROSS - 1) as f64;
    let open = |dx: i64, dy: i64| !on_cross(x + dx, y + dy);
    if open(0, -1) || open(-1, 0) {
        t += 0.22;
    } else if open(0, -2) || open(-2, 0) {
        t += 0.09;
    }
    if open(0, 1) || open(1, 0) {
        t -= 0.30;
    } else if open(0, 2) || open(2, 0) {
        t -= 0.12;
    }
    t.clamp(0.0, 1.0)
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

/// The face with the cross at `(x, y)`: its shadow first, then the cross.
fn with_cross(face: &[[f64; 3]], (x, y): (usize, usize)) -> Vec<[f64; 3]> {
    let mut out = face.to_vec();
    let (x, y) = (x as i64, y as i64);
    for fy in 0..FACE_H as i64 {
        for fx in 0..FACE_W as i64 {
            // Where this face pixel falls in the shadow's box.
            let (sx, sy) = (fx - x - SHADOW_OFFSET.0, fy - y - SHADOW_OFFSET.1);
            let factor = if on_cross(sx, sy) {
                SHADOW
            } else if (-1..=1).any(|dx| (-1..=1).any(|dy| on_cross(sx + dx, sy + dy))) {
                SHADOW_EDGE
            } else {
                continue;
            };
            let at = fy as usize * FACE_W + fx as usize;
            out[at] = out[at].map(|v| v * factor);
        }
    }
    for cy in 0..CROSS as i64 {
        for cx in 0..CROSS as i64 {
            if on_cross(cx, cy) {
                out[(y + cy) as usize * FACE_W + (x + cx) as usize] = ramp(cross_light(cx, cy));
            }
        }
    }
    out
}

/// Makes the faces from the panel's picture.
fn make_faces(set: SpriteSet) -> Option<Faces> {
    let format = channels();
    let panel = crate::platform::mac::cursor::guest_frame(set, 0)?;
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
    let plain = with_cross(&face, CROSS_AT);
    // Pressed: darker, and darker still in the top three rows and left three columns.
    let dark: Vec<[f64; 3]> = face
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let f = if i / FACE_W < 3 || i % FACE_W < 3 { 0.5 } else { 0.78 };
            c.map(|v| v * f)
        })
        .collect();
    let pressed = with_cross(&dark, (CROSS_AT.0 + 1, CROSS_AT.1 + 1));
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
    use super::{best_set, share_out};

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

    /// Each hero's health after the heals.
    fn after(heroes: &[(i32, i32)], items: &[(i32, i32)]) -> Vec<i32> {
        let mut health: Vec<i32> = heroes.iter().map(|h| h.0).collect();
        for (h, i) in share_out(heroes, items) {
            health[h] += items[i].0;
        }
        health
    }

    #[test]
    fn short_items_shared_evenly() {
        // Three heroes 60 down and only 90 to give: 30 each, not one healed full.
        let heroes = [(70, 130), (90, 150), (60, 120)];
        let items = [(30, 30), (30, 30), (30, 30)];
        assert_eq!(after(&heroes, &items), vec![100, 120, 90]);
        // The lowest first: one bandage goes to the one at 20.
        assert_eq!(after(&[(100, 130), (20, 120)], &[(35, 35)]), vec![100, 55]);
    }

    #[test]
    fn enough_items_fill_everyone_without_waste() {
        // 60, 60 and 70 down: three foods, two tapes and two bandages fill them exactly.
        let heroes = [(70, 130), (90, 150), (50, 120)];
        let items = [(20, 20), (20, 20), (20, 20), (30, 30), (30, 30), (35, 35), (35, 35), (35, 35), (80, 80)];
        let health = after(&heroes, &items);
        assert!(health.iter().zip(&heroes).all(|(h, &(_, max))| *h <= max));
        assert_eq!(health, vec![130, 150, 120]);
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

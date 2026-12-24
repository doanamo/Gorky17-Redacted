//! walk_heal.rs: out of battle, the panel's push button becomes a heal button: one click heals
//! every hurt hero of the party with the party's healing items, the weakest that do the job, and
//! never more than a hero lacks.
//!
//! **The original** (`Runtime/Interface.md`, "The panel's buttons"): the panel has 15 buttons, and
//! `panel_button_available` (`f_004b18a0`) says which it offers; out of battle it never offers the
//! push (4), defend (5) or end of turn (12), whose shutters stay shut. Healing out of battle is
//! one item at a time: picked from the item list, then clicked on a hero (`item_reuse.rs`).
//!
//! **Here** (`--no-auto-heal-button` turns it off), out of battle only:
//! - **Offered** when the inventory button is (an active hero, no mode holding the panel, no item
//!   waiting for its target) and the plan below heals anyone; the shutter opens and closes by it.
//! - **The plan:** the items are the healing items that only heal (`HEALS`) in the bags of the
//!   party's heroes. Each heal's user is MacFadden while she is in the party (the game adds
//!   ceil(value × 0.15) to the heals she gives, `hero_apply_healing_item`; using an item from
//!   another hero's bag is what giving it to her first and using it would do), else the item's
//!   owner. No heal ever goes past a hero's maximum. Of all the ways to share the items out
//!   among the hurt heroes, the plan is the best by, in this order: the fewest points left
//!   unhealed beyond `SHORT_OK` (20) per hero (a medical kit fills 80 missing when the smaller
//!   items would leave more than 20); then the health healed weighed against the items used,
//!   each point worth `POINT_WORTH` (100) and each item costing its value squared (weak items
//!   are always used where they fit, a strong one only when it heals clearly more: two tapes
//!   for 80 missing, 20 short, keep the medical kit for battles); then the healths after it
//!   from the lowest up as high as possible (even: items running short never leave one hero
//!   low while the others are full); then the healths as shares of the maximum.
//! - **Finding it:** quick plans first (the items handed out one at a time to the least
//!   healthy hero they fit, and the heroes filled in turn in three orders, each with its own
//!   best set), each bettered by moving or swapping single items while that helps. Then an
//!   exact search over the sets each hurt hero can take (the least healthy first), cutting every
//!   branch that cannot beat the best plan found, by a bound on each field (each hero healed as
//!   far as the items left allow on its own, the items' health poured as water into the lowest
//!   heroes, the cheapest items per point). A big bag with many badly hurt heroes can need more
//!   work than `SEARCH_BUDGET` allows; the best plan found by then is used (the tests pin such a
//!   case). The plan is kept until a health or an item changes.
//! - **Whose items:** the plan only says how many of each kind of item each hero gets; which
//!   bag gives each is chosen afterwards: the bag that holds the most of its kind, then the most
//!   healing of all kinds, then the first hero's. The heals of one kind thus alternate between
//!   bags that hold equally many, and the party's items stay shared out evenly rather than one
//!   bag being emptied first.
//! - **The tooltip** is "Heal the party +N HP" (`text_localization.txt`), N the plan's total (while a
//!   click's heals play, what they still give).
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
use crate::platform::mac::cursor::Frame;
use std::sync::{Arc, Mutex};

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

/// One heal: `user` uses `item`, from `owner`'s bag, on `target`, which gains `amount`.
#[derive(Clone, Copy)]
struct Heal {
    user: Hero,
    owner: Hero,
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
/// The heroes (health, maximum), the items (amount, value) and the plan made for them.
type CachedPlan = (Vec<(i32, i32)>, Vec<(i32, i32)>, Vec<(usize, usize)>);
/// The last plan: the tooltip asks every tick, the search runs only when something changed.
static PLAN_CACHE: Mutex<Option<CachedPlan>> = Mutex::new(None);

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
    // The items, each with its value, user and owner. Id and deleted mark are every object's: they are
    // checked before asking the game whether the object is an item.
    let mut stock: Vec<(Item, i32, Hero, Hero)> = world::objects(MAX_OBJECTS)
        .filter(|o| HEALS.contains(&o.id().get()) && o.deleted().get() == 0)
        .filter_map(WorldObject::as_item)
        .filter(|&i| usable(i))
        .filter_map(|i| {
            let owner = i.owner().get_checked()?;
            let (hero, _) = names.iter().find(|(_, n)| owner.eq_ignore_ascii_case(n))?;
            Some((i, i.healing().get_checked()?.get(), healer.unwrap_or(*hero), *hero))
        })
        .collect();
    // Weakest first; equal ones keep the level's object order (a stable sort).
    stock.sort_by_key(|&(_, v, _, _)| v);
    let hurt: Vec<(Hero, (i32, i32))> = party.iter().filter_map(|&h| health(h).filter(|&(hp, max)| hp > 0 && hp < max).map(|v| (h, v))).collect();
    let healths: Vec<(i32, i32)> = hurt.iter().map(|&(_, v)| v).collect();
    let items: Vec<(i32, i32)> = stock.iter().map(|&(_, v, user, _)| (amount(user, v), v)).collect();
    let owners: Vec<usize> = stock.iter().map(|&(_, _, _, owner)| party.iter().position(|&h| h == owner).unwrap_or(0)).collect();
    let mut shared = {
        let mut cache = PLAN_CACHE.lock().unwrap();
        match cache.as_ref() {
            Some((h, i, plan)) if *h == healths && *i == items => plan.clone(),
            _ => {
                let plan = share_out(&healths, &items);
                *cache = Some((healths.clone(), items.clone(), plan.clone()));
                plan
            }
        }
    };
    balance(&items, &owners, &mut shared);
    shared
        .into_iter()
        .map(|(hero, i)| {
            let (item, _, user, owner) = stock[i];
            Heal { user, owner, target: hurt[hero].0, item, amount: items[i].0 }
        })
        .collect()
}

/// Chooses whose items the plan (hero, item) uses (see the top of the file): each heal keeps its
/// kind of item (amount and value) but takes it from the owner (`owners`, one per item) that holds
/// the most items of that kind still unused, then the most healing of all kinds, then the first
/// owner; within a bag, the first item.
fn balance(items: &[(i32, i32)], owners: &[usize], plan: &mut [(usize, usize)]) {
    let mut left = vec![true; items.len()];
    for heal in plan.iter_mut() {
        let kind = items[heal.1];
        let held = |owner: usize, of_kind: bool| -> i64 {
            (0..items.len()).filter(|&i| left[i] && owners[i] == owner && (!of_kind || items[i] == kind)).map(|i| if of_kind { 1 } else { items[i].1 as i64 }).sum()
        };
        let pick = (0..items.len())
            .filter(|&i| left[i] && items[i] == kind)
            .min_by_key(|&i| (std::cmp::Reverse(held(owners[i], true)), std::cmp::Reverse(held(owners[i], false)), owners[i], i));
        if let Some(i) = pick {
            left[i] = false;
            heal.1 = i;
        }
    }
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

/// Work allowed to the exact search (item sets it looks at) before it settles for the best plan
/// found so far.
const SEARCH_BUDGET: u64 = 300_000;

/// The health a hero may be left short of its maximum at no loss, when that keeps stronger items.
const SHORT_OK: i32 = 20;
/// A point healed weighed against the items used: each item costs its value squared, so a
/// food (400) or a tape (900) is always worth the health it heals, while a medical kit (6400) is
/// not worth it for 20 points more than two tapes give.
const POINT_WORTH: i64 = 100;

/// The points of `unhealed` beyond `SHORT_OK`.
fn short_beyond(unhealed: i32) -> i32 {
    (unhealed - SHORT_OK).max(0)
}

/// A plan's worth, the larger the better, compared field by field: the points left unhealed
/// beyond `SHORT_OK` (each hero's own), negated; the health healed times `POINT_WORTH` less the
/// items' cost (their values squared); the healths after it from the lowest up; the healths as
/// millionths of the maximum from the lowest up.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Worth {
    short: i32,
    score: i64,
    healths: Vec<i32>,
    shares: Vec<i64>,
}

fn worth(heroes: &[(i32, i32)], health: &[i32], healed: i32, cost: i64) -> Worth {
    let short: i32 = health.iter().zip(heroes).map(|(&h, &(_, max))| short_beyond(max - h)).sum();
    let mut healths = health.to_vec();
    healths.sort_unstable();
    let mut shares: Vec<i64> = health.iter().zip(heroes).map(|(&h, &(_, max))| h as i64 * 1_000_000 / max.max(1) as i64).collect();
    shares.sort_unstable();
    Worth { short: -short, score: POINT_WORTH * healed as i64 - cost, healths, shares }
}

/// The items of one amount and value (their indices).
struct Kind {
    amount: i32,
    value: i32,
    items: Vec<usize>,
}

/// A set of items for one hero: how many of each kind, the amount they heal and their cost.
struct Choice {
    take: Vec<u16>,
    sum: i32,
    cost: i64,
}

/// Every set of the items that fits `room`, the best for the hero alone first (as `Worth`: the
/// least short beyond the margin, the best score, the most healing).
fn choices(kinds: &[Kind], counts: &[u16], room: i32) -> Vec<Choice> {
    fn walk(k: usize, kinds: &[Kind], counts: &[u16], room: i32, (sum, cost): (i32, i64), take: &mut Vec<u16>, out: &mut Vec<Choice>) {
        if k == kinds.len() {
            out.push(Choice { take: take.clone(), sum, cost });
            return;
        }
        let kind = &kinds[k];
        let most = counts[k].min(((room - sum) / kind.amount) as u16);
        for n in 0..=most {
            take[k] = n;
            walk(k + 1, kinds, counts, room, (sum + n as i32 * kind.amount, cost + n as i64 * (kind.value as i64).pow(2)), take, out);
        }
        take[k] = 0;
    }
    let mut out = Vec::new();
    walk(0, kinds, counts, room, (0, 0), &mut vec![0; kinds.len()], &mut out);
    out.sort_by_key(|c| (short_beyond(room - c.sum), std::cmp::Reverse(POINT_WORTH * c.sum as i64 - c.cost), std::cmp::Reverse(c.sum)));
    out
}

/// The least cost of a set of the items healing exactly 0, 1, … `room` (None when no set does).
fn exact_costs(kinds: &[Kind], counts: &[u16], room: i32) -> Vec<Option<i64>> {
    let room = room.max(0) as usize;
    let mut cost = vec![None; room + 1];
    cost[0] = Some(0);
    for (kind, &n) in kinds.iter().zip(counts) {
        let (a, c) = (kind.amount as usize, (kind.value as i64).pow(2));
        for _ in 0..(n as usize).min(room / a) {
            for h in (a..=room).rev() {
                if let Some(x) = cost[h - a] {
                    cost[h] = Some(cost[h].map_or(x + c, |y: i64| y.min(x + c)));
                }
            }
        }
    }
    cost
}

/// The most the items left can heal `room` without going past it (a subset sum on a bitset).
fn fill(kinds: &[Kind], left: &[u16], room: i32) -> i32 {
    if room <= 0 {
        return 0;
    }
    let room = room as usize;
    let mut bits = vec![0u64; room / 64 + 1];
    bits[0] = 1;
    for (kind, &n) in kinds.iter().zip(left) {
        let a = kind.amount as usize;
        let (whole, part) = (a / 64, a % 64);
        for _ in 0..(n as usize).min(room / a) {
            for w in (whole..bits.len()).rev() {
                let mut v = bits[w - whole] << part;
                if part > 0 && w > whole {
                    v |= bits[w - whole - 1] >> (64 - part);
                }
                bits[w] |= v;
            }
        }
    }
    (0..=room).rev().find(|&h| bits[h / 64] >> (h % 64) & 1 == 1).unwrap_or(0) as i32
}

/// The exact search: each hurt hero in turn (the least healthy first) tries every set of the
/// items left; the branches that cannot beat the best plan found are cut.
struct Search<'a> {
    heroes: &'a [(i32, i32)],
    kinds: &'a [Kind],
    order: &'a [usize],
    choices: &'a [Vec<Choice>],
    /// For each hero in `order`: the best score a set of the items, all of them still there,
    /// could give it.
    gains: &'a [i64],
    left: Vec<u16>,
    health: Vec<i32>,
    picked: Vec<usize>,
    best: Worth,
    best_takes: Vec<Vec<u16>>,
    work: u64,
}

impl Search<'_> {
    fn dfs(&mut self, p: usize, healed: i32, cost: i64) {
        if p == self.order.len() {
            let found = worth(self.heroes, &self.health, healed, cost);
            if found > self.best {
                self.best = found;
                for (q, &h) in self.order.iter().enumerate() {
                    self.best_takes[h] = self.choices[q][self.picked[q]].take.clone();
                }
            }
            return;
        }
        if self.work >= SEARCH_BUDGET || !self.may_beat(p, healed, cost) {
            return;
        }
        let (choices, h, last) = (self.choices, self.order[p], p + 1 == self.order.len());
        for (i, c) in choices[p].iter().enumerate() {
            self.work += 1;
            if self.work >= SEARCH_BUDGET {
                return;
            }
            if c.take.iter().zip(&self.left).any(|(t, l)| t > l) {
                continue;
            }
            self.left.iter_mut().zip(&c.take).for_each(|(l, t)| *l -= t);
            self.health[h] += c.sum;
            self.picked[p] = i;
            self.dfs(p + 1, healed + c.sum, cost + c.cost);
            self.health[h] -= c.sum;
            self.left.iter_mut().zip(&c.take).for_each(|(l, t)| *l += t);
            // The last hero's first set that fits is its best (the sets' order is `Worth`'s).
            if last {
                return;
            }
        }
    }

    /// Whether the heroes from `p` on can still make a plan better than the best, by bounds on
    /// each field of `Worth` for the heroes left: each healed as far as the items left allow on
    /// its own, and the items' health no more than what they hold in all.
    fn may_beat(&self, p: usize, healed: i32, cost: i64) -> bool {
        let rest = &self.order[p..];
        let room_of = |h: usize| self.heroes[h].1 - self.health[h];
        let fills: Vec<i32> = rest.iter().map(|&h| fill(self.kinds, &self.left, room_of(h))).collect();
        let stock: i32 = self.kinds.iter().zip(&self.left).map(|(k, &n)| k.amount * n as i32).sum();
        // Short beyond the margin: at least each hero's own, and each point healed takes off at
        // most one.
        let fixed: i32 = self.order[..p].iter().map(|&h| short_beyond(room_of(h))).sum();
        let each: i32 = rest.iter().zip(&fills).map(|(&h, f)| short_beyond(room_of(h) - f)).sum();
        let pooled: i32 = rest.iter().map(|&h| short_beyond(room_of(h))).sum::<i32>() - stock;
        let short = -(fixed + each.max(pooled));
        if short != self.best.short {
            return short > self.best.short;
        }
        // The score: the items best for it (the cheapest per point) filling the heroes' room,
        // parts of items allowed, and no more than each hero's best with every item there.
        let room: i32 = fills.iter().sum();
        let mut cheapest: Vec<(f64, f64)> =
            self.kinds.iter().zip(&self.left).filter(|&(_, &n)| n > 0).map(|(k, &n)| ((k.value as f64).powi(2) / k.amount as f64, (k.amount * n as i32) as f64)).collect();
        cheapest.sort_by(|a, b| a.0.total_cmp(&b.0));
        let (mut need, mut gain) = (room as f64, 0.0);
        for (per_point, held) in cheapest {
            if per_point >= POINT_WORTH as f64 {
                break;
            }
            let used = need.min(held);
            gain += used * (POINT_WORTH as f64 - per_point);
            need -= used;
        }
        let gain = ((gain + 1e-6).ceil() as i64).min(self.gains[p..].iter().sum());
        let score = POINT_WORTH * healed as i64 - cost + gain;
        if score != self.best.score {
            return score > self.best.score;
        }
        // The healths: the items' health poured as water into those heroes (the lowest raised
        // first), each up to the most the items left can heal it on its own.
        let caps: Vec<(f64, f64)> = rest.iter().zip(&fills).map(|(&h, &f)| (self.health[h] as f64, (self.health[h] + f) as f64)).collect();
        let water = stock.min(room) as f64;
        let poured = |level: f64| caps.iter().map(|&(now, cap)| (level.min(cap) - now).max(0.0)).sum::<f64>();
        let (mut low, mut high) = (0.0, caps.iter().map(|c| c.1).fold(0.0, f64::max));
        for _ in 0..60 {
            let mid = (low + high) / 2.0;
            if poured(mid) < water { low = mid } else { high = mid }
        }
        let mut healths = self.health.clone();
        for (&h, &(now, cap)) in rest.iter().zip(&caps) {
            // Rounded up, so the bound stays above every whole-number plan.
            healths[h] = high.clamp(now, cap).ceil() as i32;
        }
        healths.sort_unstable();
        healths >= self.best.healths
    }
}

/// A plan as how many items of each kind each hero gets (one row a hero, the last row the items
/// left over): its worth, or None when it heals a hero past its maximum.
fn takes_worth(heroes: &[(i32, i32)], kinds: &[Kind], takes: &[Vec<u16>]) -> Option<Worth> {
    let (mut health, mut healed, mut cost) = (Vec::with_capacity(heroes.len()), 0, 0);
    for (&(hp, max), row) in heroes.iter().zip(takes) {
        let sum: i32 = row.iter().zip(kinds).map(|(&n, k)| n as i32 * k.amount).sum();
        if hp + sum > max {
            return None;
        }
        health.push(hp + sum);
        healed += sum;
        cost += row.iter().zip(kinds).map(|(&n, k)| n as i64 * (k.value as i64).pow(2)).sum::<i64>();
    }
    Some(worth(heroes, &health, healed, cost))
}

/// Betters a plan (rows as in `takes_worth`) by single steps while one helps: an item moved from
/// one row to another, or two items of different kinds swapped between two rows.
fn polish(heroes: &[(i32, i32)], kinds: &[Kind], takes: &mut [Vec<u16>]) {
    let Some(mut now) = takes_worth(heroes, kinds, takes) else { return };
    let rows = takes.len();
    let mut better = true;
    while better {
        better = false;
        for (a, b, ka, kb) in (0..rows).flat_map(|a| (0..rows).filter(move |&b| b != a).flat_map(move |b| (0..kinds.len()).flat_map(move |ka| (0..=kinds.len()).map(move |kb| (a, b, ka, kb))))) {
            // Item ka from row a to row b, and item kb (when not kinds.len()) back from b to a.
            let back = kb < kinds.len();
            if takes[a][ka] == 0 || (back && (kb == ka || takes[b][kb] == 0)) {
                continue;
            }
            takes[a][ka] -= 1;
            takes[b][ka] += 1;
            if back {
                takes[b][kb] -= 1;
                takes[a][kb] += 1;
            }
            match takes_worth(heroes, kinds, takes) {
                Some(w) if w > now => {
                    now = w;
                    better = true;
                }
                _ => {
                    if back {
                        takes[a][kb] -= 1;
                        takes[b][kb] += 1;
                    }
                    takes[b][ka] -= 1;
                    takes[a][ka] += 1;
                }
            }
        }
    }
}

/// Shares the items (amount healed, value) out among the heroes (health, maximum): the best plan
/// (see the top of the file), as (hero, item) indices, the least healthy hero's heals first.
fn share_out(heroes: &[(i32, i32)], items: &[(i32, i32)]) -> Vec<(usize, usize)> {
    let mut kinds: Vec<Kind> = Vec::new();
    for (i, &(amount, value)) in items.iter().enumerate().filter(|(_, it)| it.0 > 0) {
        match kinds.iter_mut().find(|k| k.amount == amount && k.value == value) {
            Some(kind) => kind.items.push(i),
            None => kinds.push(Kind { amount, value, items: vec![i] }),
        }
    }
    kinds.sort_by_key(|k| (std::cmp::Reverse(k.amount), k.value));
    let counts: Vec<u16> = kinds.iter().map(|k| k.items.len().min(u16::MAX as usize) as u16).collect();
    let mut order: Vec<usize> = (0..heroes.len()).filter(|&h| heroes[h].0 < heroes[h].1).collect();
    order.sort_by_key(|&h| (heroes[h].0, h));
    let all_choices: Vec<Vec<Choice>> = order.iter().map(|&h| choices(&kinds, &counts, heroes[h].1 - heroes[h].0)).collect();
    let gains: Vec<i64> = order
        .iter()
        .map(|&h| exact_costs(&kinds, &counts, heroes[h].1 - heroes[h].0).iter().enumerate().filter_map(|(x, c)| c.map(|c| POINT_WORTH * x as i64 - c)).max().unwrap_or(0))
        .collect();
    let start: Vec<i32> = heroes.iter().map(|h| h.0).collect();
    let mut search = Search {
        heroes,
        kinds: &kinds,
        order: &order,
        choices: &all_choices,
        gains: &gains,
        left: counts.clone(),
        health: start.clone(),
        picked: vec![0; order.len()],
        best: worth(heroes, &start, 0, 0),
        best_takes: vec![vec![0; kinds.len()]; heroes.len()],
        work: 0,
    };
    // The quick plans first, so that a search cut short still ends with the best of them.
    let kind_of = |i: usize| kinds.iter().position(|k| k.items.contains(&i));
    let by = |key: &dyn Fn(usize) -> i32| {
        let mut order: Vec<usize> = (0..heroes.len()).collect();
        order.sort_by_key(|&h| (key(h), h));
        in_turn(heroes, items, &order)
    };
    for seed in [one_at_a_time(heroes, items), by(&|h| heroes[h].1 - heroes[h].0), by(&|h| heroes[h].0), by(&|h| heroes[h].0 - heroes[h].1)] {
        // One row a hero, and a last row for the items left over.
        let mut takes = vec![vec![0u16; kinds.len()]; heroes.len() + 1];
        takes[heroes.len()] = counts.clone();
        for &(h, i) in &seed {
            let Some(k) = kind_of(i) else { continue };
            takes[h][k] += 1;
            takes[heroes.len()][k] -= 1;
        }
        polish(heroes, &kinds, &mut takes);
        if let Some(found) = takes_worth(heroes, &kinds, &takes[..heroes.len()]).filter(|w| *w > search.best) {
            search.best = found;
            takes.truncate(heroes.len());
            search.best_takes = takes;
        }
    }
    search.dfs(0, 0, 0);
    if search.work >= SEARCH_BUDGET {
        eprintln!("gorky17: walk heal: search cut short, the best plan found is used");
    }
    // The heals: the least healthy hero first, each hero's strongest item first.
    let mut heroes_by_health: Vec<usize> = (0..heroes.len()).collect();
    heroes_by_health.sort_by_key(|&h| (heroes[h].0, h));
    let mut next = vec![0; kinds.len()];
    let mut heals = Vec::new();
    for h in heroes_by_health {
        for (k, &n) in search.best_takes[h].iter().enumerate() {
            for _ in 0..n {
                heals.push((h, kinds[k].items[next[k]]));
                next[k] += 1;
            }
        }
    }
    heals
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
    // While a click's heals play, what they still give; otherwise the plan's.
    let queued = QUEUE.lock().unwrap().as_ref().map(|q| q.heals.iter().map(|h| h.amount).sum::<i32>());
    let total = queued.unwrap_or_else(|| plan().iter().map(|h| h.amount).sum());
    let mut text = state().texts.get(crate::game::texts::HEAL_PARTY).to_vec();
    text.extend(format!("<cyan> +{total} HP").bytes());
    *HEAL_TIP.lock().unwrap() = Some((text.clone(), TOOLTIP_TEXT.to_bytes()));
    TOOLTIP_TEXT.set(&text);
}

/// The heal button's tooltip text last written, and the text it replaced (the original's).
static HEAL_TIP: Mutex<Option<(Vec<u8>, Vec<u8>)>> = Mutex::new(None);

/// The tooltip the original shows where `text` is shown: what the heal button's tooltip
/// replaced, when `text` is that tooltip.
pub fn original_tooltip(text: &[u8]) -> Option<Vec<u8>> {
    HEAL_TIP.lock().unwrap().as_ref().filter(|(heal, _)| heal == text).map(|(_, before)| before.clone())
}

/// Runs `draw` with the push button as the original has it out of battle (its shutter shut),
/// then puts its shutter back: for a drawing in the original's look.
pub fn as_original(draw: impl FnOnce()) {
    if state().original_push_button || BATTLE_RUNNING.get() != 0 {
        return draw();
    }
    let shutter = BUTTON_SHUTTERS.shutter(PUSH_BUTTON);
    let frame = shutter.frame().get();
    shutter.frame().set(shutter.closed_frame().get() as f32);
    draw();
    shutter.frame().set(frame);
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
            "gorky17: walk heal: {} +{} (item {} from {}, used by {}){}",
            heal.target.name_text(),
            heal.amount,
            heal.item.id().get(),
            heal.owner.name_text(),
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
    plain: Arc<Frame>,
    pressed: Arc<Frame>,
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
    let pack = |v: Vec<[f64; 3]>| Arc::new(Frame { width: FACE_W, height: FACE_H, pixels: v.into_iter().map(|c| Some(to_pixel(c, format))).collect() });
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
    let face = if pressed { &f.pressed } else { &f.plain };
    let button = PANEL_BUTTONS.rect(PUSH_BUTTON);
    let (left, top) = (button.left().get() + FACE_X - BUTTON_X, button.top().get() + FACE_Y - BUTTON_Y);
    if crate::render::pictures::own_pictures() {
        crate::render::pictures::draw_own(face, None, left, top, [1.0; 3]);
    } else {
        let clip = SPRITE_CLIP;
        let (cl, ct, cr, cb) = (clip.left().get(), clip.top().get(), clip.right().get(), clip.bottom().get());
        for (i, &v) in face.pixels.iter().enumerate() {
            let (x, y) = (left + (i % FACE_W) as i32, top + (i / FACE_W) as i32);
            if let Some(v) = v
                && (cl..=cr).contains(&x)
                && (ct..=cb).contains(&y)
                && let Some(pixel) = SPRITE_TARGET.pixel(x, y)
            {
                pixel.set(v);
            }
        }
    }
    let shutter = BUTTON_SHUTTERS.shutter(PUSH_BUTTON);
    if let Some(sprites) = shutter.sprites().get() {
        draw_sprite_frame(sprites, shutter.x().get(), shutter.y().get(), shutter.frame().get() as u32, None);
    }
}

#[cfg(test)]
mod tests {
    use super::{balance, best_set, share_out, worth};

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
    fn items_taken_from_the_fullest_bag() {
        // Kinds: tape (30) and food (20); owners 0, 1 and 2.
        let items = [(30, 30), (30, 30), (30, 30), (30, 30), (30, 30), (20, 20), (20, 20)];
        let owners = [0, 0, 0, 1, 1, 2, 2];
        // Four tapes: the first from the bag with three, then turns between equal bags.
        let mut plan = vec![(0, 0), (0, 0), (1, 0), (1, 0)];
        balance(&items, &owners, &mut plan);
        let from: Vec<usize> = plan.iter().map(|&(_, i)| owners[i]).collect();
        assert_eq!(from, vec![0, 0, 1, 0]);
        // Each item once, each heal its own kind and hero.
        let mut used: Vec<usize> = plan.iter().map(|&(_, i)| i).collect();
        used.sort_unstable();
        used.dedup();
        assert_eq!(used.len(), 4);
        assert!(plan.iter().all(|&(_, i)| items[i] == (30, 30)));
        assert_eq!(plan.iter().map(|&(h, _)| h).collect::<Vec<_>>(), vec![0, 0, 1, 1]);
        // Equal counts of a kind: the bag with more healing in all gives first.
        let items = [(20, 20), (20, 20), (80, 80)];
        let mut plan = vec![(0, 0)];
        balance(&items, &[0, 1, 1], &mut plan);
        assert_eq!(plan, vec![(0, 1)]);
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

    /// The plan's worth.
    fn plan_worth(heroes: &[(i32, i32)], items: &[(i32, i32)], plan: &[(usize, usize)]) -> super::Worth {
        let mut health: Vec<i32> = heroes.iter().map(|h| h.0).collect();
        for &(h, i) in plan {
            health[h] += items[i].0;
        }
        assert!(health.iter().zip(heroes).all(|(h, &(_, max))| *h <= max), "a heal past the maximum");
        let healed = plan.iter().map(|&(_, i)| items[i].0).sum();
        worth(heroes, &health, healed, plan.iter().map(|&(_, i)| (items[i].1 as i64).pow(2)).sum())
    }

    #[test]
    fn big_heal_when_small_ones_fall_short() {
        // 80 missing, a tape and a medical kit: the kit (the tape would leave 50 the kit cannot fill).
        assert_eq!(after(&[(40, 120)], &[(30, 30), (80, 80)]), vec![120]);
        // Small ones that make up the 80 go first, the kit is kept.
        let items = [(30, 30), (30, 30), (20, 20), (80, 80)];
        let plan = share_out(&[(40, 120)], &items);
        assert!(plan.iter().all(|&(_, i)| i != 3));
        assert_eq!(after(&[(40, 120)], &items), vec![120]);
        // Across the party: the kit to the one missing 80, the tape to the one missing 30.
        assert_eq!(after(&[(60, 90), (40, 120)], &[(30, 30), (80, 80)]), vec![90, 120]);
    }

    #[test]
    fn the_best_split_of_all() {
        // Small random parties and bags, against every way of giving each item to a hero or not.
        let mut seed = 12345u64;
        let mut next = |n: u64| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) % n
        };
        let values = [10, 20, 30, 35, 40, 50, 80];
        for _ in 0..400 {
            let heroes: Vec<(i32, i32)> = (0..1 + next(3))
                .map(|_| {
                    let max = 40 + 10 * next(10) as i32;
                    (1 + next(max as u64) as i32, max)
                })
                .collect();
            let bonus = next(2) == 0;
            let items: Vec<(i32, i32)> = (0..next(7))
                .map(|_| {
                    let v = values[next(7) as usize];
                    (if bonus { v + (v * 15 + 99) / 100 } else { v }, v)
                })
                .collect();
            let mut best = None;
            for code in 0..(heroes.len() as u64 + 1).pow(items.len() as u32) {
                let (mut c, mut plan) = (code, Vec::new());
                for i in 0..items.len() {
                    let h = (c % (heroes.len() as u64 + 1)) as usize;
                    c /= heroes.len() as u64 + 1;
                    if h > 0 {
                        plan.push((h - 1, i));
                    }
                }
                let mut health: Vec<i32> = heroes.iter().map(|h| h.0).collect();
                plan.iter().for_each(|&(h, i)| health[h] += items[i].0);
                if health.iter().zip(&heroes).all(|(h, &(_, max))| *h <= max) {
                    let w = plan_worth(&heroes, &items, &plan);
                    if best.as_ref().is_none_or(|b| w > *b) {
                        best = Some(w);
                    }
                }
            }
            let found = plan_worth(&heroes, &items, &share_out(&heroes, &items));
            assert!(Some(found) == best, "not the best plan for {heroes:?} {items:?}");
        }
    }

    #[test]
    fn big_bag_within_the_budget() {
        // Six heroes 610 down and 530 to give (20 items): the best plan, which the full search
        // takes far longer to prove, is found within the work allowed.
        let heroes = [(20, 200), (35, 180), (50, 150), (10, 130), (60, 170), (25, 160)];
        let values = [20, 30, 35, 10, 40, 50, 80];
        let items: Vec<(i32, i32)> = (0..20).map(|i| (values[i % 7], values[i % 7])).collect();
        let found = plan_worth(&heroes, &items, &share_out(&heroes, &items));
        assert_eq!((found.short, found.score, found.healths), (0, 38525, vec![130, 145, 150, 150, 160, 180]));
    }

    #[test]
    fn a_little_short_to_keep_strong_items() {
        // 80 missing, two tapes and a medical kit: the tapes, 20 short, the kit kept.
        assert_eq!(after(&[(40, 120)], &[(30, 30), (30, 30), (80, 80)]), vec![100]);
        // Weak items are never held back: two foods for 40, a food for 20.
        assert_eq!(after(&[(60, 100)], &[(20, 20), (20, 20)]), vec![100]);
        assert_eq!(after(&[(80, 100)], &[(20, 20)]), vec![100]);
        // 60 is filled (two foods and two painkillers), not left 20 short with four painkillers.
        let items = [(20, 20), (20, 20), (20, 20), (10, 10), (10, 10), (10, 10), (10, 10)];
        assert_eq!(after(&[(40, 100)], &items), vec![100]);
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

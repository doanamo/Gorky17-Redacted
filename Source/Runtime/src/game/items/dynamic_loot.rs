//! dynamic_loot.rs: what a chest would hold if its amounts followed what the party has. It only
//! prints that, for each difficulty, whenever a chest's window opens: the chest is not changed.
//!
//! **The need, not a factor:** a chest tops the party's stock up to a target, between a minimum
//! and a maximum. The whole party shares one stock (every item a hero in the party owns).
//! - **Firepower** is the damage the ammo and the throwables can still deal: a round of a gun
//!   the party owns, or a throwable, is worth `HIT_SHARE` of its listed damage (every gun fires
//!   one round per attack). Its target is a number of the original game's normal battles, by
//!   the enemies' health in that part of the game (`battle_health`). It never reads the
//!   enemy health settings: how strong the enemies are and what the chests give are apart.
//! - **One gun** fills at most a share of that target, half with up to two sorts of guns and
//!   less with more, and so do the throwables together. So an empty rifle beside a full
//!   shotgun gets little: the party is meant to use what it has.
//! - **Healing** is the health the healing items give, less what the party is wounded; its target
//!   is a multiple of the party's full health.
//!
//! **Each row** of the chest starts at its minimum (2 rounds per gun that fires it, one of
//! anything else, on easy and normal a share of the original's, never above what the chest holds) and what is missing is handed out one round
//! or item at a time, to the sort that is furthest from its share, up to the maximum. Anything
//! else stays as it is: guns, armour, keys, antidotes, what stuns (darts, Stun Grenades), the
//! rare heavy weapons, and ammo for a gun the party doesn't have.
//!
//! **The hook** (`opened`, on `chest_window_open`): the original fills the window's rows from
//! the chest's script first. The window opens again each time the player looks into the chest,
//! so a chest is printed each time. The part of the game is the location's folder, noted when
//! its data loads (`location_loading`).

use std::sync::atomic::{AtomicU32, Ordering};

use bridge::chest::{ChestRow, ChestWindow, chest_window_open};
use bridge::items::{Item, KIND_AMMO, KIND_PLAIN, TRANQUILIZER_ANTIDOTE};
use bridge::world::{WorldObject, objects};
use bridge::{Flow, GameStr};

use super::party;

/// The share of its listed damage a hit is worth: about 75% for a hero halfway up the weapon's
/// levels, and a quarter of that lost to armour, killing blows, defending and immune enemies.
const HIT_SHARE: f32 = 0.55;

/// The throwables that count and change, by item id: Grenade, Throwing Knife, Molotov Cocktail,
/// Combat Gas Grenade, Petrol Bottle, Vodka Bottle.
const THROWABLES: [u32; 6] = [35, 40, 86, 1027, 1030, 1032];

/// More rows than any chest has.
const MOST_ROWS: u32 = 16;

/// The items of a row at most: the row's 0x40 bytes hold no more.
const MOST_ITEMS: u32 = 12;

/// The number the current location's folder starts with (1 the port ... 5 the laboratory).
static PART: AtomicU32 = AtomicU32::new(1);

/// How generous the chests are.
struct Difficulty {
    name: &'static str,
    /// The firepower the party should have, in normal battles of the original game.
    battles: f32,
    /// The healing it should have, in times its full health.
    healing: f32,
    /// The most a row can hold, in times what the original's does.
    most: f32,
    /// The least, in the same measure (`Row::least` holds as well).
    least: f32,
}

/// The least and the most keep the three apart where the need can't: a party with plenty (the
/// port) gets the least, one that is short the most.
/// Drafted with a campaign played from the game's data (`LootBalance.py`, which reads these lines).
const DIFFICULTIES: [Difficulty; 3] = [
    Difficulty { name: "easy", battles: 4.5, healing: 2.0, most: 1.5, least: 0.65 },
    Difficulty { name: "normal", battles: 3.5, healing: 1.5, most: 1.0, least: 0.4 },
    Difficulty { name: "hard", battles: 2.5, healing: 1.0, most: 0.85, least: 0.0 },
];

/// The enemies' health in a normal battle of the original game (no boss) in a part of the game,
/// rounded to 25 (`BattleHealth.py`). The sewers have one small battle and count as the port.
fn battle_health(part: u32) -> f32 {
    match part {
        0..=2 => 225.0,
        3 => 350.0,
        _ => 400.0,
    }
}

/// What a row of a chest holds.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Sort {
    /// Rounds for the party's guns that fire this item id.
    Ammo(u32),
    Throwable,
    Healing,
    /// Never changed.
    Fixed,
}

/// A row of a chest: what it holds, how much of it, what one round or item is worth (damage or
/// health), and the least it may be cut to.
#[derive(Clone, Copy)]
struct Row {
    sort: Sort,
    amount: u32,
    worth: f32,
    least: u32,
}

/// The guns of the party that fire one sort of ammo, and its rounds.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Guns {
    ammo: u32,
    count: u32,
    damage: f32,
    rounds: u32,
}

/// What the party has.
#[derive(Default)]
struct Stock {
    guns: Vec<Guns>,
    /// The throwables' worth in damage.
    throwables: f32,
    /// The health its healing items give.
    healing: f32,
    /// The party's full health, and what it is short of it.
    health: f32,
    wounds: f32,
}

impl Stock {
    fn worth_of(&self, sort: Sort) -> f32 {
        match sort {
            Sort::Ammo(ammo) => self.guns.iter().filter(|g| g.ammo == ammo).map(|g| g.rounds as f32 * g.damage * HIT_SHARE).sum(),
            Sort::Throwable => self.throwables,
            Sort::Healing => self.healing - self.wounds,
            Sort::Fixed => 0.0,
        }
    }

    fn firepower(&self) -> f32 {
        self.guns.iter().map(|g| self.worth_of(Sort::Ammo(g.ammo))).sum::<f32>() + self.throwables
    }

    /// The share of the firepower target one sort of ammo, or the throwables, may fill: half
    /// with up to two sorts of guns, 2/5 with three, a third with four.
    fn share(&self) -> f32 {
        2.0 / (self.guns.len().max(2) + 2) as f32
    }
}

/// The amounts the rows get on a difficulty, given the enemies' health in a normal battle.
fn amounts(rows: &[Row], stock: &Stock, difficulty: &Difficulty, battle: f32) -> Vec<u32> {
    let firepower = difficulty.battles * battle;
    let healing = difficulty.healing * stock.health;
    let target = |sort| if sort == Sort::Healing { healing } else { firepower * stock.share() };
    let most = |row: &Row| (row.amount as f32 * difficulty.most) as u32;
    let least = |row: &Row| row.least.max((row.amount as f32 * difficulty.least).ceil() as u32).min(row.amount);
    let mut given: Vec<u32> = rows.iter().map(|row| if row.sort == Sort::Fixed { row.amount } else { least(row) }).collect();
    // One round or item at a time; every turn gives one, so the rows' maximums end it.
    loop {
        let added = |is: &dyn Fn(Sort) -> bool| -> f32 {
            rows.iter().zip(&given).filter(|(row, _)| is(row.sort)).map(|(row, &n)| n as f32 * row.worth).sum()
        };
        let armed = stock.firepower() + added(&|sort| matches!(sort, Sort::Ammo(_) | Sort::Throwable));
        let next = rows
            .iter()
            .enumerate()
            .filter(|&(i, row)| row.sort != Sort::Fixed && row.worth > 0.0 && given[i] < most(row))
            .filter_map(|(i, row)| {
                let (has, target) = (stock.worth_of(row.sort) + added(&|sort| sort == row.sort), target(row.sort));
                let fits = has + row.worth <= target && (row.sort == Sort::Healing || armed + row.worth <= firepower);
                // The sort furthest from its target first, and within it the row cut the most.
                fits.then(|| (i, has / target, given[i] as f32 / row.amount as f32))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1).then(a.2.total_cmp(&b.2)));
        let Some((i, ..)) = next else { return given };
        given[i] += 1;
    }
}

/// Hook on `location_data_load`: notes the part of the game from the path of the location's
/// sprite pack (`...\dat\03_museum\sprite.dat`).
pub fn location_loading(sprite_path: Option<GameStr>) {
    if let Some(part) = sprite_path.and_then(|path| part_of(&path.to_bytes())) {
        PART.store(part, Ordering::Relaxed);
    }
}

/// The number the folder of a location or battle starts with (`03_museum`, `03__museum_guard`).
fn part_of(path: &[u8]) -> Option<u32> {
    let folder = path.rsplit(|&b| b == b'\\').nth(1)?;
    match folder {
        [tens @ b'0'..=b'9', ones @ b'0'..=b'9', b'_', ..] => Some(((tens - b'0') * 10 + ones - b'0') as u32),
        _ => None,
    }
}

/// Hook on `chest_window_open`: once the original has filled the window, prints what each
/// difficulty would put into the chest.
pub fn opened(window: ChestWindow, chest: WorldObject, busy: u32) -> Flow {
    chest_window_open::original(window, chest, busy);
    let stock = party_stock();
    let rows: Vec<(ChestRow, Row)> =
        (0..window.row_count().get().clamp(0, MOST_ROWS as i32) as u32).filter_map(|i| Some((window.row(i), row(window.row(i), &stock)?))).collect();
    if rows.iter().all(|(_, row)| row.sort == Sort::Fixed) {
        return Flow::Done(());
    }
    let battle = battle_health(PART.load(Ordering::Relaxed));
    let plain: Vec<Row> = rows.iter().map(|&(_, row)| row).collect();
    let results: Vec<Vec<u32>> = DIFFICULTIES.iter().map(|d| amounts(&plain, &stock, d, battle)).collect();
    let each = |of: &dyn Fn(&Difficulty) -> f32| DIFFICULTIES.iter().map(|d| format!("{} {:.0}", d.name, of(d))).collect::<Vec<_>>().join(", ");
    eprintln!("gorky17: loot: {}, a normal battle here {battle:.0} health (only shown, the chest is unchanged)", chest.name_text());
    eprintln!("gorky17: loot:   firepower {:.0} (targets: {})", stock.firepower(), each(&|d| d.battles * battle));
    for guns in &stock.guns {
        eprintln!("gorky17: loot:     {} gun(s) with {} rounds of {}", guns.count, guns.rounds, name(guns.ammo));
    }
    eprintln!("gorky17: loot:     throwables worth {:.0}", stock.throwables);
    eprintln!(
        "gorky17: loot:   healing {:.0}, wounds {:.0}, full health {:.0} (targets: {})",
        stock.healing,
        stock.wounds,
        stock.health,
        each(&|d| d.healing * stock.health)
    );
    for (i, (window_row, row)) in rows.iter().enumerate() {
        let id = window_row.item(0).get().map_or(0, |item| item.id().get());
        let amounts = DIFFICULTIES.iter().zip(&results).map(|(d, amounts)| format!("{} {}", d.name, amounts[i])).collect::<Vec<_>>().join(", ");
        let why = if row.sort == Sort::Fixed { " (never changed)" } else { "" };
        eprintln!("gorky17: loot:   {} x{}: {amounts}{why}", name(id), row.amount);
    }
    Flow::Done(())
}

/// An item's name by its id, as the tooltip shows it.
fn name(id: u32) -> String {
    bridge::canvas::get_string(id).to_string_lossy()
}

/// What the party has: its heroes' health and every undeleted item they own.
fn party_stock() -> Stock {
    let heroes: Vec<_> = party::heroes().into_iter().filter(|&hero| party::flag(hero) == 0 && hero.deleted().get() == 0).collect();
    let names: Vec<Vec<u8>> = heroes.iter().filter_map(|hero| hero.name()).map(GameStr::to_bytes).collect();
    let mut stock = Stock::default();
    for hero in &heroes {
        let character = hero.character();
        if let (Some(health), Some(max)) = (character.health().get_checked(), character.max_health().get_checked()) {
            stock.health += max.get().max(0) as f32;
            stock.wounds += (max.get() - health.get()).max(0) as f32;
        }
    }
    let owned: Vec<Item> = objects(5000)
        .filter_map(WorldObject::as_item)
        .filter(|item| item.deleted().get() == 0)
        .filter(|item| item.owner().get_checked().is_some_and(|owner| names.iter().any(|name| name.eq_ignore_ascii_case(&owner.to_bytes()))))
        .collect();
    for &item in &owned {
        if THROWABLES.contains(&item.id().get()) {
            stock.throwables += worth(item);
        } else if heals(item) {
            stock.healing += worth(item);
        } else if let Some((ammo, damage)) = gun(item) {
            match stock.guns.iter_mut().find(|guns| guns.ammo == ammo) {
                Some(guns) => guns.count += 1,
                None => stock.guns.push(Guns { ammo, count: 1, damage, rounds: 0 }),
            }
        }
    }
    for item in owned.iter().filter(|item| item.kind_number() == KIND_AMMO) {
        if let Some(guns) = stock.guns.iter_mut().find(|guns| guns.ammo == item.id().get()) {
            guns.rounds += rounds(*item);
        }
    }
    stock
}

/// The item id of a gun's ammo and its damage. Not the Dart Gun, which deals none.
fn gun(item: Item) -> Option<(u32, f32)> {
    if item.weapon() == 0 {
        return None;
    }
    let ammo = item.ammo_id().filter(|&id| id != 0 && id != u32::MAX)?;
    let damage = item.damage().get_checked()?.get();
    (damage > 0).then_some((ammo, damage as f32))
}

/// Whether it is a healing item whose number may change.
fn heals(item: Item) -> bool {
    item.kind_number() == KIND_PLAIN && item.id().get() != TRANQUILIZER_ANTIDOTE && item.healing().get_checked().is_some_and(|v| v.get() > 0)
}

/// What a throwable (damage) or a healing item (health) is worth.
fn worth(item: Item) -> f32 {
    if heals(item) {
        item.healing().get_checked().map_or(0.0, |v| v.get() as f32)
    } else {
        item.damage().get_checked().map_or(0.0, |v| v.get().max(0) as f32 * HIT_SHARE)
    }
}

/// The rounds of an ammo item.
fn rounds(item: Item) -> u32 {
    item.count().get_checked().map_or(0, |count| (count.get() as i32).max(0) as u32)
}

/// A row of the chest's window, or None for an empty one (already taken).
fn row(row: ChestRow, stock: &Stock) -> Option<Row> {
    let items: Vec<Item> = (0..row.item_count().get().min(MOST_ITEMS)).filter_map(|i| row.item(i).get()).collect();
    let &first = items.first()?;
    let count = items.len() as u32;
    if first.kind_number() == KIND_AMMO {
        let amount = items.iter().map(|&item| rounds(item)).sum();
        let guns = stock.guns.iter().find(|guns| guns.ammo == first.id().get());
        return Some(guns.map_or(Row { sort: Sort::Fixed, amount, worth: 0.0, least: amount }, |guns| Row {
            sort: Sort::Ammo(guns.ammo),
            amount,
            worth: guns.damage * HIT_SHARE,
            least: 2 * guns.count,
        }));
    }
    let sort = if THROWABLES.contains(&first.id().get()) {
        Sort::Throwable
    } else if heals(first) {
        Sort::Healing
    } else {
        Sort::Fixed
    };
    Some(Row { sort, amount: count, worth: worth(first), least: 1 })
}

#[cfg(test)]
mod tests {
    use super::*;

    const RIFLE: u32 = 99;
    const PISTOL: u32 = 79;
    const PORT: f32 = 225.0;

    /// Three heroes with a rifle and a pistol each.
    fn party(rifle: u32, pistol: u32, throwables: f32) -> Stock {
        let guns = vec![Guns { ammo: RIFLE, count: 3, damage: 25.0, rounds: rifle }, Guns { ammo: PISTOL, count: 3, damage: 15.0, rounds: pistol }];
        Stock { guns, throwables, healing: 0.0, health: 400.0, wounds: 0.0 }
    }

    fn ammo(amount: u32) -> Row {
        Row { sort: Sort::Ammo(RIFLE), amount, worth: 25.0 * HIT_SHARE, least: 6 }
    }

    fn healing(amount: u32, worth: f32) -> Row {
        Row { sort: Sort::Healing, amount, worth, least: 1 }
    }

    fn on_each(rows: &[Row], stock: &Stock) -> Vec<Vec<u32>> {
        DIFFICULTIES.iter().map(|d| amounts(rows, stock, d, PORT)).collect()
    }

    #[test]
    fn a_party_low_on_everything_gets_the_agreed_amounts() {
        assert_eq!(on_each(&[ammo(24)], &party(0, 0, 0.0)), [[36], [24], [20]]);
    }

    #[test]
    fn an_empty_rifle_beside_full_weapons_gets_the_minimum() {
        assert_eq!(on_each(&[ammo(24)], &party(0, 60, 600.0)), [[16], [10], [6]]);
    }

    #[test]
    fn a_full_rifle_gets_the_minimum() {
        assert_eq!(on_each(&[ammo(24)], &party(60, 0, 0.0)), [[16], [10], [6]]);
    }

    #[test]
    fn a_minimum_is_never_above_the_chest() {
        assert_eq!(on_each(&[ammo(4)], &party(60, 60, 600.0)), [[4], [4], [4]]);
    }

    #[test]
    fn more_sorts_of_guns_leave_less_for_each() {
        let mut stock = party(0, 0, 0.0);
        stock.guns.push(Guns { ammo: 1034, count: 1, damage: 30.0, rounds: 0 });
        assert_eq!(amounts(&[ammo(24)], &stock, &DIFFICULTIES[1], PORT), [22]);
    }

    #[test]
    fn wounds_count_as_missing_healing() {
        let mut stock = party(0, 0, 0.0);
        stock.healing = 600.0;
        assert_eq!(amounts(&[healing(6, 30.0)], &stock, &DIFFICULTIES[1], PORT), [3]);
        stock.wounds = 120.0;
        assert_eq!(amounts(&[healing(6, 30.0)], &stock, &DIFFICULTIES[1], PORT), [4]);
    }

    #[test]
    fn other_items_stay() {
        let gun = Row { sort: Sort::Fixed, amount: 1, worth: 0.0, least: 1 };
        assert_eq!(on_each(&[gun, ammo(24)], &party(60, 60, 600.0)), [[1, 16], [1, 10], [1, 6]]);
    }

    #[test]
    fn the_part_of_the_game_from_the_folder() {
        assert_eq!(part_of(b"C:\\GORKY17\\dat\\03_museum\\sprite.dat"), Some(3));
        assert_eq!(part_of(b"C:\\GORKY17\\dat\\05__lab_lamare\\sprite.dat"), Some(5));
        assert_eq!(part_of(b"C:\\GORKY17\\dat\\common\\sprite.dat"), None);
    }
}

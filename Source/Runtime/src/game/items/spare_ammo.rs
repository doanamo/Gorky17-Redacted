//! spare_ammo.rs: a chest may hold a few rounds for a gun the party has run dry, though the
//! original puts none of its ammo there, so that a weapon is seldom out of use for long.
//! Part of the dynamic loot (dynamic_loot.rs), on every difficulty; `--no-spare-ammo` turns it off.
//!
//! **The roll:** when a chest is first looked into, each gun with less than a round for every
//! one of its sort (at most 1 for a single gun) whose ammo the chest doesn't hold may get a few
//! rounds in a row of their own. The better the gun, the rarer and the fewer (`SPARES`); the rare
//! heavy weapons get none. However many guns are dry, a chest adds at most `MOST_ROWS` sorts of
//! ammo, fewer if the window has no room for the rows (`ROWS_SHOWN`). The chest's own items don't
//! pay for it (`LootBalance.py`, which reads these lines, shows what it adds up to).
//!
//! **Its luck** comes from the chest's name and what the party has, not from the game's random
//! numbers: loading a save and opening the chest again finds the same, and a battle's box takes
//! no number from the battle's own rolls.
//!
//! **The rows:** the chest window shows the script's strings `itm_1` to `itm_N`, N being
//! `cnt_itm`, and a chest declares only its own. A variable can't be added to a script that runs,
//! and loading a save skips one the script doesn't declare. So `preprocess` (on
//! `script_preprocess_file`) has every chest's script declare `MOST_ROWS` more, also with the
//! feature off: a save may hold them.

use bridge::script::{script_preprocess_file, script_text};
use bridge::{Flow, GameStr};

/// The ammo a chest may add: its item id, the script that makes it, the chance in percent, and the
/// fewest and most rounds.
const SPARES: [(u32, &str, u32, u32, u32); 4] = [
    (79, "ca_pistolammo.s", 60, 2, 4),
    (99, "ca_riffleammo.s", 50, 2, 3),
    (1033, "ca_chaingun_ammo.s", 40, 1, 3),
    (1034, "ca_shotgun_ammo.s", 40, 1, 3),
];

/// The most rows it adds.
const MOST_ROWS: usize = 2;

/// The rows that fit the window's height with its three buttons below them.
const ROWS_SHOWN: usize = 5;

/// The guns of the party that fire one sort of ammo.
#[derive(Clone, Copy)]
pub struct Gun {
    pub ammo: u32,
    pub count: u32,
    pub rounds: u32,
}

/// Rounds a chest adds: the ammo's item id, the script that makes it, how many.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Spare {
    pub ammo: u32,
    pub script: &'static str,
    pub rounds: u32,
}

/// Numbers that look random, the same for the same start (splitmix64).
struct Luck(u64);

impl Luck {
    fn new(chest: &str, guns: &[Gun], worth: f32) -> Luck {
        let mut luck = Luck(0);
        let guns = guns.iter().flat_map(|gun| [gun.ammo, gun.count, gun.rounds]);
        for value in chest.bytes().map(u32::from).chain(guns).chain([worth.to_bits()]) {
            luck.0 ^= value as u64;
            luck.0 = luck.next();
        }
        luck
    }

    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// A number below `end`.
    fn below(&mut self, end: u32) -> u32 {
        ((self.next() >> 32) * end as u64 >> 32) as u32
    }
}

/// What the chest adds: `held` are the item ids it holds, a row each, and `worth` what else the
/// party has (only for the luck).
pub fn roll(chest: &str, guns: &[Gun], held: &[u32], worth: f32) -> Vec<Spare> {
    let mut luck = Luck::new(chest, guns, worth);
    let mut dry: Vec<_> = guns
        .iter()
        .filter(|gun| gun.rounds < gun.count.max(2) && !held.contains(&gun.ammo))
        .filter_map(|gun| SPARES.iter().find(|(ammo, ..)| *ammo == gun.ammo))
        .collect();
    // In a random order, or the first guns would take the rounds and rows from the last.
    for i in (1..dry.len()).rev() {
        dry.swap(i, luck.below(i as u32 + 1) as usize);
    }
    let room = ROWS_SHOWN.saturating_sub(held.len()).min(MOST_ROWS);
    let mut spares = Vec::new();
    for &(ammo, script, chance, fewest, most) in dry {
        if spares.len() == room {
            break;
        }
        if luck.below(100) < chance {
            let rounds = fewest + luck.below(most - fewest + 1);
            spares.push(Spare { ammo, script, rounds });
        }
    }
    spares
}

/// The lines that declare the rows a chest's script lacks; None for any other script.
fn declarations(script: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(script);
    let declares = |kind: &str, name: &str| {
        text.lines().filter_map(|line| line.trim().strip_prefix(kind)?.trim().strip_suffix(';')).any(|declared| declared.trim() == name)
    };
    if !declares("int", "cnt_itm") {
        return None;
    }
    let rows = (1..).take_while(|n| declares("string", &format!("itm_{n}"))).count();
    (rows > 0).then(|| (rows + 1..=rows + MOST_ROWS).map(|n| format!("\r\nstring itm_{n};")).collect::<String>() + "\r\n")
}

/// Hook on `script_preprocess_file`, around the others (`read` is what they do): a chest's own
/// script, read whole with what it includes, declares the rows to add.
pub fn preprocess(file: GameStr, found: u32, read: fn(GameStr, u32) -> Flow) -> Flow {
    // Nothing that needs dropping lives across the calls: a game exception can jump over this
    // frame (Tools/Recompiler/Design.md, section 15).
    let own = file.to_bytes().contains(&b'?');
    let start = script_text().map(|text| text.len());
    if let Flow::RunOriginal = read(file, found) {
        script_preprocess_file::original(file, found);
    }
    let (true, Some(start), Some(text)) = (own, start, script_text()) else { return Flow::Done(()) };
    if let Some(lines) = text.to_bytes().get(start..).and_then(declarations) {
        if !text.append(lines.as_bytes()) {
            eprintln!("gorky17: loot: no room in a chest's script for more rows");
        }
    }
    Flow::Done(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const PISTOL: u32 = 79;
    const RIFLE: u32 = 99;
    const UZI: u32 = 1033;
    const SHOTGUN: u32 = 1034;
    const NAPALM: u32 = 1036;

    fn gun(ammo: u32, count: u32, rounds: u32) -> Gun {
        Gun { ammo, count, rounds }
    }

    /// The rolls of many chests.
    fn rolls(guns: &[Gun], held: &[u32]) -> Vec<Vec<Spare>> {
        (0..4000).map(|i| roll(&format!("box{i}"), guns, held, 0.0)).collect()
    }

    /// The share of chests that add an ammo, in percent.
    fn share(rolls: &[Vec<Spare>], ammo: u32) -> usize {
        100 * rolls.iter().filter(|spares| spares.iter().any(|s| s.ammo == ammo)).count() / rolls.len()
    }

    #[test]
    fn better_guns_get_spares_less_often() {
        for (ammo, _, chance, ..) in SPARES {
            let share = share(&rolls(&[gun(ammo, 1, 0)], &[1, 2, 3]), ammo);
            assert!(share.abs_diff(chance as usize) <= 4, "{ammo}: {share}%");
        }
    }

    #[test]
    fn better_guns_get_fewer_rounds() {
        for (ammo, amounts) in [(PISTOL, vec![2, 3, 4]), (RIFLE, vec![2, 3]), (UZI, vec![1, 2, 3]), (SHOTGUN, vec![1, 2, 3])] {
            let mut seen: Vec<_> = rolls(&[gun(ammo, 1, 0)], &[]).iter().flatten().map(|s| s.rounds).collect();
            seen.sort();
            seen.dedup();
            assert_eq!(seen, amounts, "{ammo}");
        }
    }

    #[test]
    fn only_dry_guns_whose_ammo_the_chest_lacks() {
        let guns = [gun(PISTOL, 4, 4), gun(RIFLE, 3, 0), gun(UZI, 1, 2), gun(NAPALM, 1, 0)];
        assert!(rolls(&guns, &[RIFLE]).iter().all(Vec::is_empty));
        assert!(share(&rolls(&[gun(PISTOL, 4, 3)], &[]), PISTOL) > 0);
        assert!(share(&rolls(&[gun(UZI, 1, 1)], &[]), UZI) > 0);
    }

    #[test]
    fn many_dry_guns_share_a_few_rows() {
        let guns = [gun(PISTOL, 4, 0), gun(RIFLE, 3, 0), gun(UZI, 2, 0), gun(SHOTGUN, 1, 0)];
        for (held, rows) in [(vec![1, 2, 3], 2), (vec![1, 2, 3, 4], 1), (vec![1, 2, 3, 4, 5], 0)] {
            let rolls = rolls(&guns, &held);
            assert_eq!(rolls.iter().map(Vec::len).max(), Some(rows));
        }
    }

    #[test]
    fn the_same_chest_and_party_give_the_same() {
        let guns = [gun(UZI, 2, 0), gun(SHOTGUN, 1, 0)];
        assert_eq!(rolls(&guns, &[]), rolls(&guns, &[]));
    }

    #[test]
    fn a_chest_declares_more_rows() {
        let chest = b"int cnt_itm;\r\nstring itm_1;\r\n  string itm_2;\r\nfunction init()\r\n{\r\n  itm_1 = \"a\";\r\n  cnt_itm=2;\r\n};\r\n";
        assert_eq!(declarations(chest).as_deref(), Some("\r\nstring itm_3;\r\nstring itm_4;\r\n"));
        assert_eq!(declarations(b"int cnt_itm;\r\n"), None);
        assert_eq!(declarations(b"string itm_1;\r\n"), None);
    }
}

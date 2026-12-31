//! format.rs: the lines of `replay.txt` and the points of a battle, written and read back.
//!
//! One line each; a line that starts with `#` or a space is for reading only (the enemies'
//! plans and the hits). Words are separated by spaces; a name with a space or a quote in it is
//! written in double quotes. See Runtime/Testing.md, "Battle replays", for the whole format.

use std::fmt;

/// Which side's turn a point opens (`Start`: the battle's start, before any turn).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Start,
    Heroes,
    Enemies,
}

/// A turn boundary: the battle's start (turn 0), or the start of turn `turn` of a side.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Point {
    pub turn: u32,
    pub side: Side,
}

impl Point {
    pub const START: Point = Point { turn: 0, side: Side::Start };

    /// The snapshot file of the point, relative to the replay's folder.
    pub fn file(self) -> String {
        match self.side {
            Side::Start => "turns/000-start.txt".into(),
            Side::Heroes => format!("turns/{:03}-heroes.txt", self.turn),
            Side::Enemies => format!("turns/{:03}-enemies.txt", self.turn),
        }
    }
}

impl fmt::Display for Point {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self.side {
            Side::Start => write!(f, "start"),
            Side::Heroes => write!(f, "{} heroes", self.turn),
            Side::Enemies => write!(f, "{} enemies", self.turn),
        }
    }
}

/// A point as the command line gives it: `start`, `N heroes`, `N enemies`, or `last heroes`,
/// `last enemies`, `last` (the last such point the replay reached); a side may be written `h` or
/// `e`, and joined to its number (`2h`, `1e`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointArg {
    At(Point),
    Last(Option<Side>),
}

impl PointArg {
    pub fn parse(text: &str) -> Option<PointArg> {
        let mut words: Vec<&str> = text.split_whitespace().collect();
        if let [word] = words[..] {
            let digits = word.find(|c: char| !c.is_ascii_digit()).unwrap_or(word.len());
            if digits > 0 && digits < word.len() {
                words = vec![&word[..digits], &word[digits..]];
            }
        }
        let side = |w: &str| match w {
            "heroes" | "hero" | "player" | "h" => Some(Side::Heroes),
            "enemies" | "enemy" | "e" => Some(Side::Enemies),
            _ => None,
        };
        match words.as_slice() {
            ["start"] => Some(PointArg::At(Point::START)),
            ["last"] => Some(PointArg::Last(None)),
            ["last", s] => side(s).map(|s| PointArg::Last(Some(s))),
            [n, s] => Some(PointArg::At(Point { turn: n.parse().ok().filter(|&n| n > 0)?, side: side(s)? })),
            _ => None,
        }
    }

    /// The point among `points` (in the replay's order) this names.
    pub fn resolve(self, points: &[Point]) -> Option<Point> {
        match self {
            PointArg::At(p) => points.contains(&p).then_some(p),
            PointArg::Last(side) => points.iter().rev().find(|p| p.side != Side::Start && side.is_none_or(|s| p.side == s)).copied(),
        }
    }
}

/// A hero's action, as the game carried it out (Runtime/Testing.md, "Battle replays").
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// `hero_walk_to`: the normal mode's click on the ground.
    Walk { hero: String, x: i32, y: i32 },
    /// The aim mode's click (`aim_mode_act`) with `weapon`, in the heroes' turn.
    Attack { hero: String, weapon: String, x: i32, y: i32 },
    /// The aim mode's click in the enemies' turn: a counter-attack, the mode already entered by
    /// the game with the hero's weapon.
    Counter { hero: String, weapon: String, x: i32, y: i32 },
    /// `aim_mode_cancel` in the enemies' turn: the player left the aim mode, so the hero makes no
    /// counter-attack.
    Decline { hero: String },
    /// `battle_use_healing_item`: an item used on the unit at (x, y).
    Use { hero: String, item: String, x: i32, y: i32 },
    /// `battle_push`: the unit at (x, y) pushed away.
    Push { hero: String, x: i32, y: i32 },
    /// `fighter_face`: the hero turned to face the square next to it (the facing mode).
    Face { hero: String, x: i32, y: i32 },
    /// `defend_button`: the hero defends (guard stance).
    Defend { hero: String },
    /// The active hero the player chose, noted before `End` when it is not the hero of the
    /// turn's last action (whom playback selects for it): a click on a hero or a portrait that
    /// led to no action. Playback selects it (`set_active_hero`).
    Select { hero: String },
    /// `end_turn_mode_enter`: the heroes' turn ends.
    End,
    /// An item's state after the inventory changed (giving, the inventory screen, an item list
    /// pick): owner, place and count. Absolute values, so applying one twice changes nothing.
    Item { name: String, owner: String, place: u32, count: Option<u32>, deleted: bool },
    /// What a hero holds in its hand, after it changed.
    Hand { hero: String, item: Option<String> },
    /// What a hero wears as armour, after it changed.
    Armour { hero: String, item: Option<String> },
    /// `level_up_accept`: the level-up screen's Accept, with the points put into each of its
    /// rows 1-6 (below 0 for a stat lowered). The screen shows `hero`, the active one when it
    /// opened, so this names it only to check.
    LevelUp { hero: String, points: [i32; 6] },
}

impl Action {
    /// The hero the action is done by, if it is one hero's.
    pub fn hero(&self) -> Option<&str> {
        match self {
            Action::Walk { hero, .. }
            | Action::Attack { hero, .. }
            | Action::Counter { hero, .. }
            | Action::Decline { hero }
            | Action::Use { hero, .. }
            | Action::Push { hero, .. }
            | Action::Face { hero, .. }
            | Action::Defend { hero }
            | Action::Select { hero } => Some(hero),
            _ => None,
        }
    }
    /// Whether it changes items only (applied without a seed or a turn of the game's).
    pub fn is_item_change(&self) -> bool {
        matches!(self, Action::Item { .. } | Action::Hand { .. } | Action::Armour { .. })
    }
}

/// One line of `replay.txt`.
#[derive(Clone, Debug, PartialEq)]
pub enum Line {
    /// A header line: `key value...` before the first turn.
    Header(String, String),
    /// A turn boundary, with the seed then and its snapshot file.
    Turn { point: Point, seed: u32 },
    /// A hero's action and the seed just before it (none for item changes).
    Act { action: Action, seed: Option<u32> },
    /// The battle's end: `victory`, `defeat` or `left`.
    Over(String),
}

/// A word of a line: quoted when it holds a space or a quote, `-` for none.
pub fn word(text: &str) -> String {
    if text.is_empty() {
        "\"\"".into()
    } else if text.contains(|c: char| c.is_whitespace() || c == '"') || text == "-" {
        format!("\"{}\"", text.replace('"', "'"))
    } else {
        text.into()
    }
}

/// An optional name: the name, or `-`.
fn name_or_none(name: &Option<String>) -> String {
    name.as_deref().map_or_else(|| "-".into(), word)
}

/// The words of a line (double quotes keep spaces together).
pub fn words(line: &str) -> Vec<String> {
    let (mut out, mut chars) = (Vec::new(), line.chars().peekable());
    loop {
        while chars.next_if(|c| c.is_whitespace()).is_some() {}
        let Some(&first) = chars.peek() else { return out };
        let mut word = String::new();
        if first == '"' {
            chars.next();
            for c in chars.by_ref() {
                if c == '"' {
                    break;
                }
                word.push(c);
            }
        } else {
            while let Some(c) = chars.next_if(|c| !c.is_whitespace()) {
                word.push(c);
            }
        }
        out.push(word);
    }
}

fn seed_text(seed: u32) -> String {
    format!("seed {seed:#010x}")
}

impl fmt::Display for Action {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Action::Walk { hero, x, y } => write!(f, "walk {} {x} {y}", word(hero)),
            Action::Attack { hero, weapon, x, y } => write!(f, "attack {} {} {x} {y}", word(hero), word(weapon)),
            Action::Counter { hero, weapon, x, y } => write!(f, "counter {} {} {x} {y}", word(hero), word(weapon)),
            Action::Decline { hero } => write!(f, "decline {}", word(hero)),
            Action::Use { hero, item, x, y } => write!(f, "use {} {} {x} {y}", word(hero), word(item)),
            Action::Push { hero, x, y } => write!(f, "push {} {x} {y}", word(hero)),
            Action::Face { hero, x, y } => write!(f, "face {} {x} {y}", word(hero)),
            Action::Defend { hero } => write!(f, "defend {}", word(hero)),
            Action::Select { hero } => write!(f, "select {}", word(hero)),
            Action::End => write!(f, "end"),
            Action::Item { name, owner, place, count, deleted } => {
                write!(f, "item {} owner {} place {place}", word(name), word(owner))?;
                if let Some(count) = count {
                    write!(f, " count {count}")?;
                }
                if *deleted {
                    write!(f, " deleted")?;
                }
                Ok(())
            }
            Action::Hand { hero, item } => write!(f, "hand {} {}", word(hero), name_or_none(item)),
            Action::Armour { hero, item } => write!(f, "armour {} {}", word(hero), name_or_none(item)),
            Action::LevelUp { hero, points } => {
                write!(f, "levelup {}", word(hero))?;
                points.iter().try_for_each(|p| write!(f, " {p}"))
            }
        }
    }
}

impl fmt::Display for Line {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Line::Header(key, value) => write!(f, "{key} {value}"),
            Line::Turn { point, seed } => write!(f, "turn {point} {} snapshot {}", seed_text(*seed), point.file()),
            Line::Act { action, seed: Some(seed) } => write!(f, "{action} {}", seed_text(*seed)),
            Line::Act { action, seed: None } => write!(f, "{action}"),
            Line::Over(how) => write!(f, "over {how}"),
        }
    }
}

/// The value after `key` among `words` (`seed 0x…`, `count 5`).
fn after<'a>(words: &'a [String], key: &str) -> Option<&'a str> {
    words.iter().position(|w| w == key).and_then(|i| words.get(i + 1)).map(String::as_str)
}

fn number(text: &str) -> Option<u32> {
    match text.strip_prefix("0x") {
        Some(hex) => u32::from_str_radix(hex, 16).ok(),
        None => text.parse().ok(),
    }
}

/// Reads one line; None for a line for reading only (`#`, an indented line) or a blank one.
/// Err for a line it cannot read.
pub fn parse_line(line: &str) -> Result<Option<Line>, String> {
    if line.trim().is_empty() || line.starts_with('#') || line.starts_with(char::is_whitespace) {
        return Ok(None);
    }
    let w = words(line);
    let bad = || format!("cannot read {line:?}");
    let seed = after(&w, "seed").and_then(number);
    let int = |i: usize| w.get(i).and_then(|v| v.parse::<i32>().ok()).ok_or_else(bad);
    let text = |i: usize| w.get(i).cloned().ok_or_else(bad);
    let optional = |i: usize| text(i).map(|t| (t != "-").then_some(t));
    let action = match w[0].as_str() {
        "turn" => {
            let (point, words_used) = if w.get(1).is_some_and(|x| x == "start") {
                (Point::START, 2)
            } else {
                match PointArg::parse(&w[1..w.len().min(3)].join(" ")) {
                    Some(PointArg::At(p)) => (p, 3),
                    _ => return Err(bad()),
                }
            };
            let seed = after(&w[words_used.min(w.len())..], "seed").and_then(number).ok_or_else(bad)?;
            return Ok(Some(Line::Turn { point, seed }));
        }
        "over" => return Ok(Some(Line::Over(text(1)?))),
        "walk" => Action::Walk { hero: text(1)?, x: int(2)?, y: int(3)? },
        "attack" => Action::Attack { hero: text(1)?, weapon: text(2)?, x: int(3)?, y: int(4)? },
        "counter" => Action::Counter { hero: text(1)?, weapon: text(2)?, x: int(3)?, y: int(4)? },
        "decline" => Action::Decline { hero: text(1)? },
        "use" => Action::Use { hero: text(1)?, item: text(2)?, x: int(3)?, y: int(4)? },
        "push" => Action::Push { hero: text(1)?, x: int(2)?, y: int(3)? },
        "face" => Action::Face { hero: text(1)?, x: int(2)?, y: int(3)? },
        "defend" => Action::Defend { hero: text(1)? },
        "select" => Action::Select { hero: text(1)? },
        "end" => Action::End,
        "item" => Action::Item {
            name: text(1)?,
            owner: after(&w, "owner").ok_or_else(bad)?.to_string(),
            place: after(&w, "place").and_then(number).ok_or_else(bad)?,
            count: after(&w, "count").and_then(number),
            deleted: w.iter().any(|x| x == "deleted"),
        },
        "hand" => Action::Hand { hero: text(1)?, item: optional(2)? },
        "armour" => Action::Armour { hero: text(1)?, item: optional(2)? },
        "levelup" => {
            let mut points = [0; 6];
            for (i, p) in points.iter_mut().enumerate() {
                *p = int(2 + i)?;
            }
            Action::LevelUp { hero: text(1)?, points }
        }
        _ if w.len() >= 2 => return Ok(Some(Line::Header(w[0].clone(), line[w[0].len()..].trim().to_string()))),
        _ => return Err(bad()),
    };
    Ok(Some(Line::Act { action, seed }))
}

/// All the lines of a `replay.txt`, and the problems with the ones it could not read.
pub fn parse(text: &str) -> (Vec<Line>, Vec<String>) {
    let (mut lines, mut problems) = (Vec::new(), Vec::new());
    let mut turns_started = false;
    for (n, line) in text.lines().enumerate() {
        match parse_line(line) {
            // Header lines come only before the first turn; later, an unknown word is a problem.
            Ok(Some(Line::Header(..))) if turns_started => problems.push(format!("line {}: unknown action {line:?}", n + 1)),
            Ok(Some(l)) => {
                turns_started |= matches!(l, Line::Turn { .. });
                lines.push(l);
            }
            Ok(None) => {}
            Err(e) => problems.push(format!("line {}: {e}", n + 1)),
        }
    }
    (lines, problems)
}

/// The header's value for `key`.
pub fn header<'a>(lines: &'a [Line], key: &str) -> Option<&'a str> {
    lines.iter().find_map(|l| match l {
        Line::Header(k, v) if k == key => Some(v.as_str()),
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_read_back_as_written() {
        let lines = vec![
            Line::Header("version".into(), "1".into()),
            Line::Header("level".into(), "04__city_hotelentrance".into()),
            Line::Turn { point: Point::START, seed: 0x1234 },
            Line::Turn { point: Point { turn: 3, side: Side::Heroes }, seed: 0xdeadbeef },
            Line::Act { action: Action::Walk { hero: "Cole".into(), x: 5, y: -2 }, seed: Some(7) },
            Line::Act { action: Action::Attack { hero: "Cole".into(), weapon: "su shotgun".into(), x: 3, y: 4 }, seed: Some(8) },
            Line::Act { action: Action::Counter { hero: "Ovitz".into(), weapon: "ov_pistol".into(), x: 1, y: 2 }, seed: Some(9) },
            Line::Act { action: Action::Decline { hero: "Ovitz".into() }, seed: Some(11) },
            Line::Act { action: Action::Use { hero: "Cole".into(), item: "bandage_1".into(), x: 4, y: 4 }, seed: Some(1) },
            Line::Act { action: Action::Push { hero: "Cole".into(), x: 4, y: 5 }, seed: Some(2) },
            Line::Act { action: Action::Face { hero: "Cole".into(), x: 5, y: 5 }, seed: Some(3) },
            Line::Act { action: Action::Defend { hero: "Cole".into() }, seed: Some(4) },
            Line::Act { action: Action::Item { name: "su_am".into(), owner: "Cole".into(), place: 1, count: Some(12), deleted: false }, seed: None },
            Line::Act { action: Action::Item { name: "food".into(), owner: "".into(), place: 0, count: None, deleted: true }, seed: None },
            Line::Act { action: Action::Hand { hero: "Cole".into(), item: Some("su_rifle".into()) }, seed: None },
            Line::Act { action: Action::Armour { hero: "Cole".into(), item: None }, seed: None },
            Line::Act { action: Action::LevelUp { hero: "Cole".into(), points: [0, 0, 5, -1, 0, 1] }, seed: Some(10) },
            Line::Act { action: Action::Select { hero: "Ovitz".into() }, seed: Some(5) },
            Line::Act { action: Action::End, seed: Some(5) },
            Line::Turn { point: Point { turn: 3, side: Side::Enemies }, seed: 6 },
            Line::Over("victory".into()),
        ];
        let text: String = lines.iter().map(|l| format!("{l}\n  enemy plan (for reading)\n# a comment\n")).collect();
        let (read, problems) = parse(&text);
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(read, lines);
    }

    #[test]
    fn points_resolve() {
        let points = [Point::START, Point { turn: 1, side: Side::Heroes }, Point { turn: 1, side: Side::Enemies }, Point { turn: 2, side: Side::Heroes }];
        let resolve = |t: &str| PointArg::parse(t).and_then(|p| p.resolve(&points));
        assert_eq!(resolve("last enemies"), Some(points[2]));
        assert_eq!(resolve("last"), Some(points[3]));
        assert_eq!(resolve("1 enemies"), Some(points[2]));
        assert_eq!(resolve("1e"), Some(points[2]));
        assert_eq!(resolve("2h"), Some(points[3]));
        assert_eq!(resolve("1 h"), Some(points[1]));
        assert_eq!(resolve("last e"), Some(points[2]));
        assert_eq!(PointArg::parse("1x"), None);
        assert_eq!(PointArg::parse("0e"), None);
        assert_eq!(resolve("2 enemies"), None);
        assert_eq!(resolve("start"), Some(Point::START));
        assert_eq!(PointArg::parse("0 heroes"), None);
        assert_eq!(Point { turn: 12, side: Side::Enemies }.file(), "turns/012-enemies.txt");
    }

    #[test]
    fn unknown_actions_after_the_header_are_problems() {
        let (_, problems) = parse("version 1\nturn start seed 0x1 snapshot turns/000-start.txt\njump Cole 1 2\n");
        assert_eq!(problems.len(), 1);
    }
}

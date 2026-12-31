//! Where the game can go from a location, read from its scripts (dat/<location>/other.dat, common's scriptlets; Datamine.md, "How the
//! game's content is stored"): the doors to other locations and the battles, where on the map they lie, where the party arrives, and
//! the variable of the level's script that is 0 once a battle was fought.

use super::every_picture::archive;
use std::collections::{HashMap, HashSet, VecDeque};

/// A door or a battle of a location.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Way {
    pub to: String,
    /// The place the party has to step on, or the door's.
    place: Option<String>,
    /// Where it is put there.
    arrival: Option<String>,
    /// The variable that is set to 0 as it is taken: once only.
    pub once: Option<String>,
}

#[derive(Default)]
pub struct Location {
    pub ways: Vec<Way>,
    /// The places' middles, in the map's pixels.
    places: HashMap<String, [i32; 2]>,
    /// Where a battle leads back to.
    back: Option<String>,
    /// The models its scripts name.
    models: HashSet<String>,
}

pub struct Routes {
    locations: HashMap<String, Location>,
}

/// Whether the folder of dat/ is a battle's (`NN__name`).
pub fn is_battle(name: &str) -> bool {
    name.get(2..4) == Some("__")
}

/// The part of the story it belongs to: 1 the port, 2 the sewers, 3 the museum, 4 the city, 5 the laboratory.
fn chapter(name: &str) -> u32 {
    name.get(..2).and_then(|n| n.parse().ok()).unwrap_or(0)
}

/// The next larger part: from the port the museum, with the sewers on the way.
fn next_chapter(chapter: u32) -> u32 {
    if chapter == 1 { 3 } else { chapter + 1 }
}

#[derive(Clone, PartialEq, Debug)]
enum Token {
    Word(String),
    Text(String),
    Sign(char),
}

/// A script's words, texts and signs, without its comments.
fn tokens(script: &str) -> Vec<Token> {
    let chars: Vec<char> = script.chars().collect();
    let (mut all, mut i) = (Vec::new(), 0);
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1);
        if c == '/' && next == Some(&'/') {
            i += chars[i..].iter().position(|c| *c == '\n').unwrap_or(chars.len() - i);
        } else if c == '/' && next == Some(&'*') {
            i += 2 + chars[i + 2..].windows(2).position(|w| w == ['*', '/']).map_or(chars.len(), |n| n + 2);
        } else if c == '"' {
            let length = chars[i + 1..].iter().position(|c| *c == '"' || *c == '\n').unwrap_or(chars.len() - i - 1);
            all.push(Token::Text(chars[i + 1..i + 1 + length].iter().collect()));
            i += length + 2;
        } else if c.is_alphanumeric() || c == '_' || c == '#' {
            let length = chars[i..].iter().position(|c| !(c.is_alphanumeric() || "_#.".contains(*c))).unwrap_or(chars.len() - i);
            all.push(Token::Word(chars[i..i + length].iter().collect()));
            i += length;
        } else {
            if !c.is_whitespace() {
                all.push(Token::Sign(c));
            }
            i += 1;
        }
    }
    all
}

/// What an `if` asks for.
#[derive(Default, Clone)]
struct Condition {
    place: Option<String>,
    words: Vec<String>,
}

/// The ways a script file takes; `scriptlets`: the locations a scriptlet leads to.
fn ways(tokens: &[Token], scriptlets: &HashMap<String, Vec<String>>) -> Vec<Way> {
    /// Between two braces.
    struct Block {
        condition: Condition,
        /// The ways before it.
        first: usize,
        /// The variables set to 0 in it.
        zeroed: Vec<String>,
    }
    let word = |i: usize| if let Some(Token::Word(w)) = tokens.get(i) { Some(w.as_str()) } else { None };
    let sign = |i: usize| if let Some(Token::Sign(c)) = tokens.get(i) { Some(*c) } else { None };
    let called = |i: usize| if let (Some('('), Some(Token::Text(t))) = (sign(i + 1), tokens.get(i + 2)) { Some(t.to_lowercase()) } else { None };
    let door = tokens.windows(3).find_map(|t| match t {
        [Token::Word(w), Token::Sign('='), Token::Text(place)] if w == "areaName" => Some(place.to_lowercase()),
        _ => None,
    });
    let mut all: Vec<Way> = Vec::new();
    let mut blocks: Vec<Block> = Vec::new();
    let mut pending = Condition::default();
    let (mut i, mut function) = (0, 0);
    while i < tokens.len() {
        match (word(i), sign(i)) {
            (Some("function"), _) => (blocks, pending, function) = (Vec::new(), Condition::default(), all.len()),
            (Some("if"), _) => {
                let (mut depth, mut condition) = (0, Condition::default());
                for j in i + 1..tokens.len() {
                    match (word(j), sign(j)) {
                        (_, Some('(')) => depth += 1,
                        (_, Some(')')) => depth -= 1,
                        (Some("HeroInArea"), _) => condition.place = called(j),
                        (Some(w), _) => condition.words.push(w.to_string()),
                        _ => {}
                    }
                    if depth == 0 {
                        i = j;
                        break;
                    }
                }
                pending = condition;
            }
            (_, Some('{')) => blocks.push(Block { condition: std::mem::take(&mut pending), first: all.len(), zeroed: Vec::new() }),
            (_, Some('}')) => {
                if let Some(block) = blocks.pop() {
                    let once = block.zeroed.into_iter().find(|v| block.condition.words.contains(v));
                    for way in all[block.first..].iter_mut().filter(|w| w.once.is_none()) {
                        way.once = once.clone();
                    }
                }
            }
            (_, Some(';')) => pending = Condition::default(),
            (Some("LEVEL_Load" | "LEVEL_LoadAB" | "StartScriptlet" | "SetAddonScriptlet"), _) => {
                let place = pending.place.clone().or_else(|| blocks.iter().rev().find_map(|b| b.condition.place.clone())).or_else(|| door.clone());
                let to = match called(i) {
                    Some(name) if word(i).is_some_and(|w| w.ends_with("Scriptlet")) => scriptlets.get(&name).cloned().unwrap_or_default(),
                    name => name.into_iter().collect(),
                };
                all.extend(to.into_iter().map(|to| Way { to, place: place.clone(), ..Way::default() }));
            }
            // After a change of the location in the same function: there.
            (Some("PlaceHeroes" | "PlaceActor"), _) if all.len() > function => {
                if let Some(way) = all.last_mut().filter(|w| w.arrival.is_none()) {
                    let values = tokens[i..].iter().take_while(|t| **t != Token::Sign(';'));
                    way.arrival = values.filter_map(|t| if let Token::Text(place) = t { Some(place.to_lowercase()) } else { None }).next();
                }
            }
            (Some(variable), _) if sign(i + 1) == Some('=') && word(i + 2) == Some("0") => {
                if let Some(block) = blocks.last_mut() {
                    block.zeroed.push(variable.to_string());
                }
            }
            _ => {}
        }
        i += 1;
    }
    all
}

/// The places' middles in a location's `.ar`: a name, then its corners, x, y and a height in a line.
fn places(file: &str) -> HashMap<String, [i32; 2]> {
    let mut all = HashMap::new();
    let mut place: Option<(String, Vec<[f32; 2]>)> = None;
    for line in file.lines().map(str::trim).chain(["areaName:"]) {
        if let Some(name) = line.strip_prefix("areaName:") {
            if let Some((name, corners)) = place.replace((name.trim().to_lowercase(), Vec::new())).filter(|p| !p.1.is_empty()) {
                let middle = [0, 1].map(|k| (corners.iter().map(|c| c[k]).sum::<f32>() / corners.len() as f32) as i32);
                all.insert(name, middle);
            }
        } else if let (Some((_, corners)), Some((x, rest))) = (&mut place, line.split_once(','))
            && let (Ok(x), Some(Ok(y))) = (x.trim().parse(), rest.split(',').next().map(|y| y.trim().parse()))
        {
            corners.push([x, y]);
        }
    }
    all
}

/// The names in quotes, in lower case, after each `word` in a script.
pub fn named(script: &str, word: &str) -> Vec<String> {
    let tokens = tokens(script);
    let after = |i: usize| tokens[i + 1..].iter().take(2).find_map(|t| if let Token::Text(t) = t { Some(t.to_lowercase()) } else { None });
    (0..tokens.len()).filter(|&i| matches!(&tokens[i], Token::Word(w) if w.eq_ignore_ascii_case(word))).filter_map(after).collect()
}

/// The models a script and those it includes name.
fn models(script: &str, classes: &HashMap<String, String>, depth: u32) -> HashSet<String> {
    let mut all: HashSet<String> = named(script, "meshFile").into_iter().collect();
    for include in script.lines().filter_map(|l| l.trim().strip_prefix("#include")).filter(|_| depth < 4) {
        if let Some(class) = classes.get(&include.trim().trim_matches('"').to_lowercase()) {
            all.extend(models(class, classes, depth + 1));
        }
    }
    all
}

impl Routes {
    pub fn read(locations: Vec<String>) -> Routes {
        let texts = |folder: &str, wanted: &dyn Fn(&str) -> bool| -> Vec<(String, String)> {
            let Some(mut archive) = archive(folder, "other.dat") else { return Vec::new() };
            let names = archive.names().into_iter().filter(|n| wanted(n));
            // One byte a character.
            names.filter_map(|n| archive.read(&n).ok().map(|data| (n, data.iter().map(|b| *b as char).collect()))).collect()
        };
        let common = texts("common", &|n| [".scr", ".ss", ".s"].iter().any(|e| n.ends_with(e)));
        let base = |n: &str| n.rsplit('\\').next().unwrap_or(n).to_string();
        let raw: HashMap<String, &String> = common.iter().filter_map(|(n, t)| Some((base(n).strip_suffix(".scr")?.to_string(), t))).collect();
        // A scriptlet may start another.
        let leads = |name: &String| {
            let (mut all, mut left, mut seen) = (Vec::new(), vec![name.clone()], HashSet::new());
            while let Some(text) = left.pop().filter(|n| seen.insert(n.clone())).and_then(|n| raw.get(&n)) {
                all.extend(named(text, "LOADLEVEL"));
                left.extend(named(text, "ADDONSCRIPTLET"));
            }
            all
        };
        let scriptlets: HashMap<String, Vec<String>> = raw.keys().map(|n| (n.clone(), leads(n))).collect();
        let classes: HashMap<String, String> = common.iter().filter(|(n, _)| !n.ends_with(".scr")).map(|(n, t)| (base(n), t.clone())).collect();
        let read = |name: String| {
            let mut location = Location::default();
            let scripts = [".lev", ".are", ".itm", ".hro", ".act", ".ftr", ".obs", ".obs_i", ".ar"];
            for (file, text) in texts(&name, &|n| scripts.iter().any(|e| n.ends_with(e))) {
                if file.ends_with(".ar") {
                    location.places.extend(places(&text));
                    continue;
                }
                location.ways.extend(ways(&tokens(&text), &scriptlets));
                location.models.extend(models(&text, &classes, 0));
                if file.ends_with(".lev") {
                    location.back = named(&text, "backLevel").pop();
                }
            }
            (name.to_lowercase(), location)
        };
        Routes { locations: locations.into_iter().map(read).collect() }
    }

    fn get(&self, name: &str) -> Option<&Location> {
        self.locations.get(name)
    }

    pub fn back(&self, battle: &str) -> Option<&str> {
        self.get(battle)?.back.as_deref()
    }

    pub fn models(&self, name: &str) -> HashSet<String> {
        self.get(name).map(|l| l.models.clone()).unwrap_or_default()
    }

    /// The locations next to `name`, through a door or a battle that leads on.
    fn next_to(&self, name: &str) -> Vec<&Way> {
        let ways = self.get(name).map_or(&[][..], |l| &l.ways);
        ways.iter().filter(|w| !is_battle(&w.to) && w.to != name).collect()
    }

    fn beyond_battles(&self, name: &str) -> impl Iterator<Item = &str> {
        let ways = self.get(name).map_or(&[][..], |l| &l.ways);
        ways.iter().filter(|w| is_battle(&w.to)).filter_map(|w| self.back(&w.to)).filter(move |b| *b != name)
    }

    /// Whether the way parts there: the main location of its part of the story, not a room or a passage.
    fn is_hub(&self, name: &str) -> bool {
        self.next_to(name).iter().map(|w| w.to.as_str()).chain(self.beyond_battles(name)).collect::<HashSet<_>>().len() > 2
    }

    /// Where the party arrives that takes `way` from `from`: as the script says, or at the door that leads back.
    fn arrival(&self, from: &str, way: &Way) -> Option<[i32; 2]> {
        let there = self.get(&way.to)?;
        let back = there.ways.iter().find(|w| w.to == from).and_then(|w| w.place.as_ref());
        [way.arrival.as_ref(), back, Some(&"capt_start".to_string())].into_iter().flatten().find_map(|p| there.places.get(p)).copied()
    }

    /// How far from `party` on the map a way of `from` lies, in steps of 64 pixels. Those of no known place come last.
    fn distance(&self, from: &str, way: &Way, party: Option<[i32; 2]>) -> u32 {
        let place = way.place.as_ref().and_then(|p| self.get(from)?.places.get(p));
        party.zip(place).map_or(u16::MAX as u32, |(a, b)| super::queue::distance(a, *b))
    }

    /// The locations next to `from`, the nearest first: the distance, the name and where the party arrives. No earlier part of the story.
    pub fn nearby(&self, from: &str, party: Option<[i32; 2]>) -> Vec<(u32, String, Option<[i32; 2]>)> {
        let ways = self.next_to(from).into_iter().filter(|w| chapter(&w.to) >= chapter(from));
        first_of_each(ways.map(|w| (self.distance(from, w, party), w.to.clone(), self.arrival(from, w))).collect())
    }

    /// The battles still to come in `from`, the nearest first. `off`: the variables of its script that are 0.
    pub fn battles(&self, from: &str, party: Option<[i32; 2]>, off: &HashSet<String>) -> Vec<(u32, String)> {
        let ways = self.get(from).map_or(&[][..], |l| &l.ways).iter();
        let ways = ways.filter(|w| is_battle(&w.to) && w.once.as_ref().is_none_or(|v| !off.contains(v)));
        first_of_each(ways.map(|w| (self.distance(from, w, party), w.to.clone(), None)).collect()).into_iter().map(|(d, to, _)| (d, to)).collect()
    }

    /// The locations further on, in the order the way leads through them: the rest of this part of the story, then of the next one the way
    /// in and its main location.
    pub fn further(&self, from: &str) -> Vec<String> {
        let last = next_chapter(chapter(from));
        let (mut seen, mut left, mut all) = (HashSet::from([from.to_string()]), VecDeque::from([from.to_string()]), Vec::new());
        while let Some(name) = left.pop_front() {
            for to in self.next_to(&name).iter().map(|w| w.to.as_str()).chain(self.beyond_battles(&name)) {
                if (chapter(from)..=last).contains(&chapter(to)) && seen.insert(to.to_string()) {
                    left.push_back(to.to_string());
                    // One entered from an earlier part is on the way.
                    if chapter(to) == chapter(from) || chapter(&name) < chapter(to) || self.is_hub(to) {
                        all.push(to.to_string());
                    }
                }
            }
        }
        all.sort_by_key(|n| chapter(n));
        all
    }
}

/// Sorted by distance, and each name once.
fn first_of_each(mut all: Vec<(u32, String, Option<[i32; 2]>)>) -> Vec<(u32, String, Option<[i32; 2]>)> {
    all.sort_by_key(|w| w.0);
    let mut seen = HashSet::new();
    all.retain(|w| seen.insert(w.1.clone()));
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_script_tells_its_doors_and_battles() {
        let scriptlets = HashMap::from([("meet".to_string(), vec!["01__c".to_string()])]);
        let level = r#"
            function update() {
                // if (HeroInArea("no")) LEVEL_Load("01__no");
                if (disc && ready1 && HeroInArea("Fight1")) { ready1 = 0; DeleteObject("x"); LEVEL_Load("01__a"); };
                if (ready2 && HeroInArea("fight2")) { ready2=0; if (GUI_IsHero("S")) { StartScriptlet("meet"); }; else { LEVEL_Load("01__b"); }; };
            };"#;
        let way = |to: &str, place: &str, once: Option<&str>| Way { to: to.into(), place: Some(place.into()), arrival: None, once: once.map(String::from) };
        assert_eq!(ways(&tokens(level), &scriptlets), [way("01__a", "fight1", Some("ready1")), way("01__c", "fight2", Some("ready2")), way("01__b", "fight2", Some("ready2"))]);
        let door = r#"function init() { areaName="Door"; isLevelSwitch = 0; }; function LevelSwitch() { LEVEL_LoadAB("01_room"); PlaceActor(GUI_GetSelectedHero(),"Back",0); };"#;
        assert_eq!(ways(&tokens(door), &scriptlets), [Way { to: "01_room".into(), place: Some("door".into()), arrival: Some("back".into()), once: None }]);
        assert_eq!(places("areaCnt=1\r\nareaName: Door\r\npointCnt=2\r\n10,20,0.0\r\n30,60,1.5\r\ncontrolPoint: 9,9,0.0"), HashMap::from([("door".to_string(), [20, 40])]));
    }
}

//! texts.rs: the port's own texts, in the installed release's language. The game's language table
//! (lang.dat's string.tab) has texts only for what the original shows; a feature that shows
//! something new takes its text from `texts.txt` (built in) by a key.
//!
//! **Corrections of the game's texts:** a `texts.txt` key `string_tab_N` replaces string.tab N in
//! its language's release only (no English fallback: each release has its own table). The hook on
//! `get_string` (the one reader of the table) returns it instead of the game's text; the game
//! keeps the pointer, so the text is put once in the game's heap and lives on. Off:
//! `--original-texts`.
//!
//! **Which language:** GOG sells the game in English, German, Spanish, French, Polish and Russian,
//! one release (installer) per language, all with the same `gorky17.exe`. Each install names its
//! language in GOG's `goggame-1207658744.info` next to the exe (`"languages": ["pl-PL"]`); its
//! first two letters pick the lines of `texts.txt`. Without that file, or for a language the file
//! has no line for, the English text is shown.
//!
//! **The game's bytes:** the game's texts are in its release's Windows code page (string.tab of
//! the Polish release is Windows-1250, and its fonts draw those bytes), so a text is turned from
//! UTF-8 into that code page: Windows-1250 for Polish, 1251 for Russian, 1252 for the others.

use bridge::{Flow, GameStr};
use std::collections::HashMap;
use std::path::Path;

/// The frozen state in the label over a character (status_label.rs).
pub const FROZEN: &str = "frozen";
/// The damage and hit chance on the cards while aiming (attack_preview.rs).
pub const ATTACK_DAMAGE: &str = "attack_damage";
pub const ATTACK_HIT: &str = "attack_hit";
/// The panel's heal button out of battle, in its tooltip (walk_heal.rs).
pub const HEAL_PARTY: &str = "heal_party";
/// The quick slot's name in the load and save menus, also the name its saves get, and the toasts
/// of the quick save and load keys (quick_save.rs).
pub const QUICK_SAVE: &str = "quick_save";
pub const QUICK_SAVED: &str = "quick_saved";
pub const QUICK_LOADED: &str = "quick_loaded";
pub const QUICK_CANNOT_SAVE: &str = "quick_cannot_save";
pub const QUICK_CANNOT_LOAD: &str = "quick_cannot_load";
pub const QUICK_NONE: &str = "quick_none";

/// Every key the code uses.
#[cfg(test)]
const KEYS: [&str; 10] = [FROZEN, ATTACK_DAMAGE, ATTACK_HIT, HEAL_PARTY, QUICK_SAVE, QUICK_SAVED, QUICK_LOADED, QUICK_CANNOT_SAVE, QUICK_CANNOT_LOAD, QUICK_NONE];
/// The keys drawn with the main menu's font, which has no capital letters.
#[cfg(test)]
const MENU_FONT_KEYS: [&str; 7] = [FROZEN, QUICK_SAVE, QUICK_SAVED, QUICK_LOADED, QUICK_CANNOT_SAVE, QUICK_CANNOT_LOAD, QUICK_NONE];

/// The texts, built in.
const FILE: &str = include_str!("texts.txt");
/// GOG's file next to the exe that names the release's language.
const GOG_INFO: &str = "goggame-1207658744.info";
/// The language every key has, shown when the release's language has no text.
const ENGLISH: &str = "en";
/// The start of a key that corrects a text of string.tab, before its id.
const STRING_TAB: &str = "string_tab_";

/// A correction of a string.tab text: its bytes, and their copy in the game's heap once made.
struct Correction {
    text: Vec<u8>,
    in_game: Option<GameStr>,
}

/// The texts of one language, in the game's code page.
pub struct Texts {
    texts: HashMap<&'static str, Vec<u8>>,
    /// The corrections of string.tab, by id.
    corrections: HashMap<u32, Correction>,
}

impl Texts {
    /// The texts in the language of the release in `game` (the exe's folder); without the
    /// corrections of string.tab when `original`.
    pub fn new(game: &Path, original: bool) -> Texts {
        let language = std::fs::read_to_string(game.join(GOG_INFO)).ok().and_then(|info| language_of(&info));
        let language = language.unwrap_or_else(|| {
            eprintln!("gorky17: texts: no language in {GOG_INFO}, English used");
            ENGLISH.to_string()
        });
        let mut texts = Texts::for_language(&language);
        if original {
            texts.corrections.clear();
        }
        texts
    }

    /// The texts in `language` (two letters), English where it has none.
    pub fn for_language(language: &str) -> Texts {
        let lines = parse(FILE).unwrap_or_else(|e| panic!("texts.txt: {e}"));
        let mut texts = HashMap::new();
        let mut corrections = HashMap::new();
        for wanted in [ENGLISH, language] {
            for &(key, line_language, text) in lines.iter().filter(|l| l.1 == wanted) {
                match string_tab_id(key) {
                    Some(id) if line_language == language => {
                        corrections.insert(id, Correction { text: encode(line_language, text), in_game: None });
                    }
                    Some(_) => {}
                    None => {
                        texts.insert(key, encode(line_language, text));
                    }
                }
            }
        }
        Texts { texts, corrections }
    }

    /// The text for `key` in the game's code page (the key itself if `texts.txt` lacks it).
    pub fn get<'a>(&'a self, key: &'a str) -> &'a [u8] {
        self.texts.get(key).map_or(key.as_bytes(), Vec::as_slice)
    }
}

/// Hook on `get_string`: the corrected text for a string.tab id `texts.txt` corrects.
pub fn get_string(id: u32) -> Flow<GameStr> {
    let Some(correction) = crate::state().texts.corrections.get_mut(&id) else {
        return Flow::RunOriginal;
    };
    if correction.in_game.is_none() {
        correction.in_game = GameStr::lasting(&correction.text);
    }
    correction.in_game.map_or(Flow::RunOriginal, Flow::Done)
}

/// The string.tab id a key corrects (`string_tab_N`), if it is such a key.
fn string_tab_id(key: &str) -> Option<u32> {
    key.strip_prefix(STRING_TAB)?.parse().ok()
}

/// The language of a goggame-*.info file: the two letters of its first `"languages"` entry, lower case.
fn language_of(info: &str) -> Option<String> {
    let after = &info[info.find("\"languages\"")?..];
    let after = &after[after.find('[')? + 1..];
    let code = &after[after.find('"')? + 1..];
    let code = &code[..code.find(['"', '-'])?];
    (code.len() == 2).then(|| code.to_ascii_lowercase())
}

/// The lines of `texts.txt` as (key, language, text); comments and empty lines left out.
fn parse(file: &str) -> Result<Vec<(&str, &str, &str)>, String> {
    let mut lines = Vec::new();
    for (number, line) in file.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let incomplete = || format!("line {}: expected a key, a language and a text", number + 1);
        let (key, rest) = line.split_once(char::is_whitespace).ok_or_else(incomplete)?;
        let (language, text) = rest.trim_start().split_once(char::is_whitespace).ok_or_else(incomplete)?;
        lines.push((key, language, text.trim()));
    }
    Ok(lines)
}

/// `text` in the code page of `language`'s release; a character it lacks becomes '?'.
fn encode(language: &str, text: &str) -> Vec<u8> {
    text.chars().map(|c| code_page_byte(language, c).unwrap_or(b'?')).collect()
}

/// A character's byte in the code page of `language`'s release, if it has one.
fn code_page_byte(language: &str, c: char) -> Option<u8> {
    /// Windows-1250's Polish letters.
    const POLISH: [(char, u8); 18] = [
        ('ą', 0xb9), ('ć', 0xe6), ('ę', 0xea), ('ł', 0xb3), ('ń', 0xf1), ('ó', 0xf3), ('ś', 0x9c), ('ź', 0x9f), ('ż', 0xbf),
        ('Ą', 0xa5), ('Ć', 0xc6), ('Ę', 0xca), ('Ł', 0xa3), ('Ń', 0xd1), ('Ó', 0xd3), ('Ś', 0x8c), ('Ź', 0x8f), ('Ż', 0xaf),
    ];
    let code = c as u32;
    if code < 0x80 {
        return Some(code as u8);
    }
    match language {
        "pl" => POLISH.iter().find(|&&(letter, _)| letter == c).map(|&(_, byte)| byte),
        // Windows-1251: А-я in order from 0xc0, Ё and ё apart.
        "ru" => match c {
            'А'..='я' => Some(0xc0 | (code - 'А' as u32) as u8),
            'Ё' => Some(0xa8),
            'ё' => Some(0xb8),
            _ => None,
        },
        // Windows-1252: Latin-1's letters and signs at their own codes.
        _ => (0xa0..=0xff).contains(&code).then_some(code as u8),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_line_is_complete_and_in_its_code_page() {
        let lines = parse(FILE).unwrap();
        let mut seen = std::collections::HashSet::new();
        for &(key, language, text) in &lines {
            assert!(seen.insert((key, language)), "{key} {language}: twice");
            assert!(!text.is_empty(), "{key} {language}: no text");
            assert!(text.chars().all(|c| code_page_byte(language, c).is_some()), "{key} {language}: {text} has a letter its code page lacks");
            if key.starts_with(STRING_TAB) {
                assert!(string_tab_id(key).is_some(), "{key}: no string.tab id");
            } else {
                assert!(lines.iter().any(|l| l.0 == key && l.1 == ENGLISH), "{key}: no English line");
            }
        }
        for key in KEYS {
            assert!(lines.iter().any(|l| l.0 == key && l.1 == ENGLISH), "{key}: not in texts.txt");
        }
        for &(key, language, text) in lines.iter().filter(|l| MENU_FONT_KEYS.contains(&l.0)) {
            assert_eq!(text, text.to_lowercase(), "{key} {language}: the menu font has no capital letters");
        }
    }

    #[test]
    fn texts_in_the_game_code_page() {
        assert_eq!(Texts::for_language("pl").get(FROZEN), b"zamro\xbfony");
        assert_eq!(Texts::for_language("fr").get(FROZEN), b"gel\xe9");
        assert_eq!(Texts::for_language("ru").get(FROZEN), b"\xe7\xe0\xec\xee\xf0\xee\xe6\xe5\xed");
        assert_eq!(Texts::for_language("en").get(FROZEN), b"frozen");
        assert_eq!(Texts::for_language("xx").get(FROZEN), b"frozen");
        assert_eq!(Texts::for_language("en").get("no such key"), b"no such key");
    }

    #[test]
    fn corrections_only_in_their_language() {
        let polish = Texts::for_language("pl");
        assert_eq!(polish.corrections[&807].text, b"Os\xb3ona przed \x9crodkami truj\xb9cymi");
        assert!(!polish.texts.contains_key("string_tab_807"));
        assert!(!Texts::for_language("en").corrections.contains_key(&807));
        assert!(!Texts::for_language("xx").corrections.contains_key(&807));
    }

    #[test]
    fn language_from_gog_info() {
        let info = "{\n \"gameId\": \"1207658744\",\n \"language\": \"Polish\",\n \"languages\": [\n  \"pl-PL\"\n ],\n}";
        assert_eq!(language_of(info).as_deref(), Some("pl"));
        assert_eq!(language_of("{\"languages\": [\"en-US\"]}").as_deref(), Some("en"));
        assert_eq!(language_of("{}"), None);
    }
}

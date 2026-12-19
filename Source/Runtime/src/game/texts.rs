//! texts.rs: the port's own texts, in the installed release's language. The game's language table
//! (lang.dat's string.tab) has texts only for what the original shows; a feature that shows
//! something new takes its text from `text_localization.txt` (built in) by a key.
//!
//! **Corrections of the game's texts:** a `text_localization.txt` line `correction LANGUAGE WRONG → RIGHT`
//! fixes a typo of that language's release (no English fallback: each release has its own
//! texts). The game reads its text files a line at a time with `game_file_read_line` (lang.dat's
//! string.tab, items.inf and dialogues, and the scripts); its hook replaces WRONG by RIGHT in each
//! line read, before the game parses it. The game reads string.tab whole several times (six at
//! start-up), so each correction prints `gorky17: texts: corrected "WRONG" → "RIGHT"` only the
//! first time it is made. WRONG is long enough to be found only where it is meant
//! (`CheckCorrections.py`). Off: `--no-fixed-texts`.
//!
//! **Which language:** GOG sells the game in English, German, Spanish, French, Polish and Russian,
//! one release (installer) per language, all with the same `gorky17.exe`. Each install names its
//! language in GOG's `goggame-1207658744.info` next to the exe (`"languages": ["pl-PL"]`); its
//! first two letters pick the lines of `text_localization.txt`. Without that file, or for a language the file
//! has no line for, the English text is shown.
//!
//! **The game's bytes:** the game's texts are in its release's Windows code page (string.tab of
//! the Polish release is Windows-1250, and its fonts draw those bytes), so a text is turned from
//! UTF-8 into that code page: Windows-1250 for Polish, 1251 for Russian, 1252 for the others.

use bridge::canvas::{GameFile, game_file_read_line, read_line_buffer};
use bridge::{Flow, GameStr};
use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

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
/// The captions under the opening cinematic and on arrival in the port (render/caption.rs).
pub const CAPTION_RUSSIA: &str = "caption_russia";
pub const CAPTION_POLAND: &str = "caption_poland";

/// Every key the code uses.
#[cfg(test)]
const KEYS: [&str; 12] = [FROZEN, ATTACK_DAMAGE, ATTACK_HIT, HEAL_PARTY, QUICK_SAVE, QUICK_SAVED, QUICK_LOADED, QUICK_CANNOT_SAVE, QUICK_CANNOT_LOAD, QUICK_NONE, CAPTION_RUSSIA, CAPTION_POLAND];
/// The keys drawn with the main menu's font, which has no capital letters (the menu's label draws
/// its own F, version_label.rs).
#[cfg(test)]
const MENU_FONT_KEYS: [&str; 10] = [FROZEN, QUICK_SAVE, QUICK_SAVED, QUICK_LOADED, QUICK_CANNOT_SAVE, QUICK_CANNOT_LOAD, QUICK_NONE, "improved_look", "original_look", "look_key"];

/// The texts, built in.
const FILE: &str = include_str!("../../../../Data/text_localization.txt");
/// GOG's file next to the exe that names the release's language.
const GOG_INFO: &str = "goggame-1207658744.info";
/// The language every key has, shown when the release's language has no text.
const ENGLISH: &str = "en";
/// The key of a correction of the game's texts.
const CORRECTION: &str = "correction";
/// Between a correction's wrong and right text.
const ARROW: &str = " → ";

/// A correction of the game's texts: both texts as written (for the log), and in the game's code page.
struct Correction {
    wrong_text: &'static str,
    right_text: &'static str,
    wrong: Vec<u8>,
    right: Vec<u8>,
    /// Made (and logged) at least once.
    made: AtomicBool,
}

/// The texts of one language, in the game's code page.
pub struct Texts {
    /// The character each byte of the game's texts stands for (`code_page_char`).
    characters: [Option<char>; 256],
    texts: HashMap<&'static str, Vec<u8>>,
    /// The corrections of the game's texts in this language.
    corrections: Vec<Correction>,
}

impl Texts {
    /// The texts in the language of the release in `game` (the exe's folder); without the
    /// corrections of the game's texts when `original`.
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
        let lines = parse(FILE).unwrap_or_else(|e| panic!("text_localization.txt: {e}"));
        let mut texts = HashMap::new();
        let mut corrections = Vec::new();
        for wanted in [ENGLISH, language] {
            for &(key, line_language, text) in lines.iter().filter(|l| l.1 == wanted) {
                if key != CORRECTION {
                    texts.insert(key, encode(line_language, text));
                } else if let (true, Some((wrong, right))) = (line_language == language, text.split_once(ARROW)) {
                    corrections.push(Correction {
                        wrong_text: wrong,
                        right_text: right,
                        wrong: encode(language, wrong),
                        right: encode(language, right),
                        made: AtomicBool::new(false),
                    });
                }
            }
        }
        Texts { characters: std::array::from_fn(|b| code_page_char(language, b as u8)), texts, corrections }
    }

    /// The character a byte of the game's texts stands for in the release's code page; None
    /// for a code without one (render/fonts.rs draws the game's letters in other fonts).
    pub fn character(&self, byte: u8) -> Option<char> {
        self.characters[byte as usize]
    }

    /// The text for `key` in the game's code page (the key itself if `text_localization.txt` lacks it).
    pub fn get<'a>(&'a self, key: &'a str) -> &'a [u8] {
        self.texts.get(key).map_or(key.as_bytes(), Vec::as_slice)
    }

    /// `line` with every correction's wrong text replaced by its right one; None if it has none.
    fn correct(&self, line: &[u8]) -> Option<Vec<u8>> {
        let mut corrected: Option<Vec<u8>> = None;
        for correction in &self.corrections {
            let current = corrected.as_deref().unwrap_or(line);
            if let Some(at) = find(current, &correction.wrong) {
                if !correction.made.swap(true, Ordering::Relaxed) {
                    eprintln!("gorky17: texts: corrected \"{}\" → \"{}\"", correction.wrong_text, correction.right_text);
                }
                let mut new = current[..at].to_vec();
                let mut rest = &current[at..];
                while let Some(at) = find(rest, &correction.wrong) {
                    new.extend_from_slice(&rest[..at]);
                    new.extend_from_slice(&correction.right);
                    rest = &rest[at + correction.wrong.len()..];
                }
                new.extend_from_slice(rest);
                corrected = Some(new);
            }
        }
        corrected
    }
}

/// Hook on `game_file_read_line`: the line read, with the corrections made in it.
pub fn read_line(file: GameFile, buffer: Option<GameStr>, size: u32) -> Flow<Option<GameStr>> {
    if crate::state().texts.corrections.is_empty() {
        return Flow::RunOriginal;
    }
    // Nothing that needs dropping lives across the call: a game exception can jump over this
    // frame (Tools/Recompiler/Design.md, section 15).
    let Some(line) = game_file_read_line::original(file, buffer, size) else {
        return Flow::Done(None);
    };
    let text = read_line_buffer(line, size);
    if let Some(corrected) = crate::state().texts.correct(&text.to_bytes()) {
        if corrected.len() < size as usize {
            text.set(&corrected);
        } else {
            eprintln!("gorky17: texts: a corrected line is longer than the game's buffer, left as it is");
        }
    }
    Flow::Done(Some(line))
}

/// Where `needle` first starts in `text`.
fn find(text: &[u8], needle: &[u8]) -> Option<usize> {
    text.windows(needle.len()).position(|window| window == needle)
}

/// The language of a goggame-*.info file: the two letters of its first `"languages"` entry, lower case.
fn language_of(info: &str) -> Option<String> {
    let after = &info[info.find("\"languages\"")?..];
    let after = &after[after.find('[')? + 1..];
    let code = &after[after.find('"')? + 1..];
    let code = &code[..code.find(['"', '-'])?];
    (code.len() == 2).then(|| code.to_ascii_lowercase())
}

/// The lines of `text_localization.txt` as (key, language, text); comments and empty lines left out.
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

/// The character `byte` stands for in the code page of `language`'s release, if any: the
/// inverse of `code_page_byte`; control codes have none.
fn code_page_char(language: &str, byte: u8) -> Option<char> {
    match byte {
        0x20..=0x7e => Some(byte as char),
        0x80..=0xff => match language {
            // The Polish letters lie in Latin Extended-A, the Russian ones in Cyrillic.
            "pl" | "ru" => ('\u{a0}'..='\u{17f}').chain('\u{400}'..='\u{45f}').find(|&c| code_page_byte(language, c) == Some(byte)),
            _ => code_page_byte(language, byte as char).map(|_| byte as char),
        },
        _ => None,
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
            assert!(!text.is_empty(), "{key} {language}: no text");
            let in_code_page = |text: &str| text.chars().all(|c| code_page_byte(language, c).is_some());
            if key == CORRECTION {
                let (wrong, right) = text.split_once(ARROW).unwrap_or_else(|| panic!("{language} {text}: no arrow"));
                assert!(!wrong.is_empty() && wrong != right, "{language} {text}: nothing to correct");
                assert!(in_code_page(wrong) && in_code_page(right), "{language} {text}: has a letter its code page lacks");
            } else {
                assert!(in_code_page(text), "{key} {language}: {text} has a letter its code page lacks");
                assert!(seen.insert((key, language)), "{key} {language}: twice");
                assert!(lines.iter().any(|l| l.0 == key && l.1 == ENGLISH), "{key}: no English line");
            }
        }
        for key in KEYS {
            assert!(lines.iter().any(|l| l.0 == key && l.1 == ENGLISH), "{key}: not in text_localization.txt");
        }
        for &(key, language, text) in lines.iter().filter(|l| MENU_FONT_KEYS.contains(&l.0)) {
            let text = if key == "look_key" { text.replace('F', "") } else { text.to_string() };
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
        // The looks' names and their key: "redacted" (the port's name) the same everywhere.
        assert_eq!(Texts::for_language("pl").get("look_key"), b"prze\xb3\xb9cz klawiszem F1");
        assert_eq!(Texts::for_language("pl").get("improved_look"), b"redacted ulepszony");
        assert_eq!(Texts::for_language("en").get("no such key"), b"no such key");
    }

    #[test]
    fn corrections_in_their_language_only() {
        let polish = Texts::for_language("pl");
        assert_eq!(polish.correct(b"807=Od\xb3ona przed \x9crodkami truj\xb9cymi\n").as_deref(), Some(&b"807=Os\xb3ona przed \x9crodkami truj\xb9cymi\n"[..]));
        assert_eq!(polish.correct(b"  Trangtine! Trangtine?\n").as_deref(), Some(&b"  Trantigne! Trantigne?\n"[..]));
        assert_eq!(polish.correct(b"801=Os\xb3ona przed ogniem\n"), None);
        assert!(!polish.texts.contains_key(CORRECTION));
        assert_eq!(Texts::for_language("en").correct(b"807=Od\xb3ona przed\n"), None);
        assert!(Texts::for_language("xx").corrections.is_empty());
    }

    #[test]
    fn language_from_gog_info() {
        let info = "{\n \"gameId\": \"1207658744\",\n \"language\": \"Polish\",\n \"languages\": [\n  \"pl-PL\"\n ],\n}";
        assert_eq!(language_of(info).as_deref(), Some("pl"));
        assert_eq!(language_of("{\"languages\": [\"en-US\"]}").as_deref(), Some("en"));
        assert_eq!(language_of("{}"), None);
    }
}

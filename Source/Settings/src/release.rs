//! Which release of the game a folder holds (not a setting, but the game and the launcher both
//! tell it). GOG sells the game in six languages, one release each, all with the same
//! `gorky17.exe`; each install names its language in GOG's `goggame-1207658744.info` next to the
//! exe (`"languages": ["pl-PL"]`).

use std::path::Path;

/// GOG's file next to the exe that names the release's language.
pub const GOG_INFO: &str = "goggame-1207658744.info";

/// The language of the game in `folder` (two letters, lower case); None without GOG's file.
pub fn language(folder: &Path) -> Option<String> {
    language_of(&std::fs::read_to_string(folder.join(GOG_INFO)).ok()?)
}

/// The English name of a language the game is sold in, by its code (`pl`, `pl-PL`); the code
/// itself for any other.
pub fn language_name(code: &str) -> &str {
    match code.split('-').next().unwrap_or(code) {
        "en" => "English",
        "de" => "German",
        "es" => "Spanish",
        "fr" => "French",
        "pl" => "Polish",
        "ru" => "Russian",
        _ => code,
    }
}

/// The language of a goggame-*.info file: the two letters of its first `"languages"` entry, lower case.
fn language_of(info: &str) -> Option<String> {
    let after = &info[info.find("\"languages\"")?..];
    let after = &after[after.find('[')? + 1..];
    let code = &after[after.find('"')? + 1..];
    let code = &code[..code.find(['"', '-'])?];
    (code.len() == 2).then(|| code.to_ascii_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_language() {
        assert_eq!(language_of("{\"language\": \"Polish\", \"languages\": [\n \"pl-PL\"\n ]}").as_deref(), Some("pl"));
        assert_eq!(language_of("{\"languages\": [\"en-US\"]}").as_deref(), Some("en"));
        assert_eq!(language_of("{}"), None);
        assert_eq!(language(Path::new("/no such folder")), None);
        assert_eq!([language_name("pl"), language_name("en-US"), language_name("it")], ["Polish", "English", "it"]);
    }
}

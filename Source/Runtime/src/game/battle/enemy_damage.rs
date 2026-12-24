//! enemy_damage.rs: enemy attacks deal the damage of a balance table (`enemy_damage.txt`)
//! instead of their template's, so the enemies that hit too little for their stage of the game
//! keep up with the rest. `--enemy-damage FILE` reads another table (playtesting without a
//! build); `--no-stronger-weak-enemies` keeps every template's damage.
//!
//! **The original** (`Runtime/EnemyAI.md`, "Enemy attack damage"): an enemy's attack is a weapon whose
//! `.wpn` file includes its attack template (`wp_*.ss`) in its `init`; the template's
//! `max_damage` is the weapon's damage, which `weapon_init` binds by pointer. Two templates can
//! share a class and a name (the Nato's and the Specnaz's rifles), so the template's file name
//! is the one key that tells every attack apart.
//!
//! **The hook** (`replace` on `script_preprocess_file`): the game appends a file's lines to the
//! script text it compiles, an `#include` line replaced by that file's lines. When the file is a
//! template the table names, the line `max_damage = N;` is appended after them: the next
//! assignment in the same `init`, so the weapon gets N. Prints
//! `gorky17: enemy damage: wp_x.ss OLD -> N` (OLD the template's last `max_damage`).

use bridge::script::{script_preprocess_file, script_text};
use bridge::{Flow, GameStr};

/// The table, built in.
const FILE: &str = include_str!("../../../../../Data/enemy_damage.txt");

/// The highest damage a line may give.
const MOST: i32 = 999;

/// Attack templates and the damage each deals instead of its own.
pub struct Table {
    /// Lower-case template names and their damage.
    entries: Vec<(String, i32)>,
}

impl Table {
    /// The built-in table, or none with `original`, or the one in `file`; a file that can't be
    /// read stops the game, and each line that can't be read is reported and skipped.
    pub fn new(original: bool, file: Option<String>) -> Table {
        if original {
            return Table { entries: Vec::new() };
        }
        let (source, text) = match file {
            None => ("enemy_damage.txt".to_string(), FILE.to_string()),
            Some(path) => match std::fs::read_to_string(&path) {
                Ok(text) => (path, text),
                Err(e) => {
                    eprintln!("gorky17: fatal: --enemy-damage {path}: {e}");
                    std::process::exit(1);
                }
            },
        };
        let (entries, problems) = parse(&text);
        for problem in problems {
            eprintln!("gorky17: enemy damage: {source}: {problem}");
        }
        Table { entries }
    }

    /// The table's entry for the template named `name` (any case), if it names it: the name as
    /// the table writes it and the damage.
    fn entry(&self, name: &[u8]) -> Option<(&str, i32)> {
        self.entries.iter().find(|(n, _)| n.as_bytes().eq_ignore_ascii_case(name)).map(|(n, d)| (n.as_str(), *d))
    }
}

/// The table's lines: each a template name and a damage, then an optional note after `#`;
/// blank lines and lines starting with `#` are skipped. Returns the entries and a message for
/// each line that is not one (a later line for the same template is reported too).
fn parse(text: &str) -> (Vec<(String, i32)>, Vec<String>) {
    let mut entries: Vec<(String, i32)> = Vec::new();
    let mut problems = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let line = line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let mut words = line.split_whitespace();
        let (Some(name), Some(damage), None) = (words.next(), words.next(), words.next()) else {
            problems.push(format!("line {}: expected a template and a damage: {line}", i + 1));
            continue;
        };
        let name = name.to_ascii_lowercase();
        if !name.ends_with(".ss") && !name.ends_with(".s") {
            problems.push(format!("line {}: not a template file name (.ss or .s): {name}", i + 1));
        } else if let Some(damage) = damage.parse::<i32>().ok().filter(|d| (0..=MOST).contains(d)) {
            if entries.iter().any(|(n, _)| *n == name) {
                problems.push(format!("line {}: {name} is listed already", i + 1));
            } else {
                entries.push((name, damage));
            }
        } else {
            problems.push(format!("line {}: not a damage of 0-{MOST}: {damage}", i + 1));
        }
    }
    (entries, problems)
}

/// The file name in a script file's path (after the last `\` or `/`), without the spaces and
/// line ends around it.
fn base_name(path: &[u8]) -> &[u8] {
    let name = path.rsplit(|&b| b == b'\\' || b == b'/').next().unwrap_or(path);
    name.trim_ascii()
}

/// The last `max_damage = N` in a script's text, if any.
fn template_damage(text: &[u8]) -> Option<i32> {
    const KEY: &[u8] = b"max_damage";
    let at = text.windows(KEY.len()).rposition(|w| w == KEY)?;
    let rest = text[at + KEY.len()..].trim_ascii_start().strip_prefix(b"=")?.trim_ascii_start();
    let digits = rest.iter().take_while(|b| b.is_ascii_digit()).count();
    std::str::from_utf8(&rest[..digits]).ok()?.parse().ok()
}

/// Hook on `script_preprocess_file`: a template the table names gets its damage line after it.
pub fn preprocess(file: GameStr, found: u32) -> Flow {
    let table = &crate::state().enemy_damage;
    if table.entries.is_empty() {
        return Flow::RunOriginal;
    }
    // A game exception in the call below can jump over this frame (Tools/Recompiler/Design.md,
    // section 15), so nothing that needs dropping lives across it: the path is gone by then, and
    // the log names the template as the table does.
    let entry = table.entry(base_name(&file.to_bytes()));
    let (Some((name, damage)), Some(text)) = (entry, script_text()) else {
        return Flow::RunOriginal;
    };
    let start = text.len();
    script_preprocess_file::original(file, found);
    let old = text.to_bytes().get(start..).and_then(template_damage).map_or("?".into(), |d| d.to_string());
    if text.append(format!("\r\nmax_damage = {damage};\r\n").as_bytes()) {
        eprintln!("gorky17: enemy damage: {name} {old} -> {damage}");
    } else {
        eprintln!("gorky17: enemy damage: {name}: no room in the script text, kept {old}");
    }
    Flow::Done(())
}

#[cfg(test)]
mod tests {
    use super::{FILE, base_name, parse, template_damage};

    #[test]
    fn built_in_table_reads_whole() {
        let (entries, problems) = parse(FILE);
        assert_eq!(problems, Vec::<String>::new());
        assert_eq!(entries.len(), 22);
        assert!(entries.contains(&("wp_c_nato.ss".into(), 28)));
        assert!(entries.contains(&("wp_c_specnaz.ss".into(), 25)));
    }

    #[test]
    fn reports_bad_lines() {
        let (entries, problems) = parse("# note\n\nwp_a.ss 20 # x\nwp_b.ss\nwp_c.ss 2000\nwp_a.ss 30\nfoo 10\nWP_D.SS 0");
        assert_eq!(entries, vec![("wp_a.ss".to_string(), 20), ("wp_d.ss".to_string(), 0)]);
        assert_eq!(problems.len(), 4);
        assert!(problems[0].starts_with("line 4:"));
    }

    #[test]
    fn finds_names_and_damage() {
        assert_eq!(base_name(b"wp_needle.ss\r\n"), b"wp_needle.ss");
        assert_eq!(base_name(b"classes\\wp_needle.ss"), b"wp_needle.ss");
        assert_eq!(template_damage(b"  classType = 107;\r\n    max_damage = 10;\r\n    type = 6;"), Some(10));
        assert_eq!(template_damage(b"max_damage=30;\nmax_damage = 25;"), Some(25));
        assert_eq!(template_damage(b"type = 6;"), None);
    }
}

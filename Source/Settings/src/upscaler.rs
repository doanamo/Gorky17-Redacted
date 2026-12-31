//! What the runtime and the launcher both know of the neural upscaler (the section "Neural upscaler" of the
//! settings; the runtime's render/upscale_model/ does the work): its models, the kinds of pictures,
//! where the finished ones are kept, and the list of every picture there is to make.
//!
//! **The cache** is a folder (`folder`) with one for each kind. A picture's file is named after the
//! picture (its stem: a name, its size and a hash of its colours), the model (`Model::kept`) and the precision, so
//! whether a picture is done can be told from the names alone, and every model's lie side by side.
//!
//! **The list** (`listed`) of every picture there is to make comes with the port, as the game's files never change:
//! `Data/upscaler_assets.txt`, written by `Tools/Analysis/Scripts/UpscalerAssets.py`. It holds names, sizes and hashes, nothing of the pictures
//! themselves: those are read from the player's own game. It tells what is to be made and how much that is, not when: the game goes by
//! where the party is, the launcher makes them one after the other.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

/// A model to choose with `neural-upscaler-model`.
pub struct Model {
    /// The setting's value.
    pub name: &'static str,
    /// Its name in the launcher: how good and how fast it is.
    pub label: &'static str,
    /// Its name in the kept pictures' file names. It must not change: they would all be made again.
    pub kept: &'static str,
    /// Its file in `Data/Upscalers/` (Source/Build.sh, `UPSCALE_MODELS`).
    pub file: &'static str,
    /// Milliseconds for a tile of `TILE`² pixels on an M6: the GPU in half and in full precision.
    pub tile: [f64; 2],
}

pub const MODELS: [Model; 3] = [
    Model { name: "plksr", label: "PLKSR (High Quality)", kept: "nomos", file: "4xNomosWebPhoto_RealPLKSR.safetensors", tile: [302.0, 822.0] },
    Model { name: "nerve", label: "Nerve (Medium Quality)", kept: "nerve", file: "4x_NERVE_OTF_gan.safetensors", tile: [85.0, 283.0] },
    Model { name: "span", label: "Span (Low Quality)", kept: "span", file: "4xNomosUni_span_multijpg.safetensors", tile: [28.0, 78.0] },
];

/// The side of the tiles `Model::tile` is for.
pub const TILE: usize = 512;

pub fn model(name: &str) -> Option<&'static Model> {
    MODELS.iter().find(|m| m.name == name)
}

/// The kinds of pictures, each with a setting of its own.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Kind {
    /// A location's background.
    Backgrounds,
    /// A frame of a background's moving parts.
    AnimatedScenery,
    /// A 3D model's texture.
    Textures,
    Portraits,
    ItemIcons,
    /// A sprite of the panels, windows and buttons.
    Interface,
}

impl Kind {
    pub const ALL: [Kind; 6] = [Kind::Backgrounds, Kind::AnimatedScenery, Kind::Textures, Kind::Portraits, Kind::ItemIcons, Kind::Interface];

    /// The setting that turns it on.
    pub fn setting(self) -> &'static str {
        match self {
            Kind::Backgrounds => "neural-upscaled-backgrounds",
            Kind::AnimatedScenery => "neural-upscaled-animated-scenery",
            Kind::Textures => "neural-upscaled-textures",
            Kind::Portraits => "neural-upscaled-portraits",
            Kind::ItemIcons => "neural-upscaled-item-icons",
            Kind::Interface => "neural-upscaled-interface",
        }
    }

    /// Whether it is upscaled, `on` telling each setting's value: the moving parts only on an upscaled background.
    pub fn wanted(self, on: impl Fn(&str) -> bool) -> bool {
        on(self.setting()) && (self != Kind::AnimatedScenery || on(Kind::Backgrounds.setting()))
    }

    /// Its folder in the cache, and its name in the list.
    pub fn folder(self) -> String {
        format!("{self:?}")
    }
}

/// The cache in the `saves` folder.
pub fn folder(saves: &Path) -> PathBuf {
    saves.join("Cache")
}

/// The file in the `cache` of the picture `stem` made by `model` in `precision` (the settings' values).
pub fn file(cache: &Path, kind: Kind, stem: &str, model: &str, precision: &str) -> PathBuf {
    cache.join(kind.folder()).join(file_name(stem, model, precision))
}

fn file_name(stem: &str, name: &str, precision: &str) -> String {
    let kept = model(name).map_or(name, |m| m.kept);
    format!("{stem}-{kept}-{precision}.g17p")
}

/// Another kept picture of the same size and colours as the one for `file`, made the same way: only their names differ.
pub fn same(file: &Path) -> Option<PathBuf> {
    // NAME-WxH-KEY-MODEL-PRECISION.g17p
    let ending = |name: &str| name.rsplitn(5, '-').last().map(|own| name[own.len()..].to_string());
    let wanted = ending(file.file_name()?.to_str()?)?;
    let others = std::fs::read_dir(file.parent()?).ok()?.flatten().map(|f| f.path());
    others.into_iter().find(|f| f != file && f.file_name().and_then(|n| ending(n.to_str()?)).is_some_and(|e| e == wanted))
}

/// A picture of the game.
#[derive(Clone, PartialEq, Debug)]
pub struct Picture {
    pub kind: Kind,
    pub stem: String,
    /// The tiles it takes, how many of them are the same as one of a picture before it in the list, and their side.
    pub tiles: usize,
    pub repeated: usize,
    pub side: usize,
    /// The setting that has something drawn anew in its place (one of `REMADE`): with it on, this one isn't made.
    pub remade: Option<&'static str>,
    /// Where the game has it at all: the settings its colours depend on, `!` before one that is off, and the release's language (`language:pl`).
    only: Vec<&'static str>,
}

/// The settings that have pictures of the game drawn anew.
pub const REMADE: [&str; 5] = ["upscale-portraits", "detailed-item-icons", "detailed-enemy-pictures", "detailed-status-icons", "new-item-transfer"];

/// The setting that has what is the same as something made before taken from there: tiles (`Picture::repeated`) and whole maps (`same`).
pub const REUSE: &str = "neural-upscaler-reuse";

/// A line of the list: kind, stem, tiles, repeated, side, remade, only.
fn picture(line: &'static str) -> Option<Picture> {
    let mut fields = line.split('\t');
    let folder = fields.next()?;
    let kind = Kind::ALL.into_iter().find(|k| k.folder() == folder)?;
    let stem = fields.next()?.to_string();
    let mut number = || fields.next()?.parse::<usize>().ok();
    let (tiles, repeated, side) = (number()?, number()?, number()?);
    let (remade, only) = (fields.next()?, fields.next()?);
    Some(Picture { kind, stem, tiles, repeated, side, remade: REMADE.into_iter().find(|s| *s == remade), only: only.split_whitespace().collect() })
}

/// Every picture there is to make of the game in `language` (release.rs), `on` telling each setting's value.
pub fn listed(language: Option<&str>, on: impl Fn(&str) -> bool) -> impl Iterator<Item = &'static Picture> {
    static ALL: LazyLock<Vec<Picture>> = LazyLock::new(|| include_str!("../../../Data/upscaler_assets.txt").lines().filter_map(picture).collect());
    let holds = move |only: &&'static str| match (only.strip_prefix("language:"), only.strip_prefix('!')) {
        (Some(name), _) => language == Some(name),
        (_, Some(setting)) => !on(setting),
        _ => on(only),
    };
    ALL.iter().filter(move |p| p.only.iter().all(&holds))
}

fn speed_file(cache: &Path) -> PathBuf {
    cache.join("Speed.txt")
}

/// How long this computer's GPU takes against `Model::tile`, if a run that made pictures measured it (`write_speed`).
pub fn speed(cache: &Path) -> Option<f64> {
    std::fs::read_to_string(speed_file(cache)).ok()?.trim().parse().ok().filter(|s: &f64| s.is_finite() && *s > 0.0)
}

pub fn write_speed(cache: &Path, speed: f64) -> std::io::Result<()> {
    std::fs::create_dir_all(cache)?;
    std::fs::write(speed_file(cache), speed.to_string())
}

/// The settings the pictures' colours depend on (`Picture::only`).
pub const COLOURS: [&str; 3] = ["full-colour", "deblock-scenery", "smooth-mcfadden-shirt"];

/// How the pictures are made: the settings' values.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Way<'a> {
    pub model: &'a str,
    pub precision: &'a str,
}

/// How much of a kind of picture is made.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Count {
    pub done: usize,
    pub all: usize,
    /// The seconds the rest takes, as far as can be told before.
    pub left: f64,
}

/// Every kind's count (in `Kind::ALL`'s order), of the `list` by the files in the `cache`, `on` telling each setting's value (`Picture::remade`).
pub fn count<'a>(cache: &Path, list: impl Iterator<Item = &'a Picture>, way: Way, on: impl Fn(&str) -> bool) -> [Count; Kind::ALL.len()] {
    let there = Kind::ALL.map(|kind| {
        let files = std::fs::read_dir(cache.join(kind.folder())).into_iter().flatten().flatten();
        files.map(|f| f.file_name().to_string_lossy().into_owned()).collect::<HashSet<_>>()
    });
    let tile = model(way.model).map_or(0.0, |m| m.tile[(way.precision == "full") as usize]);
    let speed = speed(cache).unwrap_or(1.0);
    let reuse = on(REUSE);
    let mut counts = [Count::default(); Kind::ALL.len()];
    for p in list.filter(|p| !p.remade.is_some_and(&on)) {
        let kind = p.kind as usize;
        counts[kind].all += 1;
        if there[kind].contains(&file_name(&p.stem, way.model, way.precision)) {
            counts[kind].done += 1;
        } else {
            let tiles = if reuse { p.tiles - p.repeated.min(p.tiles) } else { p.tiles };
            counts[kind].left += tiles as f64 * tile * speed * (p.side * p.side) as f64 / (TILE * TILE) as f64 / 1e3;
        }
    }
    counts
}

/// The kept pictures' files in the `cache`, of every model and kind, and those a stopped run left half written.
fn kept(cache: &Path) -> impl Iterator<Item = std::fs::DirEntry> {
    let folders = std::fs::read_dir(cache).into_iter().flatten().flatten().map(|f| f.path());
    let files = folders.flat_map(|folder| std::fs::read_dir(folder).into_iter().flatten().flatten());
    files.filter(|f| f.path().extension().is_some_and(|e| e == "g17p" || e == "part"))
}

/// The bytes they take: all, and those made another `way` than now, which are of no use then.
pub fn size(cache: &Path, way: Way) -> (u64, u64) {
    let ending = file_name("", way.model, way.precision);
    kept(cache).fold((0, 0), |(all, unused), f| {
        let bytes = f.metadata().map_or(0, |m| m.len());
        let used = f.file_name().to_string_lossy().ends_with(&ending);
        (all + bytes, if used { unused } else { unused + bytes })
    })
}

/// Deletes them all.
pub fn delete(cache: &Path) -> Result<(), String> {
    for file in kept(cache).map(|f| f.path()) {
        std::fs::remove_file(&file).map_err(|e| format!("{}: {e}", file.display()))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_settings_name_the_models_and_kinds() {
        let crate::Kind::Choice(choices) = crate::kind("neural-upscaler-model") else { panic!("neural-upscaler-model is a choice") };
        assert_eq!(choices, MODELS.map(|m| m.name));
        assert_eq!(MODELS.map(|m| file_name("a", m.name, "half")), ["a-nomos-half.g17p", "a-nerve-half.g17p", "a-span-half.g17p"], "the kept pictures are found");
        assert!(Kind::ALL.iter().map(|k| k.setting()).chain(REMADE).chain([REUSE]).all(|s| crate::setting(s).is_some()));
        assert!(!Kind::AnimatedScenery.wanted(|s| s != "neural-upscaled-backgrounds"), "no moving parts on a background that isn't upscaled");
    }

    #[test]
    fn the_same_picture_is_found_under_another_name() {
        let cache = std::env::temp_dir().join(format!("upscaler-same-test-{}", std::process::id()));
        let of = |stem: &str, model| file(&cache, Kind::Backgrounds, stem, model, "half");
        let there = of("05__lab_lamare-960x720-8b6c", "span");
        std::fs::create_dir_all(there.parent().unwrap()).unwrap();
        std::fs::write(&there, b"1234").unwrap();
        let found = [("05__last-960x720-8b6c", "span"), ("05__last-960x720-8b6d", "span"), ("05__last-720x960-8b6c", "span"), ("05__last-960x720-8b6c", "nerve")].map(|(stem, model)| same(&of(stem, model)));
        std::fs::remove_dir_all(&cache).unwrap();
        assert_eq!(found, [Some(there), None, None, None]);
    }

    #[test]
    fn what_is_done_is_counted() {
        let cache = std::env::temp_dir().join(format!("upscaler-count-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&cache);
        let picture = |kind, stem: &str| Picture { kind, stem: stem.into(), tiles: 2, repeated: 1, side: TILE, remade: None, only: Vec::new() };
        let list = [picture(Kind::Backgrounds, "a"), picture(Kind::Backgrounds, "b"), picture(Kind::Portraits, "a"), Picture { remade: Some(REMADE[0]), ..picture(Kind::Portraits, "b") }];
        assert_eq!(speed(&cache), None);
        write_speed(&cache, 2.0).unwrap();
        let done = file(&cache, Kind::Backgrounds, "a", "span", "half");
        std::fs::create_dir_all(done.parent().unwrap()).unwrap();
        std::fs::write(&done, b"1234").unwrap();
        let way = Way { model: "span", precision: "half" };
        let counts = count(&cache, list.iter(), way, |s| s == REMADE[0]);
        let full_way = Way { precision: "full", ..way };
        let (full, bytes) = (count(&cache, list.iter(), full_way, |_| false), (size(&cache, way), size(&cache, full_way)));
        delete(&cache).unwrap();
        let reused = count(&cache, list.iter(), way, |s| s == REUSE);
        let after = size(&cache, way);
        std::fs::remove_dir_all(&cache).unwrap();
        assert_eq!((counts[0].done, counts[0].all, counts[3].done, counts[3].all), (1, 2, 0, 1));
        assert!((counts[0].left - 2.0 * 2.0 * MODELS[2].tile[0] / 1e3).abs() < 1e-9, "a picture of two tiles at half the speed");
        assert_eq!(reused[0].left, counts[0].left, "one tile of each of two pictures, as two of one");
        assert_eq!((full[0].done, full[3].all, bytes, after), (0, 2, ((4, 0), (4, 4)), (0, 0)));
    }

    #[test]
    fn the_list_is_read_whole() {
        let lines = include_str!("../../../Data/upscaler_assets.txt").lines();
        assert!(lines.clone().all(|line| picture(line).is_some_and(|p| (p.remade.is_some() == !line.split('\t').nth(5).unwrap().is_empty()) && p.side > 0)));
        let known = |only: &&str| only.starts_with("language:") || crate::setting(only.trim_start_matches('!')).is_some();
        assert!(lines.filter_map(picture).all(|p| p.only.iter().all(known)));
        let count = |language, full: bool| listed(language, |s| s != "full-colour" || full).filter(|p| p.kind == Kind::Backgrounds).count();
        assert!(count(Some("en"), true) > 0 && count(Some("en"), true) == count(None, false), "the same maps in other colours");
    }
}

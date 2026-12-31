//! What the runtime and the launcher both know of the neural upscaler (the section "Neural upscaler" of the
//! settings; the runtime's render/upscale_model/ does the work): its models, the kinds of pictures,
//! where the finished ones are kept, and the list of every picture there is to make.
//!
//! **The cache** is a folder (`folder`) with one for each kind. A picture's file is named after the
//! picture (its stem: a name, its size and a hash of its colours), the model and the precision, so
//! whether a picture is done can be told from the names alone, and every model's lie side by side.
//!
//! **The list** (`List`) is written there by a run of the game that goes through all its locations
//! (`--neural-upscaler-cache`), so the launcher can tell how much is done.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// A model to choose with `neural-upscaler-model`.
pub struct Model {
    /// The setting's value.
    pub name: &'static str,
    /// Its name in the launcher: how good and how fast it is.
    pub label: &'static str,
    /// Its file in `Data/Upscalers/` (Source/Build.sh, `UPSCALE_MODELS`).
    pub file: &'static str,
    /// Milliseconds for a tile of `TILE`² pixels on an M6: the GPU in half and in full precision.
    pub tile: [f64; 2],
}

pub const MODELS: [Model; 3] = [
    Model { name: "nomos", label: "Nomos (High Quality)", file: "4xNomosWebPhoto_RealPLKSR.safetensors", tile: [302.0, 822.0] },
    Model { name: "nerve", label: "Nerve (Medium Quality)", file: "4x_NERVE_OTF_gan.safetensors", tile: [85.0, 283.0] },
    Model { name: "span", label: "Span (Low Quality)", file: "4xNomosUni_span_multijpg.safetensors", tile: [28.0, 78.0] },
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

/// The cache's folder for the locations' own pictures, kept to be upscaled before the player gets there, and their files' extension.
pub const ORIGINALS: &str = "Originals";
pub const ORIGINAL: &str = "g17o";

/// The cache in the `saves` folder.
pub fn folder(saves: &Path) -> PathBuf {
    saves.join("Cache")
}

/// The file in the `cache` of the picture `stem` made by `model` in `precision` (the settings' values).
pub fn file(cache: &Path, kind: Kind, stem: &str, model: &str, precision: &str) -> PathBuf {
    cache.join(kind.folder()).join(file_name(stem, model, precision))
}

fn file_name(stem: &str, model: &str, precision: &str) -> String {
    format!("{stem}-{model}-{precision}.g17p")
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
    /// The location it is made in; empty for the pictures no location is needed for.
    pub location: String,
    pub stem: String,
    /// The tiles it takes, how many of them are the same as one of a picture before it in the list, and their side.
    pub tiles: usize,
    pub repeated: usize,
    pub side: usize,
    /// The setting that has something drawn anew in its place (one of `REMADE`): with it on, this one isn't made.
    pub remade: Option<&'static str>,
}

/// The settings that have pictures of the game drawn anew.
pub const REMADE: [&str; 5] = ["upscale-portraits", "detailed-item-icons", "detailed-enemy-pictures", "detailed-status-icons", "new-item-transfer"];

/// The setting that has what is the same as something made before taken from there: tiles (`Picture::repeated`) and whole maps (`same`).
pub const REUSE: &str = "neural-upscaler-reuse";

/// Every picture there is to make.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct List {
    /// What the pictures were made from (`made_from`): of anything else the list is out of date.
    pub of: String,
    /// How long this computer's GPU takes against `Model::tile`; 0: not measured.
    pub pace: f64,
    pub pictures: Vec<Picture>,
}

/// The settings the pictures' colours depend on.
pub const COLOURS: [&str; 3] = ["full-colour", "deblock-scenery", "smooth-mcfadden-shirt"];

/// What `List::of` says for the game in the folder `game`, `on` telling each setting's value: `COLOURS`, and the number of the way they are listed.
pub fn made_from(game: &Path, on: impl Fn(&str) -> bool) -> String {
    let game = std::fs::canonicalize(game).unwrap_or_else(|_| game.to_path_buf());
    let colours = COLOURS.map(|s| on(s).to_string()).join(" ");
    format!("10 {colours} {}", game.display())
}

impl List {
    fn path(cache: &Path) -> PathBuf {
        cache.join("Assets.txt")
    }

    /// The list in the `cache`; none before one was written.
    pub fn read(cache: &Path) -> Option<List> {
        let text = std::fs::read_to_string(List::path(cache)).ok()?;
        let mut lines = text.lines();
        let of = lines.next()?.to_string();
        let pace = lines.next()?.split(' ').next()?.parse().ok()?;
        let picture = |line: &str| {
            let mut fields = line.split('\t');
            let folder = fields.next()?;
            let kind = Kind::ALL.into_iter().find(|k| k.folder() == folder)?;
            let mut text = || fields.next().map(String::from);
            let (location, stem) = (text()?, text()?);
            let mut number = || text()?.parse::<usize>().ok();
            let (tiles, repeated, side, remade) = (number()?, number()?, number()?, text()?);
            Some(Picture { kind, location, stem, tiles, repeated, side, remade: REMADE.into_iter().find(|s| *s == remade) })
        };
        Some(List { of, pace, pictures: lines.map(picture).collect::<Option<_>>()? })
    }

    /// Writes it (a temporary file renamed over it, so it is read whole).
    pub fn write(&self, cache: &Path) -> std::io::Result<()> {
        let mut text = format!("{}\n{}\n", self.of, self.pace);
        for p in &self.pictures {
            text += &format!("{}\t{}\t{}\t{}\t{}\t{}\t{}\n", p.kind.folder(), p.location, p.stem, p.tiles, p.repeated, p.side, p.remade.unwrap_or_default());
        }
        std::fs::create_dir_all(cache)?;
        let temporary = cache.join("Assets.new");
        std::fs::write(&temporary, text)?;
        std::fs::rename(&temporary, List::path(cache))
    }
}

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

/// Every kind's count (in `Kind::ALL`'s order), by the files in the `cache`, `on` telling each setting's value (`Picture::remade`).
pub fn count(cache: &Path, list: &List, way: Way, on: impl Fn(&str) -> bool) -> [Count; Kind::ALL.len()] {
    let there = Kind::ALL.map(|kind| {
        let files = std::fs::read_dir(cache.join(kind.folder())).into_iter().flatten().flatten();
        files.map(|f| f.file_name().to_string_lossy().into_owned()).collect::<HashSet<_>>()
    });
    let tile = model(way.model).map_or(0.0, |m| m.tile[(way.precision == "full") as usize]);
    let pace = Some(list.pace).filter(|p| *p > 0.0).unwrap_or(1.0);
    let reuse = on(REUSE);
    let mut counts = [Count::default(); Kind::ALL.len()];
    for p in list.pictures.iter().filter(|p| !p.remade.is_some_and(&on)) {
        let kind = p.kind as usize;
        counts[kind].all += 1;
        if there[kind].contains(&file_name(&p.stem, way.model, way.precision)) {
            counts[kind].done += 1;
        } else {
            let tiles = if reuse { p.tiles - p.repeated.min(p.tiles) } else { p.tiles };
            counts[kind].left += tiles as f64 * tile * pace * (p.side * p.side) as f64 / (TILE * TILE) as f64 / 1e3;
        }
    }
    counts
}

/// The kept pictures' files in the `cache`, of every model and kind, the originals', and those a stopped run left half written.
fn kept(cache: &Path) -> impl Iterator<Item = std::fs::DirEntry> {
    let folders = std::fs::read_dir(cache).into_iter().flatten().flatten().map(|f| f.path());
    let files = folders.flat_map(|folder| std::fs::read_dir(folder).into_iter().flatten().flatten());
    files.filter(|f| f.path().extension().is_some_and(|e| e == "g17p" || e == ORIGINAL || e == "part"))
}

/// The bytes they take: all, and those made another `way` than now, which are of no use then.
pub fn size(cache: &Path, way: Way) -> (u64, u64) {
    let ending = file_name("", way.model, way.precision);
    kept(cache).fold((0, 0), |(all, unused), f| {
        let bytes = f.metadata().map_or(0, |m| m.len());
        let used = f.file_name().to_string_lossy().ends_with(&ending) || f.path().extension().is_some_and(|e| e == ORIGINAL);
        (all + bytes, if used { unused } else { unused + bytes })
    })
}

/// Deletes them all. The list stays: it is still right.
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
        let picture = |kind, stem: &str| Picture { kind, location: "01_port".into(), stem: stem.into(), tiles: 2, repeated: 1, side: TILE, remade: None };
        let list = List { of: "game".into(), pace: 2.0, pictures: vec![picture(Kind::Backgrounds, "a"), picture(Kind::Backgrounds, "b"), picture(Kind::Portraits, "a"), Picture { remade: Some(REMADE[0]), ..picture(Kind::Portraits, "b") }] };
        list.write(&cache).unwrap();
        assert_eq!(List::read(&cache), Some(list.clone()));
        let done = file(&cache, Kind::Backgrounds, "a", "span", "half");
        std::fs::create_dir_all(done.parent().unwrap()).unwrap();
        std::fs::write(&done, b"1234").unwrap();
        let way = Way { model: "span", precision: "half" };
        let counts = count(&cache, &list, way, |s| s == REMADE[0]);
        let full_way = Way { precision: "full", ..way };
        let (full, bytes) = (count(&cache, &list, full_way, |_| false), (size(&cache, way), size(&cache, full_way)));
        delete(&cache).unwrap();
        let reused = count(&cache, &list, way, |s| s == REUSE);
        let (after, list_after) = (size(&cache, way), List::read(&cache));
        std::fs::remove_dir_all(&cache).unwrap();
        assert_eq!((counts[0].done, counts[0].all, counts[3].done, counts[3].all), (1, 2, 0, 1));
        assert!((counts[0].left - 2.0 * 2.0 * MODELS[2].tile[0] / 1e3).abs() < 1e-9, "a picture of two tiles at half the speed");
        assert_eq!(reused[0].left, counts[0].left, "one tile of each of two pictures, as two of one");
        assert_eq!((full[0].done, full[3].all, bytes, after), (0, 2, ((4, 0), (4, 4)), (0, 0)));
        assert_eq!(list_after, Some(list), "the list stays");
    }
}

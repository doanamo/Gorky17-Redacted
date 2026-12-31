//! Every picture of the game the model makes finer: listed (`--neural-upscaler-cache list`) so that the launcher can
//! tell how many there are, or made and kept (`--neural-upscaler-cache fill`), so that none is left to be made while playing.
//!
//! A run of its own, without a window, does this on the main menu's first tick (`run`). The pictures must be the very ones the
//! game asks for later, to the last bit, or they wouldn't be found:
//! - **Locations:** each is loaded as the console's `level` does, all in one run, and gives its map and its animated scenery
//!   where its scripts put it (background_plane.rs, `model_sources`).
//! - **Textures:** the solid ones of the models' files (`gfx_3d\*.msh` name them), and the main menu's logo and letters
//!   (`menu_lettering`), decoded here from their `.3df`. The other textures are drawn blended and stay as they are.
//! - **Portraits and icons:** from the sprite sets in `icons\`, through the looks the window draws.
//!
//! What the port draws anew is listed with the setting that does so (`Picture::remade`), and not made while that is on.
//!
//! It writes only into the cache: its game's saves folder is `Run` in there. It tells how far it is on its output, a line
//! at a time: `listed N ALL` (locations), at last `done`.

use super::ahead::Counter;
use super::tiles::{Source, Tiles};
use super::{Kind, cache, finer, headroom, originals, settings};
use settings::archive::Archive;
use settings::upscaler::{List, Picture, TILE, made_from};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

/// What the files of textures, and of portraits and icons, are named.
pub const TEXTURE: &str = "texture";
pub const SMALL_PICTURE: &str = "picture";
/// The largest side of a texture made finer.
pub const LARGEST_TEXTURE: usize = 256;
/// At most this many pictures wait to be made: they lie in memory.
const WAITING: usize = 300;

/// What a run does.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Task {
    List,
    Fill,
    /// Only what would be made soon in each location, for the reader (soon.rs).
    Plan,
}

static TASK: OnceLock<Task> = OnceLock::new();

/// At the start: `--neural-upscaler-cache`'s value. False if it is none.
pub fn set_task(task: &str) -> bool {
    let task = match task {
        "list" => Task::List,
        "fill" => Task::Fill,
        "plan" => Task::Plan,
        _ => return false,
    };
    TASK.set(task).is_ok()
}

/// Whether this run only tells the plans.
pub fn tells_plans() -> bool {
    TASK.get() == Some(&Task::Plan)
}

/// Whether this is such a run.
pub fn runs() -> bool {
    TASK.get().is_some()
}

/// The files of the game's archive dat/`folder`/`name`.
pub fn archive(folder: &str, name: &str) -> Option<Archive> {
    let path = crate::game_files().join("dat").join(folder).join(name);
    Archive::open(&path).map_err(super::warn).ok()
}

/// A .3df's solid texture: its size and its colours (0xAARRGGBB). None for one with alpha, or one too large.
fn solid_texture(file: &[u8]) -> Option<((usize, usize), Vec<u32>)> {
    // Four lines of text: the kind, the format, the smallest and largest side, the sides' ratio.
    let mut rest = file;
    let mut line = || {
        let end = rest.iter().position(|&b| b == b'\n')?;
        let line = std::str::from_utf8(&rest[..end]).ok()?.trim();
        rest = &rest[end + 1..];
        Some(line)
    };
    let (_, format, sides, ratio) = (line()?, line()?, line()?, line()?);
    let largest: usize = sides.split(' ').next_back()?.parse().ok()?;
    let mut ratio = ratio.split(' ').rev().map(|n| n.parse::<usize>().ok().filter(|n| *n > 0));
    let (down, across) = (ratio.next()??, ratio.next()??);
    let (w, h) = (largest * across / across.max(down), largest * down / across.max(down));
    let palette: Vec<u32> = match format {
        // 256 entries: nothing, red, green, blue.
        "p8" => {
            let (entries, texels) = rest.split_at_checked(1024)?;
            rest = texels;
            entries.as_chunks::<4>().0.iter().map(|e| u32::from_be_bytes(*e) & !0xff00_0000).collect()
        }
        // The 3Dfx's compressed colours: a texel is a brightness of 16 (4 bits) and one of four of two colour differences (2 bits
        // each); the table: the brightnesses, then the differences' red, green and blue.
        "yiq" => {
            let (table, texels) = rest.split_at_checked(80)?;
            rest = texels;
            let n: Vec<i32> = table.as_chunks::<2>().0.iter().map(|v| i16::from_be_bytes(*v) as i32).collect();
            (0..256).map(|t| (0..3).fold(0, |v, c| v << 8 | (n[t >> 4] + n[16 + (t >> 2 & 3) * 3 + c] + n[28 + (t & 3) * 3 + c]).clamp(0, 255) as u32)).collect()
        }
        _ => return None,
    };
    if w == 0 || h == 0 || largest > LARGEST_TEXTURE {
        return None;
    }
    let mut texels: Vec<u32> = rest.get(..w * h)?.iter().map(|&t| 0xff00_0000 | palette[t as usize]).collect();
    if !crate::state().full_colour {
        texels.iter_mut().for_each(|t| *t = 0xff00_0000 | crate::render::renderer::widen565(crate::render::full_colour::narrow(*t)));
    }
    if !crate::state().original_shirt {
        crate::render::textures::shirt::smooth_whole(&mut texels, (w, h), crate::render::full_colour::narrow);
    }
    Some(((w, h), texels))
}

/// A file's name without its folders, in lower case.
fn base(name: &str) -> String {
    name.rsplit('\\').next().unwrap_or(name).to_ascii_lowercase()
}

/// The names of the textures the game has loaded, or will at their first drawing.
pub fn loaded_textures() -> HashSet<String> {
    (0..bridge::renderer::TEXTURE_SLOT_COUNT).filter_map(crate::render::text_edges::slot_name).map(|n| base(&n)).collect()
}

/// The names of the textures the models' files in `other` give, of the `wanted` ones.
fn model_textures(other: &mut Archive, wanted: impl Fn(&str) -> bool) -> HashSet<String> {
    let mut names = HashSet::new();
    for file in other.names().iter().filter(|n| n.ends_with(".msh") && wanted(n)) {
        let Ok(data) = other.read(file) else { continue };
        let text = data.to_ascii_lowercase();
        for end in text.windows(4).enumerate().filter(|(_, w)| w == b".3df").map(|(i, _)| i + 4) {
            let start = text[..end].iter().rposition(|b| !(0x20..0x7f).contains(b)).map_or(0, |i| i + 1);
            names.insert(base(&String::from_utf8_lossy(&text[start..end])));
        }
    }
    names
}

/// The names of every model's textures, and of `menu_lettering`.
pub fn all_textures() -> HashSet<String> {
    let of = |mut a: Archive| model_textures(&mut a, |_| true).into_iter().chain(menu_lettering(&a)).collect();
    archive("common", "other.dat").map(of).unwrap_or_default()
}

/// The main menu's logo.
const LOGO: &str = "gorky.3df";

/// The names of the main menu's logo and its font's textures, which are no model's: the letters and their glow (the selected
/// item's), each with the letters of the release's language in a second file, which only the plain ones have in English.
pub fn menu_lettering(other: &Archive) -> Vec<String> {
    let names: HashSet<String> = other.names().iter().map(|n| base(n)).collect();
    let language = settings::release::language(&crate::game_files()).unwrap_or_default();
    // The game's name for Spanish is its own.
    let ending = format!("_{}.3df", if language == "es" { "sp" } else { &language });
    let own: Vec<String> = names.iter().filter(|n| n.starts_with("3d_menu") && n.ends_with(&ending)).cloned().collect();
    let second = if own.is_empty() { vec!["3d_menu_1_1.3df".to_string()] } else { own };
    let all = [LOGO, "3d_menu_1.3df", "3d_menug_1.3df"].map(String::from).into_iter().chain(second);
    all.filter(|n| names.contains(n)).collect()
}

/// The textures of the models of these names.
pub fn textures_of_models(models: &HashSet<String>) -> Vec<(String, Source)> {
    let Some(mut other) = archive("common", "other.dat") else { return Vec::new() };
    let names = model_textures(&mut other, |file| models.contains(base(file).trim_end_matches(".msh")));
    textures(names)
}

/// What the finer picture of `source` is kept as.
pub fn stem(name: &str, source: &Source) -> String {
    let picture = cache::key(&source.picture);
    let key = source.part.as_ref().map_or(picture, |(at, _, colours)| cache::part_key(picture, *at, colours));
    cache::stem(name, source.asked(), key)
}

/// Those of the textures `names` that are a model's or `menu_lettering`, and made finer, with their names.
pub fn textures(names: HashSet<String>) -> Vec<(String, Source)> {
    static OF_MODELS: Mutex<Option<HashSet<String>>> = Mutex::new(None);
    if names.is_empty() || !super::on(Kind::Textures) && !runs() {
        return Vec::new();
    }
    let Some(mut other) = archive("common", "other.dat") else { return Vec::new() };
    let mut of_models = OF_MODELS.lock().unwrap_or_else(|e| e.into_inner());
    let of_models = of_models.get_or_insert_with(|| model_textures(&mut other, |_| true).into_iter().chain(menu_lettering(&other)).collect());
    let files: Vec<_> = other.names().into_iter().filter(|n| n.ends_with(".3df")).filter(|n| of_models.contains(&base(n)) && names.contains(&base(n))).collect();
    let source = |file: String| {
        let (size, texels) = solid_texture(&other.read(&file).ok()?)?;
        Some((base(&file), Source { picture: Arc::new(texels), size, part: None }))
    };
    let mut all: Vec<_> = files.into_iter().filter_map(source).collect();
    join_menu(&mut all);
    all
}

/// The main menu's textures: its background's first, then `menu_lettering`.
pub fn menu_textures() -> Vec<(String, Source)> {
    let lettering = archive("common", "other.dat").map(|a| menu_lettering(&a)).unwrap_or_default();
    let mut all = textures(MENU.map(String::from).into_iter().chain(lettering).collect());
    all.sort_by_key(|(name, _)| !MENU.contains(&name.as_str()));
    all
}

/// The textures of the main menu's background, as they lie on it: left and right, the upper two first. They are the quarters
/// of one painting.
pub const MENU: [&str; 4] = ["menu_b.3df", "menu_d.3df", "menu_a.3df", "menu_c.3df"];

/// Makes the menu's textures among `all` parts of their painting, so that they meet without a seam.
fn join_menu(all: &mut [(String, Source)]) {
    let Some(at) = MENU.map(|name| all.iter().position(|(n, _)| n == name)).into_iter().collect::<Option<Vec<_>>>() else { return };
    let (w, h) = all[at[0]].1.size;
    if at.iter().any(|&i| all[i].1.size != (w, h)) {
        return;
    }
    let row = |y: usize| {
        let of = &at[y / h * 2..][..2];
        of.iter().flat_map(|&i| all[i].1.picture[y % h * w..][..w].iter().copied()).collect::<Vec<_>>()
    };
    let whole = Arc::new((0..2 * h).flat_map(row).collect::<Vec<u32>>());
    for (quarter, &i) in at.iter().enumerate() {
        let corner = [(quarter % 2 * w) as i32, (quarter / 2 * h) as i32];
        let source = &mut all[i].1;
        *source = Source { part: Some((corner, (w, h), source.picture.clone())), picture: whole.clone(), size: (2 * w, 2 * h) };
    }
}

/// Common's sprite sets that are no part of the interface as the window draws it: the cursor, the fonts and the captions.
const NOT_INTERFACE: [&str; 3] = ["mouse.spr", "fonts.spr", "intro.spr"];
/// The set of the panel over a location.
const PANEL: &str = "game_box.spr";

/// The dialog that asks how many of a stack to give: drawn anew whole (count_dialog.rs).
const COUNT_DIALOG: &str = "giveman.spr";
/// The item list, and its panel among its frames: the window draws one made from it (item_list.rs), never the game's.
const ITEM_LIST: (&str, usize) = ("item_list.spr", 0);

/// The portraits, the items' icons and the interface's sprites, each with the setting that has it drawn anew (`Picture::remade`);
/// `panel`: only the panel's.
pub fn small_pictures(panel: bool) -> Vec<(Kind, Source, Option<&'static str>)> {
    if !runs() && ![Kind::Portraits, Kind::ItemIcons, Kind::Interface].into_iter().any(super::on) {
        return Vec::new();
    }
    let Some(mut sprites) = archive("common", "sprite.dat") else { return Vec::new() };
    let mut all = Vec::new();
    for file in sprites.names().iter().filter(|n| n.ends_with(".spr") && !NOT_INTERFACE.contains(&n.as_str())) {
        let Some(frames) = sprites.read(file).ok().and_then(|data| crate::platform::mac::cursor::file_frames(&data)) else { continue };
        let is_icon = file.starts_with("icons\\");
        if panel && file != PANEL {
            continue;
        }
        if !is_icon {
            let status_icons = crate::render::status_icons::frames_of(&frames);
            for (i, frame) in frames.iter().enumerate().filter(|(i, _)| (file.as_str(), *i) != ITEM_LIST) {
                let remade = if status_icons.contains(&i) { Some("detailed-status-icons") } else { (file == COUNT_DIALOG).then_some("new-item-transfer") };
                let (size, colours) = crate::render::pictures::whole_look(frame, Kind::Interface).finest_source();
                all.push((Kind::Interface, Source { picture: Arc::new(colours), size, part: None }, remade));
            }
            continue;
        }
        let enemys = crate::render::enemy_pictures::is_games(&frames).then_some("detailed-enemy-pictures");
        for (frame, remade) in crate::render::portraits::sources_of(&frames).into_iter().flatten() {
            let (size, colours) = crate::render::pictures::whole_look(frame, Kind::Portraits).finest_source();
            all.push((Kind::Portraits, Source { picture: Arc::new(colours), size, part: None }, enemys.or(remade)));
        }
        for (frame, remade) in crate::render::item_icons::sources_of(&frames).into_iter().flatten() {
            let (size, colours) = crate::render::pictures::whole_look(frame, Kind::ItemIcons).finest_source();
            all.push((Kind::ItemIcons, Source { picture: Arc::new(colours), size, part: None }, remade));
        }
    }
    all
}

/// The game's locations: the folders of its `dat`.
pub fn locations() -> Vec<String> {
    let folders = std::fs::read_dir(crate::game_files().join("dat")).into_iter().flatten().flatten();
    let is_one = |folder: &Path| folder.join("sprite.dat").is_file() && folder.join("other.dat").is_file();
    let mut names: Vec<_> = folders.filter(|f| is_one(&f.path())).map(|f| f.file_name().to_string_lossy().into_owned()).filter(|n| !n.eq_ignore_ascii_case("common")).collect();
    names.sort();
    names
}

/// A run being done.
struct Run {
    task: Task,
    cache: PathBuf,
    /// The list in the cache, if it is still right.
    known: Option<List>,
    pictures: Vec<Picture>,
    seen: HashSet<(Kind, String)>,
    /// The keys of the maps' tiles and their scenery's (`Tiles::keys`).
    tiles: HashSet<u64>,
    counter: Counter,
}

impl Run {
    /// Lists the picture, and has it made.
    fn add(&mut self, kind: Kind, location: &str, name: String, source: Source, set: u32, remade: Option<&'static str>) {
        let stem = stem(&name, &source);
        let tiles = Tiles::new(&source);
        if tiles.count() == 0 || source.asked().0 * source.asked().1 == 0 || !self.seen.insert((kind, stem.clone())) {
            return;
        }
        let on_a_map = matches!(kind, Kind::Backgrounds | Kind::AnimatedScenery);
        let keys = if on_a_map { tiles.keys(&source, cache::key(&source.picture)) } else { Vec::new() };
        let repeated = keys.into_iter().filter(|key| !self.tiles.insert(*key)).count();
        self.pictures.push(Picture { kind, location: location.into(), stem, tiles: tiles.count(), repeated, side: tiles.side, remade });
        if self.task == Task::Fill && !super::is_remade(remade) {
            finer::ask_to_keep(kind, name, source, set, Some(self.counter.one()), None);
            while self.counter.left() > WAITING {
                std::thread::sleep(Duration::from_millis(50));
            }
        }
    }

    /// Whether nothing of the location is left to do, by the list.
    fn is_done(&self, location: &str) -> bool {
        let Some(known) = &self.known else { return false };
        let made = |p: &Picture| !super::is_wanted(p) || settings().is_some_and(|s| s.kept(p.kind, &p.stem).exists());
        // The originals of what isn't made are kept for the game (from_launch.rs).
        let listed = self.task == Task::List && (location.is_empty() || originals::are_there(&self.cache, location));
        listed || known.pictures.iter().filter(|p| p.location == location).all(made)
    }

    fn save(&self, list: &List) {
        if let Err(e) = list.write(&self.cache) {
            super::warn(format!("{}: {e}", self.cache.display()));
        }
    }
}

/// Part of the hook on `main_menu_update`: does the run's task and ends the program. `load` loads a location.
pub fn run(load: impl Fn(&str)) {
    let Some(&task) = TASK.get() else { return };
    let started = Instant::now();
    let on = |setting: &str| crate::on(&format!("--{setting}"));
    let (cache, of) = (crate::upscaler_cache(), made_from(&crate::game_files(), on));
    let known = List::read(&cache).filter(|l| l.of == of);
    let mut pace = known.as_ref().map_or(0.0, |l| l.pace);
    headroom::set_free(true);
    if let Err(e) = measure(&mut pace) {
        super::warn(format!("the speed can't be measured: {e}"));
    }
    let mut run = Run { task, cache, known, pictures: Vec::new(), seen: HashSet::new(), tiles: HashSet::new(), counter: Counter::default() };
    if run.known.is_none() {
        // They were made from something else.
        let _ = std::fs::remove_dir_all(run.cache.join(settings::upscaler::ORIGINALS));
    }
    if let Some(known) = &mut run.known {
        known.pace = pace;
        run.save(run.known.as_ref().expect("just seen"));
    }
    let locations = locations();
    if !run.is_done("") {
        for (_, source) in textures(all_textures()) {
            run.add(Kind::Textures, "", TEXTURE.into(), source, 0, None);
        }
        for (kind, source, remade) in small_pictures(false) {
            run.add(kind, "", SMALL_PICTURE.into(), source, 0, remade);
        }
    }
    for (i, location) in locations.iter().enumerate() {
        println!("listed {i} {}", locations.len());
        if !run.is_done(location) {
            load(location);
            let pictures = crate::render::background_plane::model_sources();
            if !originals::are_there(&run.cache, location) {
                if let Err(e) = originals::write(&run.cache, location, &pictures) {
                    super::warn(format!("{}: {e}", run.cache.display()));
                }
            }
            for (kind, name, source, set) in pictures {
                run.add(kind, location, name, source, set, None);
            }
        }
    }
    println!("listed {} {}", locations.len(), locations.len());
    if run.known.is_none() {
        let pictures = std::mem::take(&mut run.pictures);
        run.save(&List { of, pace, pictures });
    }
    eprintln!("gorky17: finer pictures: {} pictures listed in {:.1} s, {} to make", run.seen.len(), started.elapsed().as_secs_f64(), run.counter.left());
    while run.counter.left() > 0 {
        std::thread::sleep(Duration::from_millis(50));
    }
    eprintln!("gorky17: finer pictures: done in {:.1} s", started.elapsed().as_secs_f64());
    println!("done");
    std::process::exit(0);
}

/// How long this computer's GPU takes for a tile against `settings::upscaler::Model::tile`, if it isn't known.
fn measure(pace: &mut f64) -> Result<(), String> {
    let Some(settings) = settings().filter(|_| *pace <= 0.0) else { return Ok(()) };
    let network = super::network(settings).ok_or("no model")?;
    let tile: Vec<u32> = (0..TILE * TILE).map(|i| (i as u32).wrapping_mul(0x9e37_79b9) & 0x3f_3f3f).collect();
    let mut engine = super::gpu::Gpu::new(&crate::platform::mac::display::metal()?.device, &network, settings.full)?;
    let mut took = Duration::ZERO;
    // The first runs while the GPU still raises its clock.
    for _ in 0..3 {
        let started = Instant::now();
        engine.begin(&tile, TILE)?;
        while !engine.finished() {
            engine.advance(headroom::slice())?;
        }
        took = started.elapsed();
    }
    *pace = took.as_secs_f64() * 1e3 / settings.model.known().tile[settings.full as usize];
    Ok(())
}

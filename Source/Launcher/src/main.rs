//! Gorky 17 Launcher: shows the port's settings (`Settings.ini`) grouped in tabs, in sections that
//! open and close, marks those the player changed with buttons that revert each or its whole
//! section, starts the game, and lists the battle replays to start one at a turn. It is drawn
//! with the game's own menu frames and logo (`skin.rs`) and plays its menu sounds (`sound.rs`),
//! read from the game's folder each time it opens; while that folder is not chosen or can't be
//! read, it asks for it first. It runs from the project's folders and expects the game already
//! built (`game.rs`). The settings, their defaults and what each accepts come from the shared
//! settings crate (Source/Settings), as the runtime reads them.

mod art;
mod game;
mod icon;
mod installer;
mod lettering;
mod replays;
mod saves;
mod skin;
mod sound;
mod upscaler;

use eframe::egui;
use settings::{Document, Kind, Setting};
use skin::{Look, Skin};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;

/// The tabs and the sections of Settings.ini each shows (Start picks settings of its own too).
const TABS: &[(&str, &[&str])] = &[
    ("Start", &["Launcher"]),
    ("Saves", &[]),
    ("Display", &["Display", "Widescreen"]),
    ("Graphics", &["Picture", "Textures", "Effects", "Models", "Shadows", "Lighting", "Motion"]),
    ("Upscaler", &["AI upscaler"]),
    ("Gameplay", &["Gameplay", "AI", "Difficulty", "Battle pace", "Fixes"]),
    ("Interface", &["General", "Battle", "Inventory", "Input", "Developer"]),
    ("Audio", &["Audio", "Soundtrack"]),
    ("Video", &["Video", "Enhanced video"]),
    ("Replays", &["Replays"]),
];

/// The headings of sections whose name in Settings.ini isn't the one the tab shows: a tab's
/// first section, named as the tab, is its General one.
const HEADINGS: &[(&str, &str)] = &[("Audio", "General"), ("Video", "General"), ("Enhanced video", "Enhanced"), ("Replays", "General")];

/// The folders the Start tab shows first, each checked (`game.rs`).
const FOLDERS: &[&str] = &["game-folder", "soundtrack-folder"];

/// The settings the Start tab shows after the window's full screen, in this order.
const START: &[&str] = &["skip-intro-videos", "start-look", "original-look", "keep-launcher-open", "launcher-sounds"];

/// The Upscaler tab's explanation for players.
const UPSCALER: &str = include_str!("upscaler.txt");

/// The Start tab's introduction for players.
const INTRO: &str = include_str!("intro.txt");

/// A replay picture's height in points until its row has been laid out (a blank one is as wide as
/// a widescreen picture, 764 x 480).
const PICTURE_HEIGHT: f32 = 120.0;

/// A save's picture's least height, in points: the screen as it was saved, large enough to
/// recognise the place.
const SAVE_PICTURE_HEIGHT: f32 = 150.0;

/// The project's logo, for the players' page (`--export-title`; the launcher itself shows the
/// game's): its text, the subtitle across its bottom right, and the height in pixels of its letters
/// and their glow when exported without one.
const TITLE: &str = "GOЯKY 17";
const SUBTITLE: &str = "REDACTED";
const EXPORT_HEIGHT: usize = 512;

/// The launcher's name on the Mac: the Dock, the menu bar and the app switcher.
const NAME: &str = "Gorky 17 Launcher";

/// Where `--first-start` keeps its settings, in the project's folder.
const FIRST_START: &str = "Build/LauncherFirstStart/Settings.ini";

/// The text sizes, in points: descriptions are body text, not egui's small text.
const BODY: f32 = 15.0;

fn main() -> eframe::Result {
    // `--export-title FILE [HEIGHT]` and `--export-icon FILE` write the title or the icon as a PNG
    // (for a web page or a store listing) and open no window.
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    if let [option, file, rest @ ..] = arguments.as_slice()
        && let Some(picture) = export_picture(option, rest.first())
    {
        let (width, height, rgba) = picture;
        if let Err(error) = lettering::write_png(std::path::Path::new(file), width, height, &rgba) {
            eprintln!("launcher: cannot write {file}: {error}");
            std::process::exit(1);
        }
        return Ok(());
    }
    // `--first-start` shows the launcher as a new player first sees it: no game folder chosen, every
    // setting at its default. It works on settings of its own, so the player's stay as they are.
    let first_start = arguments.iter().any(|a| a == "--first-start");
    // The program is the file Launcher: name it for macOS (settings::app_name), the process
    // before the window system starts, the Dock's once the application exists.
    #[cfg(target_os = "macos")]
    settings::app_name::set_process_name(NAME);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_title(format!("Gorky 17 Redacted Launcher v{}", settings::VERSION)).with_icon(icon::icon()).with_inner_size([800.0, 860.0]).with_min_inner_size([720.0, 560.0]),
        ..Default::default()
    };
    eframe::run_native(NAME, options, Box::new(|cc| {
        #[cfg(target_os = "macos")]
        settings::app_name::set_display_name(NAME);
        Ok(Box::new(Launcher::new(&cc.egui_ctx, first_start)))
    }))
}

/// The picture `option` asks to export (none when it is no export option), as straight-alpha
/// RGBA: the title with its letters and their glow `height` pixels high (`EXPORT_HEIGHT` unless
/// given) or the icon.
fn export_picture(option: &str, height: Option<&String>) -> Option<(usize, usize, Vec<u8>)> {
    match option {
        "--export-title" => {
            let height = height.and_then(|height| height.parse().ok()).filter(|&height| height > 0).unwrap_or(EXPORT_HEIGHT);
            let (width, height, mut rgba) = lettering::text_picture(TITLE, Some(SUBTITLE), height);
            lettering::unpremultiply(&mut rgba);
            Some((width, height, rgba))
        }
        "--export-icon" => {
            let icon = icon::icon();
            Some((icon.width as usize, icon.height as usize, icon.rgba))
        }
        _ => None,
    }
}

struct Launcher {
    root: PathBuf,
    /// The settings file of a `--first-start`, which the game is then started with.
    trial: Option<PathBuf>,
    program: PathBuf,
    document: Document,
    entries: Vec<&'static Setting>,
    /// What is typed into each text field, while it differs from the setting (being typed).
    typing: HashMap<&'static str, String>,
    tab: usize,
    /// The sections opened in the settings tabs: each starts closed.
    open_sections: HashSet<&'static str>,
    fullscreen: bool,
    /// The last error or note, shown above the Play button.
    status: Option<(String, bool)>,
    replays: Vec<replays::Replay>,
    saves: Vec<saves::Save>,
    /// The save whose Delete was clicked, asking to confirm.
    deleting: Option<String>,
    /// Delete all was clicked in the Replays tab, asking to confirm.
    deleting_replays: bool,
    /// Each replay's picture (by folder) and the turn picked to start at.
    pictures: HashMap<PathBuf, Option<egui::TextureHandle>>,
    picked_turns: HashMap<PathBuf, usize>,
    /// Each replay's or save's row height as last laid out (by its picture's path or folder),
    /// which its picture is scaled to.
    row_heights: HashMap<PathBuf, f32>,
    ctx: egui::Context,
    /// The look, from the game's files; none while the game's folder must be asked for.
    skin: Option<Rc<Skin>>,
    /// Why the look can't be read from the game folder now set.
    skin_error: Option<String>,
    /// The menu sounds, from the game's files; none while they can't be read.
    sounds: Option<sound::Sounds>,
    /// The game's effects volume, 0 to 1 (0 with its sounds off), which they play at.
    volume: f32,
    /// The button, tab or the like the mouse was last on.
    pointed: Option<egui::Id>,
    /// The game was started in this pass: it has a sound of its own.
    started: bool,
    /// What is typed as the game's folder on the screen that asks for it, and what is wrong with it.
    asked_folder: String,
    asked_error: Option<String>,
    /// The extraction from GOG's installer while it runs (installer.rs).
    extracting: Option<installer::Extraction>,
    /// The AI upscaler's cache and the run that fills it (upscaler.rs).
    upscaler: upscaler::Upscaler,
    /// Delete cache was clicked in the Upscaler tab, asking to confirm.
    deleting_cache: bool,
}

impl Launcher {
    fn new(ctx: &egui::Context, first_start: bool) -> Launcher {
        let root = game::root();
        // The player's file, as the game reads it (Source/Settings); written from the settings'
        // definitions at once, so it lists every setting even before the first change.
        let trial = first_start.then(|| root.join(FIRST_START));
        let document = match &trial {
            // Begun anew each time: a missing file gives the defaults.
            Some(file) => {
                let _ = std::fs::remove_file(file);
                Document::open(file, file)
            }
            None => Document::open(&root.join("Saves/Settings.ini"), &root.join("Settings.ini")),
        };
        let status = document.save().err().map(|e| (format!("Saving {}: {e}", document.path().display()), true));
        ctx.set_visuals(skin::visuals());
        ctx.global_style_mut(|style| {
            use egui::{FontId, TextStyle};
            style.text_styles.insert(TextStyle::Body, FontId::proportional(BODY));
            style.text_styles.insert(TextStyle::Button, FontId::proportional(BODY));
            style.text_styles.insert(TextStyle::Monospace, FontId::monospace(BODY - 1.0));
            style.text_styles.insert(TextStyle::Small, FontId::proportional(BODY - 2.0));
            style.text_styles.insert(TextStyle::Heading, FontId::proportional(22.0));
            // As high as a text field, so what stands beside one is level with it.
            style.spacing.interact_size.y = 25.0;
        });
        let asked_folder = document.get("game-folder");
        let mut launcher = Launcher {
            trial,
            program: game::program(),
            fullscreen: game::fullscreen(&root),
            volume: game::effects_volume(&root),
            replays: replays::list(&root.join("Replays")),
            saves: saves::list(&root.join("Saves")),
            deleting: None,
            deleting_replays: false,
            upscaler: upscaler::Upscaler::new(&root),
            deleting_cache: false,
            root,
            document,
            entries: settings::SETTINGS.iter().filter(|e| cfg!(target_os = "macos") || !settings::MAC_ONLY.contains(&e.name)).collect(),
            typing: HashMap::new(),
            tab: 0,
            open_sections: HashSet::new(),
            status,
            pictures: HashMap::new(),
            picked_turns: HashMap::new(),
            row_heights: HashMap::new(),
            extracting: None,
            ctx: ctx.clone(),
            skin: None,
            skin_error: None,
            sounds: None,
            pointed: None,
            started: false,
            asked_folder,
            asked_error: None,
        };
        // A folder chosen before that holds the game no more (moved, or its disk is away): say so.
        // With none chosen yet there is nothing wrong.
        launcher.skin_error = launcher.load_skin(&launcher.asked_folder.clone()).err();
        if !launcher.asked_folder.is_empty() {
            launcher.asked_error = launcher.skin_error.clone();
        }
        launcher
    }

    /// Reads the look and the sounds from the game in `folder` (a setting's value). A look that can't
    /// be read leaves both as they are; without its sounds the launcher is silent.
    fn load_skin(&mut self, folder: &str) -> Result<(), String> {
        let folder = game::folder(&self.root, folder);
        game::check_game(&folder)?;
        self.skin = Some(Rc::new(Skin::load(&self.ctx, &folder)?));
        self.sounds = sound::Sounds::load(&folder).inspect_err(|e| eprintln!("launcher: sound: {e}")).ok();
        Ok(())
    }

    /// Whether the game folder holds the game, its pictures readable. Ok: a note for the player;
    /// Err: what is wrong.
    fn check_game(&self) -> Result<String, String> {
        let note = game::check_game(&self.game_folder())?;
        self.skin_error.clone().map_or(Ok(note), Err)
    }

    fn game_folder(&self) -> PathBuf {
        game::folder(&self.root, &self.document.get("game-folder"))
    }

    fn soundtrack_folder(&self) -> PathBuf {
        game::folder(&self.root, &self.document.get("soundtrack-folder"))
    }

    fn set(&mut self, name: &str, value: &str) {
        self.document.set(name, value);
        self.typing.remove(name);
        self.save();
        if name == "game-folder" {
            self.skin_error = self.load_skin(value).err();
        }
    }

    fn save(&mut self) {
        self.status = self.document.save().err().map(|e| (format!("Saving {}: {e}", self.document.path().display()), true));
    }

    /// Whether the player changed `entry`, even to its default's value, and hasn't reverted it.
    /// Never for the folders: a chosen folder is no change to revert (their default is none), so
    /// they have no Revert and Revert all keeps them.
    fn modified(&self, entry: &Setting) -> bool {
        !matches!(entry.kind, Kind::Folder) && self.document.is_changed(entry.name)
    }

    /// Back to its default: `name` follows it again.
    fn revert(&mut self, name: &str) {
        self.document.revert(name);
        self.typing.remove(name);
        self.save();
    }

    /// Back to the defaults: `section`'s settings, or with none every one.
    fn reset(&mut self, section: Option<&str>) {
        let names: Vec<_> = self.entries.iter().filter(|e| section.is_none_or(|s| s == e.section) && self.modified(e)).map(|e| e.name).collect();
        for name in names {
            self.revert(name);
        }
    }

    /// Every improvement off and the values of the original game: as no settings file, but the
    /// folders and the launcher's own settings kept. A setting that has its value already is left
    /// alone, so it isn't marked as changed.
    fn original_game(&mut self) {
        let values: Vec<_> = self
            .entries
            .iter()
            .filter(|e| !matches!(e.kind, Kind::Folder) && !settings::LAUNCHER_ONLY.contains(&e.name))
            .map(|e| {
                let original = settings::ORIGINAL_VALUES.iter().find(|o| o.0 == e.name).map(|o| o.1);
                (e.name, if settings::is_switch(e.default) { "false" } else { original.unwrap_or(e.default) })
            })
            .collect();
        for (name, value) in values {
            if self.document.get(name) != value {
                self.set(name, value);
            }
        }
    }

    /// Starts the game with `options` (none: its main menu).
    fn play(&mut self, ctx: &egui::Context, options: &[&str]) {
        if let Err(e) = self.check_game() {
            self.status = Some((e, true));
            return;
        }
        let trial = self.trial.as_ref().map(|file| file.to_string_lossy().into_owned());
        let mut options = options.to_vec();
        if let Some(file) = &trial {
            options.extend(["--settings", file.as_str()]);
        }
        match game::start(&self.program, &self.root, self.fullscreen, &options) {
            Ok(()) => {
                self.started = true;
                // The computer is the game's now; what is made is kept.
                self.upscaler.stop();
                if self.document.get("keep-launcher-open") == "true" {
                    self.status = Some(("The game started.".into(), false));
                } else {
                    // Gone at once: closing waits for the sound to end (on_exit).
                    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
            Err(e) => self.status = Some((e, true)),
        }
    }

    /// Starts the game straight in the save `name`.
    fn load(&mut self, ctx: &egui::Context, name: &str) {
        self.play(ctx, &["--skip-intro-videos", "--load", name]);
    }

    /// Plays the game's menu sound for what the player just did.
    fn play_sound(&mut self) {
        let cue = sound::cue(&self.ctx, &mut self.pointed);
        let cue = if std::mem::take(&mut self.started) { Some(sound::Cue::Start) } else { cue };
        if let (Some(cue), Some(sounds)) = (cue, &self.sounds)
            && self.document.get("launcher-sounds") == "true"
        {
            sounds.play(cue, self.volume);
        }
    }

    /// Reads the saves again: the game may have written some since. The picture of one written
    /// anew is read again too, and a deletion not confirmed yet is dropped (its slot may hold
    /// another save now).
    fn refresh_saves(&mut self) {
        let saves = saves::list(&self.root.join("Saves"));
        for old in &self.saves {
            if !saves.iter().any(|new| new.file() == old.file() && new.written == old.written) {
                self.pictures.remove(old.file());
            }
        }
        self.saves = saves;
        self.deleting = None;
    }

    /// Asks for the game's folder, before anything else: without it there is no game to start and
    /// nothing to draw the launcher with. A folder that holds the game opens the launcher.
    fn ask_ui(&mut self, ui: &mut egui::Ui) {
        let mut chosen = None;
        egui::CentralPanel::default_margins().show(ui, |ui| {
            let side = ((ui.available_width() - 640.0) / 2.0).max(12.0);
            let room = egui::Rect::from_min_max(ui.max_rect().min + egui::vec2(side, ui.max_rect().height() * 0.25), ui.max_rect().max - egui::vec2(side, 0.0));
            let ui = &mut ui.new_child(egui::UiBuilder::new().max_rect(room));
            ui.heading("Choose the Gorky 17 folder");
            ui.separator();
            ui.label("The launcher needs your copy of the game: the folder with gorky17.exe. It is remembered, and can be changed later in the Start tab.");
            ui.add_space(12.0);
            let extracting = self.extracting.is_some();
            // Without the game's frames, buttons and fields get plain ones.
            let light = |stroke: &mut egui::Stroke| *stroke = egui::Stroke::new(1.0, skin::TAN.gamma_multiply(0.5));
            let widgets = &mut ui.visuals_mut().widgets;
            light(&mut widgets.inactive.bg_stroke);
            light(&mut widgets.hovered.bg_stroke);
            light(&mut widgets.active.bg_stroke);
            ui.add_enabled_ui(!extracting, |ui| {
                ui.horizontal(|ui| {
                    let edit = ui.add(egui::TextEdit::singleline(&mut self.asked_folder).desired_width(320.0).hint_text("The game's folder").align(egui::Align2::LEFT_CENTER));
                    let entered = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if ui.button("Browse…").on_hover_text("Choose the folder").clicked() {
                        chosen = pick_folder(&self.root, &self.asked_folder);
                    }
                    if ui.add_enabled(!self.asked_folder.trim().is_empty(), egui::Button::new("Continue")).clicked() || entered {
                        chosen = Some(self.asked_folder.trim().to_string());
                    }
                });
                ui.add_space(8.0);
                if ui.button("Extract from GOG installer…").on_hover_text(self.extract_hint(&self.asked_folder)).clicked() {
                    self.extract(&self.asked_folder.clone());
                }
            });
            ui.add_space(12.0);
            self.installer_ui(ui, None);
            if let Some(error) = &self.asked_error {
                ui.colored_label(ui.visuals().error_fg_color, error);
            }
            if let Some((text, error)) = &self.status {
                ui.colored_label(if *error { ui.visuals().error_fg_color } else { ui.visuals().weak_text_color() }, text);
            }
        });
        if let Some(folder) = chosen {
            // Remembered only once it holds the game.
            self.asked_error = self.load_skin(&folder).err();
            if self.asked_error.is_none() {
                self.set("game-folder", &folder);
            }
            self.asked_folder = folder;
        }
    }

    /// The extract button's hint, `chosen` being the game folder chosen (empty: none).
    fn extract_hint(&self, chosen: &str) -> String {
        format!("Have GOG's Windows installer (setup_gorky_17_….exe and its -1.bin)? Extracts the game from it into {}, without running it. Needs innoextract.", installer::folder(&self.root, chosen).display())
    }

    /// One setting: its input, its name (marked when it is changed, with a button that
    /// reverts it) and its comment.
    fn setting_ui(&mut self, ui: &mut egui::Ui, skin: &Skin, entry: &Setting) {
        let value = self.document.get(entry.name);
        let modified = self.modified(entry);
        let (extract_here, extracting) = (entry.name == "game-folder", self.extracting.is_some());
        let mut extract = false;
        let kind = settings::kind(entry.name);
        let mut new_value: Option<String> = None;
        let mut revert = false;
        let (root, extract_hint) = (self.root.clone(), self.extract_hint(&self.document.get("game-folder")));
        ui.horizontal(|ui| {
            let mut label = egui::RichText::new(entry.label()).strong();
            if modified {
                label = label.color(ui.visuals().warn_fg_color);
            }
            match kind {
                Kind::Switch => {
                    let mut on = value == "true";
                    if skin.checkbox(ui, &mut on, label).changed() {
                        new_value = Some(on.to_string());
                    }
                }
                Kind::Choice(choices) => {
                    ui.label(label);
                    skin.framed(ui, Look::Field, skin::FIELD, |ui| {
                        let picker = egui::ComboBox::from_id_salt(entry.name).selected_text(&value).show_ui(ui, |ui| {
                            for &choice in choices {
                                if ui.selectable_label(value == choice, choice).clicked() && value != choice {
                                    new_value = Some(choice.into());
                                }
                            }
                        });
                        picker.response
                    });
                }
                Kind::Integer { .. } | Kind::Number { .. } | Kind::Folder | Kind::Text { .. } => {
                    ui.label(label);
                    let text = self.typing.entry(entry.name).or_insert_with(|| value.clone());
                    let width = if matches!(kind, Kind::Folder | Kind::Text { .. }) { 220.0 } else { 70.0 };
                    let valid = kind.accepts(text.trim());
                    let mut edit = egui::TextEdit::singleline(text).desired_width(width).frame(egui::Frame::new().inner_margin(egui::Margin::symmetric(8, 3))).align(egui::Align2::LEFT_CENTER);
                    if !valid {
                        edit = edit.text_color(ui.visuals().error_fg_color);
                    }
                    if skin.framed(ui, Look::Field, skin::FIELD, |ui| ui.add(edit)).changed() && kind.accepts(text.trim()) {
                        new_value = Some(text.trim().to_string());
                    }
                    if matches!(kind, Kind::Folder) && skin.button(ui, "Browse…").on_hover_text("Choose the folder").clicked() {
                        new_value = pick_folder(&root, &value);
                    }
                    if extract_here {
                        extract = skin.enabled_button(ui, !extracting, "Extract from GOG installer…").on_hover_text(extract_hint).clicked();
                    }
                    if let Kind::Text { presets, .. } = kind {
                        skin.framed(ui, Look::Field, skin::FIELD, |ui| {
                            let picker = egui::ComboBox::from_id_salt(entry.name).selected_text("").width(24.0).show_ui(ui, |ui| {
                                for &preset in presets {
                                    if ui.selectable_label(value == preset, preset).clicked() {
                                        new_value = Some(preset.into());
                                    }
                                }
                            });
                            picker.response
                        });
                    }
                    if !valid {
                        ui.colored_label(ui.visuals().error_fg_color, range_hint(kind));
                    }
                }
            }
            if modified {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    revert = skin.button(ui, "Revert").on_hover_text(format!("Back to the default: {}", entry.default)).clicked();
                    ui.label(egui::RichText::new(format!("default: {}", entry.default)).weak());
                });
            }
        });
        ui.label(egui::RichText::new(entry.description).weak());
        ui.add_space(8.0);
        if extract {
            self.extract(&value);
        }
        if revert {
            self.revert(entry.name);
        } else if let Some(v) = new_value {
            let typed_now = self.typing.get(entry.name).cloned();
            self.set(entry.name, &v);
            // Keep what is being typed (it may say 1.50 for 1.5) unless a button changed it.
            if let Some(t) = typed_now.filter(|t| t.trim() == v) {
                self.typing.insert(entry.name, t);
            }
        }
    }

    /// The window's full screen (kept in Registry.ini, not a setting): on the Start and Display tabs.
    fn fullscreen_ui(&mut self, ui: &mut egui::Ui, skin: &Skin) {
        skin.checkbox(ui, &mut self.fullscreen, egui::RichText::new("Full screen").strong());
        ui.label(egui::RichText::new("Starts the game in full screen. Ctrl+Cmd+F or the window's green button switch it while playing.").weak());
        ui.add_space(8.0);
    }

    /// The settings of `sections`, each section under a heading that opens and closes it and
    /// reverts its changes.
    fn settings_ui(&mut self, ui: &mut egui::Ui, skin: &Skin, sections: &[&'static str]) {
        for &section in sections {
            let entries: Vec<&'static Setting> = self.entries.iter().filter(|e| e.section == section).copied().collect();
            if entries.is_empty() {
                continue;
            }
            ui.add_space(4.0);
            let heading = HEADINGS.iter().find(|h| h.0 == section).map_or(section, |h| h.1);
            let changed = entries.iter().filter(|e| self.modified(e)).count();
            let open = self.open_sections.contains(section);
            let (toggle, revert) = skin.section(ui, heading, open, changed);
            if revert {
                self.reset(Some(section));
            }
            if toggle && !self.open_sections.remove(section) {
                self.open_sections.insert(section);
            }
            if !open {
                continue;
            }
            if section == "Display" {
                self.fullscreen_ui(ui, skin);
            }
            for entry in &entries {
                self.setting_ui(ui, skin, entry);
            }
        }
    }

    fn start_ui(&mut self, ui: &mut egui::Ui, skin: &Skin) {
        ui.label(egui::RichText::new(INTRO.trim()).italics());
        ui.add_space(8.0);
        ui.heading("Game Files");
        skin.separator(ui);
        let folders: Vec<&'static Setting> = self.entries.iter().filter(|e| FOLDERS.contains(&e.name)).copied().collect();
        for entry in &folders {
            self.setting_ui(ui, skin, entry);
            let check = match entry.name {
                "game-folder" => self.check_game(),
                _ if self.document.get("high-quality-soundtrack") != "true" => Ok("High quality soundtrack is off (Audio tab): the game plays its own music.".into()),
                _ => game::check_soundtrack(&self.soundtrack_folder()),
            };
            match check {
                Ok(note) => ui.colored_label(egui::Color32::from_rgb(120, 200, 120), note),
                Err(e) => ui.colored_label(ui.visuals().error_fg_color, e),
            };
            if entry.name == "game-folder" {
                self.installer_ui(ui, Some(skin));
            }
            ui.add_space(8.0);
        }
        ui.heading("All settings");
        skin.separator(ui);
        let changed = self.entries.iter().filter(|e| self.modified(e)).count();
        ui.label(match changed {
            0 => "Every setting is at its default: all of the port's improvements.".to_string(),
            1 => "1 setting is changed (marked in its tab).".to_string(),
            n => format!("{n} settings are changed (marked in their tabs)."),
        });
        ui.horizontal(|ui| {
            if skin.enabled_button(ui, changed > 0, "Revert all to defaults").clicked() {
                self.reset(None);
            }
            if skin.button(ui, "Original game").on_hover_text("Turn every improvement off: the game as it was released").clicked() {
                self.original_game();
            }
        });
        ui.add_space(8.0);
        ui.heading("Startup");
        skin.separator(ui);
        self.fullscreen_ui(ui, skin);
        self.named_ui(ui, skin, START);
    }

    /// Extracting the game from GOG's installer (the button beside the game folder's Browse…):
    /// asks for the installer, extracts it into the `chosen` folder (empty: the project's `Game/`)
    /// and on success makes that the game folder.
    fn extract(&mut self, chosen: &str) {
        let target = match installer::target(&self.root, chosen) {
            Ok(target) => target,
            Err(e) => return self.status = Some((e, true)),
        };
        let Some(setup) = rfd::FileDialog::new().set_title("Choose GOG's installer (setup_gorky_17_….exe)").add_filter("GOG installer", &["exe"]).pick_file() else { return };
        self.extracting = Some(installer::Extraction::start(setup, target));
        self.status = None;
        self.asked_error = None;
    }

    /// Follows a running extraction, whatever tab is shown; once it is done, its folder becomes the
    /// game folder.
    fn poll_extraction(&mut self, ctx: &egui::Context) {
        let Some(extraction) = &mut self.extracting else { return };
        let Some(result) = extraction.poll() else {
            // innoextract tells how far it is about ten times a second.
            return ctx.request_repaint_after(std::time::Duration::from_millis(100));
        };
        let folder = std::mem::take(&mut extraction.target);
        self.extracting = None;
        if result.is_ok() {
            self.set("game-folder", &relative(&self.root, &folder));
        }
        self.status = Some(match result {
            Ok(note) => (note, false),
            Err(e) => (e, true),
        });
    }

    /// How far a running extraction is.
    fn installer_ui(&self, ui: &mut egui::Ui, skin: Option<&Skin>) {
        if let Some(extraction) = &self.extracting {
            ui.label("Extracting the game from the installer…");
            skin::progress_bar(ui, skin, extraction.progress);
        }
    }

    /// The settings `names`, in this order.
    fn named_ui(&mut self, ui: &mut egui::Ui, skin: &Skin, names: &[&str]) {
        let entries: Vec<&'static Setting> = names.iter().filter_map(|name| self.entries.iter().find(|e| e.name == *name).copied()).collect();
        for entry in entries {
            self.setting_ui(ui, skin, entry);
        }
    }

    /// Starts a hidden run of the game that lists or makes the AI upscaler's pictures.
    fn start_upscaler(&mut self, task: upscaler::Task) {
        let started = self.check_game().and_then(|_| self.upscaler.start(task, &self.program, &self.root, self.trial.as_deref()));
        self.status = started.err().map(|e| (e, true));
    }

    /// Follows that run, whatever tab is shown.
    fn poll_upscaler(&mut self, ctx: &egui::Context) {
        if let Some((task, result)) = self.upscaler.poll() {
            self.status = match (task, result) {
                (_, Err(e)) => Some((e, true)),
                (upscaler::Task::Fill, Ok(())) => Some(("All chosen assets are upscaled.".into(), false)),
                (upscaler::Task::List, Ok(())) => return,
            };
        }
        if self.upscaler.task().is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }
    }

    /// The Upscaler tab: how it works, the two passes, what the second one makes larger, and how much of it is made.
    fn upscaler_ui(&mut self, ui: &mut egui::Ui, skin: &Skin) {
        let heading = |ui: &mut egui::Ui, text: &str| {
            ui.add_space(8.0);
            ui.heading(text);
            skin.separator(ui);
        };
        ui.label(UPSCALER.trim());
        heading(ui, "First pass");
        self.named_ui(ui, skin, &["filter"]);
        ui.label(egui::RichText::new("The Graphics tab has this setting too, and those for the interface, the portraits and the textures.").weak());
        heading(ui, "Second pass");
        self.named_ui(ui, skin, &["ai-upscaler", "ai-upscaler-runs-on", "ai-upscaler-precision"]);
        let is_on = self.document.get("ai-upscaler") != "off";
        let (counts, (size, unused)) = self.upscaler.counts(&self.document, &self.game_folder());
        if is_on && unused > 0 {
            let text = format!("The cache holds {} of assets made with another upscaler or precision. They are not used now: delete the cache to free the space, or keep them if you may go back.", upscaler::bytes(unused));
            ui.colored_label(ui.visuals().warn_fg_color, text);
        }

        heading(ui, "Upscaled assets");
        self.cache_ui(ui, skin, is_on, counts, size);

        heading(ui, "What to upscale");
        let kinds = settings::upscaler::Kind::ALL;
        for kind in kinds {
            self.named_ui(ui, skin, &[kind.setting()]);
            if let Some(count) = counts.map(|c| c[kind as usize]) {
                ui.label(if is_on { format!("{} of {} assets upscaled ({})", count.done, count.all, upscaler::percent(count.done, count.all)) } else { format!("{} assets", count.all) });
                ui.add_space(8.0);
            }
        }

        heading(ui, "While you play");
        self.named_ui(ui, skin, &["ai-upscaler-while-playing", "ai-upscaler-frame-rate", "ai-upscaler-loading-wait"]);
    }

    /// How much of the second pass is made, where it is kept, and the buttons that make the rest or delete it.
    fn cache_ui(&mut self, ui: &mut egui::Ui, skin: &Skin, is_on: bool, counts: Option<[settings::upscaler::Count; settings::upscaler::Kind::ALL.len()]>, size: u64) {
        let task = self.upscaler.task();
        let wanted = settings::upscaler::Kind::ALL.into_iter().filter(|k| k.wanted(|s| self.document.get(s) == "true"));
        let total = counts.map(|counts| wanted.fold(settings::upscaler::Count::default(), |sum, kind| {
            let count = counts[kind as usize];
            settings::upscaler::Count { done: sum.done + count.done, all: sum.all + count.all, left: sum.left + count.left }
        }));
        match total {
            None if task.is_some() => {
                ui.label("Going through the game to count its assets…");
                skin::progress_bar(ui, Some(skin), self.upscaler.listed());
            }
            None => {
                ui.horizontal(|ui| {
                    ui.label("The game's assets have not been counted yet.");
                    if skin.button(ui, "Count").on_hover_text("Goes through the game without showing it").clicked() {
                        self.start_upscaler(upscaler::Task::List);
                    }
                });
                // The first look at the tab counts them by itself.
                if self.check_game().is_ok() && self.upscaler.wants_list() {
                    self.start_upscaler(upscaler::Task::List);
                }
            }
            Some(total) if is_on => {
                skin::progress_bar(ui, Some(skin), upscaler::part(total.done, total.all));
                ui.label(match total.all - total.done {
                    0 => format!("All {} assets chosen below are upscaled.", total.all),
                    _ if task == Some(upscaler::Task::Fill) => format!("{} of the {} assets chosen below are upscaled: {} left.", total.done, total.all, upscaler::time(self.upscaler.time_left(total.left))),
                    _ => format!("{} of the {} assets chosen below are upscaled. Doing the rest now takes {}.", total.done, total.all, upscaler::time(total.left)),
                });
            }
            Some(total) => {
                ui.label(format!("The AI upscaler is off. It would upscale {} assets of the kinds chosen below.", total.all));
            }
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if task == Some(upscaler::Task::Fill) {
                if skin.button(ui, "Stop").on_hover_text("What is done is kept").clicked() {
                    self.upscaler.stop();
                }
            } else {
                let missing = total.is_none_or(|t| t.done < t.all);
                let hint = "Upscales every asset that is missing, in the background. It uses the graphics chip or the processor fully meanwhile. Starting the game or closing the launcher stops it; what is done is kept, and it goes on from there the next time.";
                if skin.enabled_button(ui, is_on && missing && task.is_none(), "Upscale everything now").on_hover_text(hint).clicked() {
                    self.start_upscaler(upscaler::Task::Fill);
                }
            }
            if self.deleting_cache {
                ui.label("Delete every upscaled asset?");
                if skin.button(ui, egui::RichText::new("Delete").color(egui::Color32::from_rgb(230, 90, 80))).clicked() {
                    self.status = Some(match settings::upscaler::delete(&self.upscaler.cache) {
                        Ok(()) => (format!("Deleted the upscaled assets ({}).", upscaler::bytes(size)), false),
                        Err(e) => (format!("Not every asset was deleted: {e}"), true),
                    });
                    self.upscaler.refresh();
                    self.deleting_cache = false;
                }
                if skin.button(ui, "Cancel").clicked() {
                    self.deleting_cache = false;
                }
            } else if skin.enabled_button(ui, size > 0 && task.is_none(), "Delete cache").on_hover_text("Deletes the assets of every upscaler (asks first). They can be made again.").clicked() {
                self.deleting_cache = true;
            }
            if skin.button(ui, "Open folder").on_hover_text("Shows the cache in the system's file manager").clicked()
                && let Err(e) = game::open_folder(&self.upscaler.cache)
            {
                self.status = Some((e, true));
            }
        });
        ui.label(format!("On disk: {} in {}", upscaler::bytes(size), self.upscaler.cache.display()));
    }

    fn saves_ui(&mut self, ui: &mut egui::Ui, skin: &Skin) {
        ui.horizontal(|ui| {
            ui.heading("Your saves");
            if skin.button(ui, "Refresh").clicked() {
                self.refresh_saves();
            }
            if skin.button(ui, "Open folder").on_hover_text("Shows the Saves folder in the system's file manager").clicked() {
                if let Err(e) = game::open_folder(&self.root.join("Saves")) {
                    self.status = Some((e, true));
                }
            }
        });
        if self.saves.is_empty() {
            ui.label(egui::RichText::new("No saves yet: the game's saves appear here, newest first.").weak());
        }
        let now = std::time::SystemTime::now();
        let (mut load, mut delete, mut ask, mut cancel) = (None, None, None, false);
        for (index, save) in self.saves.iter().enumerate() {
            let picture = self.pictures.entry(save.file().to_path_buf()).or_insert_with(|| {
                save.picture().and_then(|data| replays::bmp_data(&data)).map(|p| {
                    ui.ctx().load_texture(
                        save.file().to_string_lossy(),
                        egui::ColorImage::from_rgba_unmultiplied([p.width, p.height], &p.rgba),
                        egui::TextureOptions::LINEAR,
                    )
                })
            });
            // As in the replays' list: the picture as high as the row beside it, but no lower
            // than SAVE_PICTURE_HEIGHT.
            let row = *self.row_heights.get(save.file()).unwrap_or(&PICTURE_HEIGHT);
            let height = row.max(SAVE_PICTURE_HEIGHT);
            skin.row(ui, |ui| {
                ui.horizontal(|ui| {
                    match picture {
                        Some(texture) => {
                            let size = texture.resolution_vec2();
                            ui.add(egui::Image::new((texture.id(), size * (height / size.y))));
                        }
                        // No picture (a save cut short): a blank as wide as a widescreen one (764 x 480).
                        None => {
                            let (rect, _) = ui.allocate_exact_size(egui::vec2(height * 764.0 / 480.0, height), egui::Sense::hover());
                            ui.painter().rect_filled(rect, 2.0, ui.visuals().extreme_bg_color);
                            ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, "No screenshot", egui::FontId::proportional(BODY.min(height * 0.12)), ui.visuals().weak_text_color());
                        }
                    }
                    let column = ui.vertical(|ui| {
                        if save.typed.is_empty() {
                            ui.label(egui::RichText::new(&save.label).strong());
                        } else {
                            ui.horizontal(|ui| {
                                ui.label(egui::RichText::new(&save.typed).strong());
                                ui.label(egui::RichText::new(&save.label).weak());
                            });
                        }
                        if !save.chapter.is_empty() {
                            ui.label(egui::RichText::new(&save.chapter).weak());
                        }
                        let saved = if save.saved.is_empty() { saves::age(save.written, now) } else { save.saved.clone() };
                        ui.label(egui::RichText::new(format!("Saved {saved}")).weak());
                        if !save.built.is_empty() || !save.commit.is_empty() {
                            ui.label(egui::RichText::new(format!("Build {}", save.built)).weak());
                            ui.label(egui::RichText::new(game::commit_label(&save.commit, &save.version)).weak());
                        }
                        ui.horizontal(|ui| {
                            if self.deleting.as_ref() == Some(&save.name) {
                                ui.label("Delete this save for good?");
                                if skin.button(ui, egui::RichText::new("Delete").color(egui::Color32::from_rgb(230, 90, 80))).clicked() {
                                    delete = Some(index);
                                }
                                if skin.button(ui, "Cancel").clicked() {
                                    cancel = true;
                                }
                            } else {
                                if skin.button(ui, "Load").on_hover_text("Starts the game in this save, without the intro videos and the main menu").clicked() {
                                    load = Some(index);
                                }
                                if skin.button(ui, "Delete").on_hover_text("Deletes the save's files (asks first)").clicked() {
                                    ask = Some(save.name.clone());
                                }
                            }
                        });
                    });
                    let measured = column.response.rect.height();
                    if (measured - row).abs() > 0.5 {
                        self.row_heights.insert(save.file().to_path_buf(), measured);
                        ui.ctx().request_discard("a save row's height changed");
                    }
                });
            });
        }
        if cancel {
            self.deleting = None;
        }
        if ask.is_some() {
            self.deleting = ask;
        }
        if let Some(index) = delete {
            let save = &self.saves[index];
            self.status = Some(match saves::delete(save) {
                Ok(()) => (format!("Deleted {}.", if save.typed.is_empty() { &save.label } else { &save.typed }), false),
                Err(e) => (e, true),
            });
            self.refresh_saves();
        }
        if let Some(index) = load {
            let name = self.saves[index].name.clone();
            self.load(&ui.ctx().clone(), &name);
        }
    }

    fn replays_ui(&mut self, ui: &mut egui::Ui, skin: &Skin) {
        self.settings_ui(ui, skin, &["Replays"]);
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.heading("Recent battles");
            if skin.button(ui, "Refresh").clicked() {
                self.replays = replays::list(&self.root.join("Replays"));
            }
            if skin.button(ui, "Open folder").on_hover_text("Shows the Replays folder in the system's file manager").clicked() {
                if let Err(e) = game::open_folder(&self.root.join("Replays")) {
                    self.status = Some((e, true));
                }
            }
            if self.deleting_replays {
                ui.label(format!("Delete all {} replays for good?", self.replays.len()));
                if skin.button(ui, egui::RichText::new("Delete all").color(egui::Color32::from_rgb(230, 90, 80))).clicked() {
                    let failed: Vec<String> = self.replays.iter().filter_map(|r| std::fs::remove_dir_all(&r.folder).err().map(|e| format!("{}: {e}", r.folder.display()))).collect();
                    self.status = Some(match failed.first() {
                        None => ("Deleted every replay.".into(), false),
                        Some(e) => (format!("Not every replay was deleted: {e}"), true),
                    });
                    self.replays = replays::list(&self.root.join("Replays"));
                    self.deleting_replays = false;
                }
                if skin.button(ui, "Cancel").clicked() {
                    self.deleting_replays = false;
                }
            } else if skin.enabled_button(ui, !self.replays.is_empty(), "Delete all").on_hover_text("Deletes every replay listed (asks first)").clicked() {
                self.deleting_replays = true;
            }
        });
        if self.replays.is_empty() {
            ui.label(egui::RichText::new("No replays yet: every battle is recorded while Record battles is on.").weak());
        }
        let mut start = None;
        for (index, replay) in self.replays.iter().enumerate() {
            let picture = self.pictures.entry(replay.folder.clone()).or_insert_with(|| {
                replays::picture(replay).map(|p| {
                    ui.ctx().load_texture(
                        replay.folder.to_string_lossy(),
                        egui::ColorImage::from_rgba_unmultiplied([p.width, p.height], &p.rgba),
                        egui::TextureOptions::LINEAR,
                    )
                })
            });
            // The picture is as high as the row's text and buttons beside it: the height they took
            // when last laid out (a frame is laid out again when it changes).
            let height = *self.row_heights.get(&replay.folder).unwrap_or(&PICTURE_HEIGHT);
            skin.row(ui, |ui| {
                ui.horizontal(|ui| {
                    match picture {
                        Some(texture) => {
                            let size = texture.resolution_vec2();
                            ui.add(egui::Image::new((texture.id(), size * (height / size.y))));
                        }
                        // No picture.bmp (a replay recorded before pictures, or one cut short):
                        // a blank of the same size, so the list stays aligned.
                        None => {
                            let (rect, _) = ui.allocate_exact_size(egui::vec2(height * 764.0 / 480.0, height), egui::Sense::hover());
                            ui.painter().rect_filled(rect, 2.0, ui.visuals().extreme_bg_color);
                            ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, "No screenshot", egui::FontId::proportional(BODY.min(height * 0.12)), ui.visuals().weak_text_color());
                        }
                    }
                    let column = ui.vertical(|ui| {
                        ui.label(egui::RichText::new(&replay.level).strong());
                        ui.label(egui::RichText::new(format!("Recorded {}", replay.recorded)).weak());
                        if !replay.built.is_empty() || !replay.commit.is_empty() {
                            ui.label(egui::RichText::new(format!("Build {}", replay.built)).weak());
                            ui.label(egui::RichText::new(game::commit_label(&replay.commit, &replay.version)).weak());
                        }
                        if replay.turns.is_empty() {
                            return;
                        }
                        let picked = self.picked_turns.entry(replay.folder.clone()).or_insert(replay.turns.len() - 1);
                        skin.framed(ui, Look::Field, skin::FIELD, |ui| {
                            let picker = egui::ComboBox::from_id_salt(&replay.folder).selected_text(&replay.turns[*picked].label).show_ui(ui, |ui| {
                                for (i, turn) in replay.turns.iter().enumerate() {
                                    ui.selectable_value(picked, i, &turn.label);
                                }
                            });
                            picker.response
                        });
                        ui.horizontal(|ui| {
                            if skin.button(ui, "Play from here").on_hover_text("The battle as it was at this turn, yours to play").clicked() {
                                start = Some((index, *picked, replays::Mode::Play));
                            }
                            if skin.button(ui, "Watch from here").on_hover_text("The battle plays itself on as recorded; a battle still going on is then yours").clicked() {
                                start = Some((index, *picked, replays::Mode::Watch));
                            }
                        });
                    });
                    let measured = column.response.rect.height();
                    if (measured - height).abs() > 0.5 {
                        self.row_heights.insert(replay.folder.clone(), measured);
                        ui.ctx().request_discard("a replay row's height changed");
                    }
                });
            });
        }
        if let Some((index, turn, mode)) = start {
            let replay = &self.replays[index];
            self.status = Some(match replays::start(&self.program, &self.root, &self.game_folder(), replay, &replay.turns[turn], mode) {
                Ok(()) => {
                    self.started = true;
                    self.upscaler.stop();
                    (format!("Started {} at {}.", replay.level, replay.turns[turn].label), false)
                }
                Err(e) => (e, true),
            });
        }
    }

    /// The bar at the bottom: Play, Continue (the newest save), the game's build and Close.
    fn play_ui(&mut self, ui: &mut egui::Ui, skin: &Skin) {
        let ctx = ui.ctx().clone();
        ui.horizontal(|ui| {
            // Green while the game folder holds the game, red (with what is wrong) while not.
            let check = self.check_game();
            let light = if check.is_ok() { egui::Color32::from_rgba_unmultiplied(40, 150, 50, 110) } else { egui::Color32::from_rgba_unmultiplied(190, 30, 30, 110) };
            let text = |text: &str| egui::RichText::new(text).size(22.0).strong().color(egui::Color32::WHITE);
            let response = skin.large_button(ui, true, text("Play"), egui::vec2(140.0, 44.0), Some(light));
            let response = match &check {
                Ok(_) => response,
                Err(e) => response.on_hover_text(e),
            };
            if response.clicked() {
                self.play(&ctx, &[]);
            }
            let newest = saves::newest(&self.saves);
            let response = skin.large_button(ui, newest.is_some(), text("Continue"), egui::vec2(140.0, 44.0), Some(light));
            let response = match (&check, newest) {
                (_, None) => response.on_disabled_hover_text("No save to continue yet"),
                (Err(e), _) => response.on_hover_text(e),
                (Ok(_), Some(save)) => {
                    let name = if save.typed.is_empty() { save.label.clone() } else { format!("{} ({})", save.typed, save.label) };
                    response.on_hover_text(format!("Loads your newest save: {name}, saved {}", saves::age(save.written, std::time::SystemTime::now())))
                }
            };
            if response.clicked()
                && let Some(name) = newest.map(|save| save.name.clone())
            {
                self.load(&ctx, &name);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if skin.large_button(ui, true, egui::RichText::new("Close").size(18.0), egui::vec2(100.0, 44.0), None).clicked() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
                // The game's build, centred in the room between Continue and Close.
                // A narrow window has no room for it.
                if let Some((built, commit, version)) = game::build(&self.program)
                    && ui.available_width() > 170.0
                {
                    ui.vertical_centered(|ui| {
                        // The two lines centred on the buttons' height (44) too.
                        let lines = 2.0 * ui.text_style_height(&egui::TextStyle::Small) + ui.spacing().item_spacing.y;
                        ui.add_space(((44.0 - lines) / 2.0).max(0.0));
                        ui.label(egui::RichText::new(format!("Build {built}")).small());
                        ui.label(egui::RichText::new(game::commit_label(&commit, &version)).small());
                    });
                }
            });
        });
    }
}

/// The system's folder picker, opened at the folder setting's `value` (from the project's `root`);
/// the folder chosen, from the root when it is inside it (as the defaults are), else in full.
fn pick_folder(root: &std::path::Path, value: &str) -> Option<String> {
    let start = game::folder(root, value);
    let dialog = rfd::FileDialog::new().set_title("Choose the folder");
    let dialog = if start.is_dir() { dialog.set_directory(&start) } else { dialog.set_directory(root) };
    Some(relative(root, &dialog.pick_folder()?))
}

/// A folder setting's value for `folder`: from the project's `root` when it is inside it, else in full.
fn relative(root: &std::path::Path, folder: &std::path::Path) -> String {
    let root = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let shown = folder.strip_prefix(&root).ok().filter(|p| !p.as_os_str().is_empty()).unwrap_or(folder);
    shown.to_string_lossy().into_owned()
}

/// What a value field takes, shown while what is typed doesn't fit.
fn range_hint(kind: Kind) -> String {
    match kind {
        Kind::Integer { min, max } => format!("a whole number, {min}-{max}"),
        Kind::Number { min, max } => format!("a number, {min}-{max}"),
        Kind::Folder => "a folder".into(),
        Kind::Text { presets, .. } => format!("e.g. {}", presets.join(", ")),
        Kind::Switch | Kind::Choice(_) => String::new(),
    }
}

impl eframe::App for Launcher {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.window_ui(ui);
        self.play_sound();
    }

    fn on_exit(&mut self) {
        // The click that closed it, or started the game, is still heard.
        if let Some(sounds) = self.sounds.take() {
            sounds.finish();
        }
    }
}

impl Launcher {
    /// The whole window.
    fn window_ui(&mut self, ui: &mut egui::Ui) {
        self.poll_extraction(ui.ctx());
        self.poll_upscaler(ui.ctx());
        // Back from the game, perhaps with a new save for Continue and the Saves tab, or another volume.
        if ui.input(|i| i.events.contains(&egui::Event::WindowFocused(true))) {
            self.refresh_saves();
            self.upscaler.refresh();
            self.volume = game::effects_volume(&self.root);
        }
        let Some(skin) = self.skin.clone() else { return self.ask_ui(ui) };
        let skin = &*skin;
        skin.backdrop(ui, ui.max_rect());
        // The panels have no fill or lines of their own: the backdrop and the frames are drawn.
        let bare = egui::Frame::new().inner_margin(egui::Margin::symmetric(8, 0));
        egui::Panel::top("title").frame(bare).show_separator_line(false).show(ui, |ui| {
            ui.add_space(4.0);
            skin.logo(ui);
            let names = TABS.iter().map(|(name, sections)| {
                let changed = self.entries.iter().any(|e| sections.contains(&e.section) && self.modified(e));
                if changed { format!("{name} •") } else { name.to_string() }
            });
            let names: Vec<String> = names.collect();
            // The tabs centred (egui lays a row out from the left).
            const GAP: f32 = 3.0;
            let margin = ((ui.available_width() - skin.tabs_width(ui, &names, GAP)) / 2.0).max(0.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::Vec2::splat(GAP);
                ui.add_space(margin.floor());
                for (i, name) in names.iter().enumerate() {
                    if skin.tab(ui, self.tab == i, name).clicked() {
                        self.tab = i;
                    }
                }
            });
            ui.add_space(4.0);
        });
        egui::Panel::bottom("play").frame(bare).show_separator_line(false).show(ui, |ui| {
            ui.add_space(4.0);
            if let Some((text, error)) = &self.status {
                let color = if *error { ui.visuals().error_fg_color } else { ui.visuals().text_color() };
                ui.colored_label(color, text);
                ui.add_space(4.0);
            }
            skin.bar(ui, |ui| self.play_ui(ui, skin));
            ui.add_space(8.0);
        });
        egui::CentralPanel::default().frame(bare).show(ui, |ui| {
            let (name, sections) = TABS[self.tab];
            skin.scrolled(ui, name, |ui| match name {
                "Start" => self.start_ui(ui, skin),
                "Saves" => self.saves_ui(ui, skin),
                "Replays" => self.replays_ui(ui, skin),
                "Upscaler" => self.upscaler_ui(ui, skin),
                _ => self.settings_ui(ui, skin, sections),
            });
        });
    }
}

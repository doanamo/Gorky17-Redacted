//! Gorky 17 Launcher: shows the port's settings (`Settings.ini`) grouped in tabs, marks those
//! that differ from their defaults with a button that reverts each, starts the game, and lists
//! the battle replays to start one at a turn. The Start tab asks first for the game's and the
//! soundtrack's folders and checks them. It runs from the project's folders and expects the game
//! already built (`game.rs`). The settings, their defaults and what each accepts come from the shared
//! settings crate (Source/Settings), as the runtime reads them.

mod game;
mod icon;
mod installer;
mod lettering;
mod replays;
mod saves;

use eframe::egui;
use settings::{Document, Kind, Setting};
use std::collections::HashMap;
use std::path::PathBuf;

/// The tabs and the sections of Settings.ini each shows.
const TABS: &[(&str, &[&str])] = &[
    ("Start", &[]),
    ("Saves", &[]),
    ("Display", &["Display", "Widescreen"]),
    ("Graphics", &["Picture", "Textures", "Effects", "Models", "Shadows", "Motion"]),
    ("Gameplay", &["Gameplay", "AI", "Difficulty", "Battle pace", "Fixes"]),
    ("Interface", &["General", "Battle", "Inventory", "Input", "Developer"]),
    ("Audio", &["Audio", "Soundtrack"]),
    ("Video", &["Video", "Enhanced video"]),
    ("Replays", &["Replays"]),
];

/// The headings of sections whose name in Settings.ini isn't the one the tab shows: a tab's
/// first section, named as the tab, is its General one.
const HEADINGS: &[(&str, &str)] = &[("Audio", "General"), ("Video", "General"), ("Enhanced video", "Enhanced")];

/// The folders the Start tab asks for first, each checked (`game.rs`).
const FOLDERS: &[&str] = &["game-folder", "soundtrack-folder"];

/// The settings the Start tab shows after the window's full screen, in this order.
const START: &[&str] = &["skip-intro-videos", "start-in-original-look"];

/// The Start tab's introduction for players.
const INTRO: &str = include_str!("intro.txt");

/// A replay picture's height in points until its row has been laid out (a blank one is as wide as
/// a widescreen picture, 764 x 480).
const PICTURE_HEIGHT: f32 = 120.0;

/// A save's picture's least height, in points: the screen as it was saved, large enough to
/// recognise the place.
const SAVE_PICTURE_HEIGHT: f32 = 150.0;

/// The title's height, in points (its letters and the room for the glow around them: the subtitle
/// hangs a little below that), and how many pixels to a point it is drawn with, for sharp letters
/// on high-resolution screens.
const TITLE_HEIGHT: f32 = 160.0;
const TITLE_DETAIL: f32 = 2.0;

/// The title's text, the subtitle across its bottom right, and the title's height in pixels (as
/// `TITLE_HEIGHT`) when exported without one.
const TITLE: &str = "GOЯKY 17";
const SUBTITLE: &str = "REDACTED";
const EXPORT_HEIGHT: usize = 512;

/// The launcher's name on the Mac: the Dock, the menu bar and the app switcher.
const NAME: &str = "Gorky 17 Launcher";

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
    // The program is the file Launcher: name it for macOS (settings::app_name), the process
    // before the window system starts, the Dock's once the application exists.
    #[cfg(target_os = "macos")]
    settings::app_name::set_process_name(NAME);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_title(format!("Gorky 17 Redacted Launcher v{}", settings::VERSION)).with_icon(icon::icon()).with_inner_size([800.0, 860.0]).with_min_inner_size([520.0, 480.0]),
        ..Default::default()
    };
    eframe::run_native(NAME, options, Box::new(|cc| {
        #[cfg(target_os = "macos")]
        settings::app_name::set_display_name(NAME);
        Ok(Box::new(Launcher::new(&cc.egui_ctx)))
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
    program: PathBuf,
    document: Document,
    entries: Vec<&'static Setting>,
    /// What is typed into each text field, while it differs from the setting (being typed).
    typing: HashMap<&'static str, String>,
    tab: usize,
    fullscreen: bool,
    keep_open: bool,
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
    /// "GOЯKY 17" in our steel letters (lettering.rs).
    title: egui::TextureHandle,
    /// The tab row's width as last drawn, to centre it (egui lays a row out left to right).
    tabs_width: f32,
    /// The extraction from GOG's installer while it runs: its result comes here (installer.rs).
    extracting: Option<std::sync::mpsc::Receiver<Result<String, String>>>,
    /// The folder it extracts into, which becomes the game folder once it is done.
    extracted: Option<PathBuf>,
}

impl Launcher {
    fn new(ctx: &egui::Context) -> Launcher {
        let root = game::root();
        // The player's file, as the game reads it (Source/Settings); written from the settings'
        // definitions at once, so it lists every setting even before the first change.
        let document = Document::open(&root.join("Saves/Settings.ini"), &root.join("Settings.ini"));
        let status = document.save().err().map(|e| (format!("Saving {}: {e}", document.path().display()), true));
        ctx.set_visuals(egui::Visuals::dark());
        ctx.global_style_mut(|style| {
            use egui::{FontId, TextStyle};
            style.text_styles.insert(TextStyle::Body, FontId::proportional(BODY));
            style.text_styles.insert(TextStyle::Button, FontId::proportional(BODY));
            style.text_styles.insert(TextStyle::Monospace, FontId::monospace(BODY - 1.0));
            style.text_styles.insert(TextStyle::Small, FontId::proportional(BODY - 2.0));
            style.text_styles.insert(TextStyle::Heading, FontId::proportional(22.0));
        });
        Launcher {
            program: game::program(),
            fullscreen: game::fullscreen(&root),
            replays: replays::list(&root.join("Replays")),
            saves: saves::list(&root.join("Saves")),
            deleting: None,
            deleting_replays: false,
            root,
            document,
            entries: settings::SETTINGS.iter().filter(|e| cfg!(target_os = "macos") || !settings::MAC_ONLY.contains(&e.name)).collect(),
            typing: HashMap::new(),
            tab: 0,
            keep_open: false,
            status,
            pictures: HashMap::new(),
            picked_turns: HashMap::new(),
            row_heights: HashMap::new(),
            tabs_width: 0.0,
            extracting: None,
            extracted: None,
            title: {
                let (width, height, rgba) = lettering::text_picture(TITLE, Some(SUBTITLE), (TITLE_HEIGHT * TITLE_DETAIL) as usize);
                ctx.load_texture("title", egui::ColorImage::from_rgba_premultiplied([width, height], &rgba), egui::TextureOptions::LINEAR)
            },
        }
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
        self.status = self.document.save().err().map(|e| (format!("Saving {}: {e}", self.document.path().display()), true));
    }

    /// Whether `entry` differs from its default. Never for the folders: a chosen folder is no
    /// change to revert (their default is none), so they have no Revert and Revert all keeps them.
    fn modified(&self, entry: &Setting) -> bool {
        !matches!(entry.kind, Kind::Folder) && self.document.get(entry.name) != entry.default
    }

    fn reset(&mut self, sections: Option<&[&str]>) {
        let names: Vec<_> = self.entries.iter().filter(|e| sections.is_none_or(|s| s.contains(&e.section)) && self.modified(e)).map(|e| (e.name, e.default)).collect();
        for (name, default) in names {
            self.set(name, default);
        }
    }

    /// Every improvement off and the values of the original game: as no settings file.
    fn original_game(&mut self) {
        let values: Vec<_> = self
            .entries
            .iter()
            .map(|e| {
                let original = settings::ORIGINAL_VALUES.iter().find(|o| o.0 == e.name).map(|o| o.1);
                (e.name, if settings::is_switch(e.default) { "false" } else { original.unwrap_or(e.default) })
            })
            .collect();
        for (name, value) in values {
            self.set(name, value);
        }
    }

    /// Starts the game with `options` (none: its main menu).
    fn play(&mut self, ctx: &egui::Context, options: &[&str]) {
        if let Err(e) = game::check_game(&self.game_folder()) {
            self.status = Some((e, true));
            return;
        }
        match game::start(&self.program, &self.root, self.fullscreen, options) {
            Ok(()) if !self.keep_open => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            Ok(()) => self.status = Some(("The game started.".into(), false)),
            Err(e) => self.status = Some((e, true)),
        }
    }

    /// The title: "GOЯKY 17" in our steel letters (the game's logo is too small a picture), with
    /// "REDACTED" on a marker's bar across its bottom right.
    fn title_ui(&self, ui: &mut egui::Ui) {
        ui.vertical_centered(|ui| {
            let size = self.title.resolution_vec2() / TITLE_DETAIL;
            ui.add(egui::Image::new((self.title.id(), size)));
        });
    }

    /// One setting: its input, its name (marked when it differs from the default, with a button
    /// that reverts it) and its comment.
    fn setting_ui(&mut self, ui: &mut egui::Ui, entry: &Setting) {
        let value = self.document.get(entry.name);
        let modified = self.modified(entry);
        let (extract_here, extracting) = (entry.name == "game-folder", self.extracting.is_some());
        let mut extract = false;
        let kind = settings::kind(entry.name);
        let mut new_value: Option<String> = None;
        let root = self.root.clone();
        ui.horizontal(|ui| {
            let mut label = egui::RichText::new(entry.label()).strong();
            if modified {
                label = label.color(ui.visuals().warn_fg_color);
            }
            match kind {
                Kind::Switch => {
                    let mut on = value == "true";
                    if ui.checkbox(&mut on, label).changed() {
                        new_value = Some(on.to_string());
                    }
                }
                Kind::Choice(choices) => {
                    ui.label(label);
                    egui::ComboBox::from_id_salt(entry.name).selected_text(&value).show_ui(ui, |ui| {
                        for &choice in choices {
                            if ui.selectable_label(value == choice, choice).clicked() && value != choice {
                                new_value = Some(choice.into());
                            }
                        }
                    });
                }
                Kind::Integer { .. } | Kind::Number { .. } | Kind::Folder | Kind::Text { .. } => {
                    ui.label(label);
                    let text = self.typing.entry(entry.name).or_insert_with(|| value.clone());
                    let width = if matches!(kind, Kind::Folder | Kind::Text { .. }) { 220.0 } else { 70.0 };
                    let valid = kind.accepts(text.trim());
                    let mut edit = egui::TextEdit::singleline(text).desired_width(width);
                    if !valid {
                        edit = edit.text_color(ui.visuals().error_fg_color);
                    }
                    if ui.add(edit).changed() && kind.accepts(text.trim()) {
                        new_value = Some(text.trim().to_string());
                    }
                    if matches!(kind, Kind::Folder) && ui.button("Browse…").on_hover_text("Choose the folder").clicked() {
                        new_value = pick_folder(&root, &value);
                    }
                    if extract_here {
                        let button = egui::Button::new("Extract from GOG installer…");
                        let hover = format!("Have GOG's Windows installer (setup_gorky_17_….exe and its -1.bin)? Extracts the game from it into {}, without running it. Needs innoextract.", root.join(installer::FOLDER).display());
                        extract = ui.add_enabled(!extracting, button).on_hover_text(hover).clicked();
                    }
                    if let Kind::Text { presets, .. } = kind {
                        egui::ComboBox::from_id_salt(entry.name).selected_text("").width(24.0).show_ui(ui, |ui| {
                            for &preset in presets {
                                if ui.selectable_label(value == preset, preset).clicked() {
                                    new_value = Some(preset.into());
                                }
                            }
                        });
                    }
                    if !valid {
                        ui.colored_label(ui.visuals().error_fg_color, range_hint(kind));
                    }
                }
            }
            if modified {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Revert").on_hover_text(format!("Back to the default: {}", entry.default)).clicked() {
                        new_value = Some(entry.default.into());
                    }
                    ui.label(egui::RichText::new(format!("default: {}", entry.default)).weak());
                });
            }
        });
        ui.label(egui::RichText::new(entry.description).weak());
        ui.add_space(8.0);
        if extract {
            self.extract();
        }
        if let Some(v) = new_value {
            let typed_now = self.typing.get(entry.name).cloned();
            self.set(entry.name, &v);
            // Keep what is being typed (it may say 1.50 for 1.5) unless a button changed it.
            if let Some(t) = typed_now.filter(|t| t.trim() == v) {
                self.typing.insert(entry.name, t);
            }
        }
    }

    /// The window's full screen (kept in Registry.ini, not a setting): on the Start and Display tabs.
    fn fullscreen_ui(&mut self, ui: &mut egui::Ui) {
        ui.checkbox(&mut self.fullscreen, egui::RichText::new("Full screen").strong());
        ui.label(egui::RichText::new("Starts the game in full screen. Ctrl+Cmd+F or the window's green button switch it while playing.").weak());
        ui.add_space(8.0);
    }

    fn settings_ui(&mut self, ui: &mut egui::Ui, sections: &[&str]) {
        for &section in sections {
            let entries: Vec<&'static Setting> = self.entries.iter().filter(|e| e.section == section).copied().collect();
            if entries.is_empty() {
                continue;
            }
            if sections.len() > 1 {
                ui.add_space(4.0);
                ui.heading(HEADINGS.iter().find(|h| h.0 == section).map_or(section, |h| h.1));
                ui.separator();
            }
            if section == "Display" {
                self.fullscreen_ui(ui);
            }
            for entry in &entries {
                self.setting_ui(ui, entry);
            }
        }
        let changed = self.entries.iter().filter(|e| sections.contains(&e.section) && self.modified(e)).count();
        if changed > 0 {
            ui.separator();
            if ui.button(format!("Revert this tab ({changed} changed)")).clicked() {
                self.reset(Some(sections));
            }
        }
    }

    fn start_ui(&mut self, ui: &mut egui::Ui) {
        ui.label(egui::RichText::new(INTRO.trim()).italics());
        ui.add_space(8.0);
        ui.heading("Game Files");
        ui.separator();
        let folders: Vec<&'static Setting> = self.entries.iter().filter(|e| FOLDERS.contains(&e.name)).copied().collect();
        for entry in &folders {
            self.setting_ui(ui, entry);
            let check = match entry.name {
                "game-folder" => game::check_game(&self.game_folder()),
                _ if self.document.get("high-quality-soundtrack") != "true" => Ok("High quality soundtrack is off (Audio tab): the game plays its own music.".into()),
                _ => game::check_soundtrack(&self.soundtrack_folder()),
            };
            match check {
                Ok(note) => ui.colored_label(egui::Color32::from_rgb(120, 200, 120), note),
                Err(e) => ui.colored_label(ui.visuals().error_fg_color, e),
            };
            if entry.name == "game-folder" {
                self.installer_ui(ui);
            }
            ui.add_space(8.0);
        }
        ui.heading("All settings");
        ui.separator();
        let changed = self.entries.iter().filter(|e| self.modified(e)).count();
        ui.label(match changed {
            0 => "Every setting is at its default: all of the port's improvements.".to_string(),
            1 => "1 setting differs from its default (marked in its tab).".to_string(),
            n => format!("{n} settings differ from their defaults (marked in their tabs)."),
        });
        ui.horizontal(|ui| {
            if ui.add_enabled(changed > 0, egui::Button::new("Revert all to defaults")).clicked() {
                self.reset(None);
            }
            if ui.button("Original game").on_hover_text("Turn every improvement off: the game as it was released").clicked() {
                self.original_game();
            }
        });
        ui.add_space(8.0);
        ui.heading("Startup");
        ui.separator();
        self.fullscreen_ui(ui);
        let start: Vec<&'static Setting> = START.iter().filter_map(|name| self.entries.iter().find(|e| e.name == *name).copied()).collect();
        for entry in &start {
            self.setting_ui(ui, entry);
        }
    }

    /// Extracting the game from GOG's installer (the button beside the game folder's Browse…):
    /// asks for the installer, extracts it into the project's `Game/` and on success makes that
    /// the game folder.
    fn extract(&mut self) {
        let target = match installer::target(&self.root) {
            Ok(target) => target,
            Err(e) => return self.status = Some((e, true)),
        };
        let Some(setup) = rfd::FileDialog::new().set_title("Choose GOG's installer (setup_gorky_17_….exe)").add_filter("GOG installer", &["exe"]).pick_file() else { return };
        self.extracted = Some(target.clone());
        self.extracting = Some(installer::start(setup, target));
        self.status = None;
    }

    /// While the extraction runs: a note that it does; then its result.
    fn installer_ui(&mut self, ui: &mut egui::Ui) {
        if let Some(receiver) = &self.extracting {
            match receiver.try_recv() {
                Ok(result) => {
                    self.extracting = None;
                    if let (Ok(_), Some(folder)) = (&result, self.extracted.take()) {
                        self.set("game-folder", &relative(&self.root, &folder));
                    }
                    self.status = Some(match result {
                        Ok(note) => (note, false),
                        Err(e) => (e, true),
                    });
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("Extracting the game from the installer…");
                    });
                    ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => self.extracting = None,
            }
        }
    }

    fn saves_ui(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.heading("Your saves");
            if ui.button("Refresh").clicked() {
                self.saves = saves::list(&self.root.join("Saves"));
            }
            if ui.button("Open folder").on_hover_text("Shows the Saves folder in the system's file manager").clicked() {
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
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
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
                                if ui.button(egui::RichText::new("Delete").color(egui::Color32::from_rgb(230, 90, 80))).clicked() {
                                    delete = Some(index);
                                }
                                if ui.button("Cancel").clicked() {
                                    cancel = true;
                                }
                            } else {
                                if ui.button("Load").on_hover_text("Starts the game in this save, without the intro videos and the main menu").clicked() {
                                    load = Some(index);
                                }
                                if ui.button("Delete").on_hover_text("Deletes the save's files (asks first)").clicked() {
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
            let folder = self.root.join("Saves");
            let save = &self.saves[index];
            self.status = Some(match saves::delete(save) {
                Ok(()) => (format!("Deleted {}.", if save.typed.is_empty() { &save.label } else { &save.typed }), false),
                Err(e) => (e, true),
            });
            self.deleting = None;
            self.saves = saves::list(&folder);
        }
        if let Some(index) = load {
            let name = self.saves[index].name.clone();
            self.play(&ui.ctx().clone(), &["--skip-intro-videos", "--load", &name]);
        }
    }

    fn replays_ui(&mut self, ui: &mut egui::Ui) {
        self.settings_ui(ui, &["Replays"]);
        ui.separator();
        ui.horizontal(|ui| {
            ui.heading("Recent battles");
            if ui.button("Refresh").clicked() {
                self.replays = replays::list(&self.root.join("Replays"));
            }
            if ui.button("Open folder").on_hover_text("Shows the Replays folder in the system's file manager").clicked() {
                if let Err(e) = game::open_folder(&self.root.join("Replays")) {
                    self.status = Some((e, true));
                }
            }
            if self.deleting_replays {
                ui.label(format!("Delete all {} replays for good?", self.replays.len()));
                if ui.button(egui::RichText::new("Delete all").color(egui::Color32::from_rgb(230, 90, 80))).clicked() {
                    let failed: Vec<String> = self.replays.iter().filter_map(|r| std::fs::remove_dir_all(&r.folder).err().map(|e| format!("{}: {e}", r.folder.display()))).collect();
                    self.status = Some(match failed.first() {
                        None => ("Deleted every replay.".into(), false),
                        Some(e) => (format!("Not every replay was deleted: {e}"), true),
                    });
                    self.replays = replays::list(&self.root.join("Replays"));
                    self.deleting_replays = false;
                }
                if ui.button("Cancel").clicked() {
                    self.deleting_replays = false;
                }
            } else if ui.add_enabled(!self.replays.is_empty(), egui::Button::new("Delete all")).on_hover_text("Deletes every replay listed (asks first)").clicked() {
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
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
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
                        egui::ComboBox::from_id_salt(&replay.folder).selected_text(&replay.turns[*picked].label).show_ui(ui, |ui| {
                            for (i, turn) in replay.turns.iter().enumerate() {
                                ui.selectable_value(picked, i, &turn.label);
                            }
                        });
                        ui.horizontal(|ui| {
                            if ui.button("Play from here").on_hover_text("The battle as it was at this turn, yours to play").clicked() {
                                start = Some((index, *picked, replays::Mode::Play));
                            }
                            if ui.button("Watch from here").on_hover_text("The battle plays itself on as recorded; a battle still going on is then yours").clicked() {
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
                Ok(()) => (format!("Started {} at {}.", replay.level, replay.turns[turn].label), false),
                Err(e) => (e, true),
            });
        }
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
        let ctx = ui.ctx().clone();
        egui::Panel::top("title").show(ui, |ui| {
            ui.add_space(12.0);
            self.title_ui(ui);
            ui.add_space(8.0);
            // The tabs centred: the row starts half the room it left last frame further right.
            let margin = ((ui.available_width() - self.tabs_width) / 2.0).max(0.0);
            let row = ui.horizontal_wrapped(|ui| {
                ui.add_space(margin);
                let start = ui.cursor().left();
                for (i, (name, sections)) in TABS.iter().enumerate() {
                    let changed = self.entries.iter().filter(|e| sections.contains(&e.section) && self.modified(e)).count();
                    let text = if changed > 0 { format!("{name} •") } else { name.to_string() };
                    ui.selectable_value(&mut self.tab, i, text);
                }
                ui.min_rect().right() - start
            });
            if (row.inner - self.tabs_width).abs() > 0.5 {
                self.tabs_width = row.inner;
                ctx.request_repaint();
            }
            ui.add_space(4.0);
        });
        egui::Panel::bottom("play").show(ui, |ui| {
            ui.add_space(8.0);
            if let Some((text, error)) = &self.status {
                let color = if *error { ui.visuals().error_fg_color } else { ui.visuals().weak_text_color() };
                ui.colored_label(color, text);
            }
            ui.horizontal(|ui| {
                // Green while the game folder holds the game, red (with what is wrong) while not.
                let check = game::check_game(&self.game_folder());
                let fill = if check.is_ok() { egui::Color32::from_rgb(40, 120, 50) } else { egui::Color32::from_rgb(150, 35, 35) };
                let play = egui::Button::new(egui::RichText::new("Play").size(22.0).strong().color(egui::Color32::WHITE)).fill(fill).min_size(egui::vec2(140.0, 40.0));
                let response = ui.add(play);
                let response = match &check {
                    Ok(_) => response,
                    Err(e) => response.on_hover_text(e),
                };
                if response.clicked() {
                    self.play(&ctx, &[]);
                }
                ui.checkbox(&mut self.keep_open, "Keep the launcher open");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let close = egui::Button::new(egui::RichText::new("Close").size(18.0)).min_size(egui::vec2(100.0, 40.0));
                    if ui.add(close).clicked() {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                    // The game's build, centred in the room between the checkbox and Close.
                    if let Some((built, commit, version)) = game::build(&self.program) {
                        ui.vertical_centered(|ui| {
                            // The two lines centred on the buttons' height (40) too.
                            let lines = 2.0 * ui.text_style_height(&egui::TextStyle::Small) + ui.spacing().item_spacing.y;
                            ui.add_space(((40.0 - lines) / 2.0).max(0.0));
                            ui.label(egui::RichText::new(format!("Build {built}")).small().weak());
                            ui.label(egui::RichText::new(game::commit_label(&commit, &version)).small().weak());
                        });
                    }
                });
            });
            ui.add_space(8.0);
        });
        egui::CentralPanel::default_margins().show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| match TABS[self.tab] {
                ("Start", _) => self.start_ui(ui),
                ("Saves", _) => self.saves_ui(ui),
                ("Replays", _) => self.replays_ui(ui),
                (_, sections) => self.settings_ui(ui, sections),
            });
        });
    }
}

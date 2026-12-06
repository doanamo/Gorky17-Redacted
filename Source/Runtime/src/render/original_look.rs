//! original_look.rs: the moment just drawn, drawn once more as the original game draws it: by
//! the game's own Software Renderer, 640×480, with the port's drawing features off. For pictures
//! comparing the two (`twin_picture`).
//!
//! **Why it works in a game set up for Direct3D on Metal:** every drawing helper of the game reads
//! the Software Renderer flag as it draws (bridge::software), so a second drawing needs only what
//! apply_device makes for the Software Renderer alone (`prepare_alongside`, once), DirectDraw
//! without Metal for that drawing, and afterwards the render states the helpers remember, the back
//! buffer, Metal and (in deterministic runs) the clock as they were. The port's features are those
//! of a game started with the Software Renderer (`direct3d` false: no shadow maps, no Metal-only
//! work) and their switches at the original's. Drawing a moment again changes nothing the game
//! decides: a battle replay played with every frame drawn twice plays as recorded.

use bridge::program::draw_screen as game_draw_screen;
use crate::platform::ddraw::Twin;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::Duration;

/// Set while the moment is drawn again in the original's look.
static DRAWING: AtomicBool = AtomicBool::new(false);
/// The window shows the original's look instead of the port's (`live_frame`; F1,
/// comparison_shots.rs, through `switch` and `fade_frame`).
static LIVE: AtomicBool = AtomicBool::new(false);

/// Whether the window shows the original's look: then widescreen is off too (widescreen.rs,
/// `enabled`), so the game lays out, and takes the mouse in, the 640 frame shown.
pub fn live() -> bool {
    LIVE.load(Relaxed)
}

/// Set while a battle square is drawn in the original's look.
static SQUARES: AtomicBool = AtomicBool::new(false);
/// The see-through level the battle's squares get in the original's look: the stipple
/// pattern of every other pixel (the Software Renderer's sixth, a checkerboard). The squares' level
/// pulses, and some of the Software Renderer's 12 patterns along the way read as lines.
const SQUARE_OPACITY: f32 = 0.5;

/// True while the moment is drawn again in the original's look: the port's own additions to the
/// picture that have no switch of their own (the menu's name and version) stay out of it.
pub fn drawing() -> bool {
    DRAWING.load(Relaxed)
}

/// The port's drawing switches set to the original's while `with_original_look` runs, then put
/// back: the fields of the state, then the switches kept as atomics.
fn with_original_look(draw: impl FnOnce()) {
    let s = crate::state();
    macro_rules! original {
        ($($field:ident = $value:expr),* $(,)?) => {{
            let kept = ($(std::mem::replace(&mut s.$field, $value),)*);
            draw_with_atomics(draw);
            let s = crate::state();
            let ($($field,)*) = kept;
            $(s.$field = $field;)*
        }};
    }
    original!(
        direct3d = false,
        shadow_maps = false,
        shadow_penumbra = 0.0,
        shadow_texture = crate::render::shadows::resolution::ORIGINAL,
        texture_scale = 1,
        smooth_models = false,
        tick_mouse = true,
        tick_camera = true,
        tick_characters = true,
        tick_brackets = true,
        tick_status = true,
        tick_effects = true,
        original_popup_slide = true,
        software_zoom = true,
        frame_arrows = true,
        original_arrows = true,
        frame_shake = true,
        original_picture_edges = true,
        original_text_edges = true,
        original_status_label = true,
        original_unit_info = true,
        original_blood = true,
        original_shock_end = true,
        item_stats = false,
        turn_marks = false,
    );
}

/// The switches kept as atomics, at the original's (true) for the drawing.
fn draw_with_atomics(draw: impl FnOnce()) {
    use crate::game::{items, widescreen};
    let switches: [&AtomicBool; 12] = [
        &items::item_badges::ORIGINAL_ITEM_BADGES,
        &items::item_tooltip::ORIGINAL_TOOLTIP_EDGE,
        &widescreen::wide_menu::ORIGINAL_MENU,
        &widescreen::ORIGINAL_CAMERA_CENTRE,
        &widescreen::ORIGINAL_BATTLE_SUMMARY,
        &widescreen::ORIGINAL_TILE_PICKING,
        &widescreen::ORIGINAL_VICTORY_TEXT,
        &widescreen::ORIGINAL_DIALOGUE_BOX,
        &widescreen::ORIGINAL_LEVEL_UP,
        &widescreen::ORIGINAL_TURN_TEXT,
        &widescreen::ORIGINAL_MOUSE_BOUNDS,
        &widescreen::CENTRED_HUD,
    ];
    let kept = switches.map(|s| s.swap(true, Relaxed));
    DRAWING.store(true, Relaxed);
    draw();
    DRAWING.store(false, Relaxed);
    for (s, k) in switches.iter().zip(kept) {
        s.store(k, Relaxed);
    }
}

/// Draws the moment just drawn again in the original's look and saves that picture as `path`
/// (640×480); false when it could not be drawn.
pub fn twin_picture(path: std::path::PathBuf) -> bool {
    draw_twin(Twin::Save(path))
}

/// The moment drawn again in the original's look, kept (640×480 RGB 565) rather than saved.
fn twin_kept() -> Option<Vec<u16>> {
    draw_twin(Twin::Keep).then(|| crate::platform::ddraw::TWIN_KEPT.lock().unwrap().take()).flatten()
}

/// Draws the moment again in the original's look, its Flip doing `twin` with the picture; false
/// when it could not be drawn.
fn draw_twin(twin: Twin) -> bool {
    if !bridge::software::prepare_alongside() {
        eprintln!("gorky17: original look: the render target did not lock");
        return false;
    }
    let s = crate::state();
    let backs: Vec<(u32, Vec<u8>)> = s
        .ddraw
        .surfaces
        .iter()
        .filter(|s| s.caps & bridge::windows::directx::DDSCAPS_BACKBUFFER != 0)
        .map(|s| (s.pixels, bridge::software::keep(s.pixels, s.pitch * s.height)))
        .collect();
    let clock = s.clock.mark();
    let metal = s.ddraw.metal.take();
    *crate::platform::ddraw::TWIN_PICTURE.lock().unwrap() = Some(twin);
    crate::game::widescreen::as_original(|| {
        with_original_look(|| {
            let states = bridge::software::draw_with_software(true);
            game_draw_screen::original();
            bridge::software::draw_with_software(false);
            bridge::software::restore_states(&states);
        })
    });
    let drawn = crate::platform::ddraw::TWIN_PICTURE.lock().unwrap().take().is_none();
    let s = crate::state();
    s.ddraw.metal = metal;
    for (pixels, kept) in backs {
        bridge::software::put_back(pixels, &kept);
    }
    s.clock.rewind(clock);
    drawn
}

/// How long the switch between the looks fades.
const FADE_TIME: Duration = Duration::from_millis(400);

/// The switch between the looks under way: when it started (`Clock::now`), the original's
/// opacity then, and where it goes (1: the original's look, 0: the port's).
static FADE: std::sync::Mutex<Option<(Duration, f32, f32)>> = std::sync::Mutex::new(None);

/// The original's opacity now: 1 while it is shown, 0 while the port's is, between while fading.
fn opacity(now: Duration) -> f32 {
    match *FADE.lock().unwrap() {
        Some((start, from, to)) => from + (to - from) * (now.saturating_sub(start).as_secs_f32() / FADE_TIME.as_secs_f32()).min(1.0),
        None if live() => 1.0,
        None => 0.0,
    }
}

/// F1 (comparison_shots.rs): fades toward the other look, from where a fade under way is; true
/// when it goes to the original's. Back to the port's, the port's drawing (and widescreen) return
/// at once, under the original's picture fading out.
pub fn switch() -> bool {
    let now = crate::state().clock.now();
    let from = opacity(now);
    let to_original = match *FADE.lock().unwrap() {
        Some((_, _, to)) => to < 0.5,
        None => !live(),
    };
    if !to_original && live() {
        LIVE.store(false, Relaxed);
        crate::game::widescreen::look_switched(false);
    }
    *FADE.lock().unwrap() = Some((now, from, if to_original { 1.0 } else { 0.0 }));
    to_original
}

/// Before each frame is drawn (ui_mouse.rs): while the looks switch, the original's picture of
/// this moment over the port's frame at the opacity now (display.rs, `set_fade`); at the end of a
/// fade to the original's, the window shows it alone (`live`).
pub fn fade_frame() {
    let Some((_, _, to)) = *FADE.lock().unwrap() else { return };
    let alpha = opacity(crate::state().clock.now());
    if (to == 1.0 && alpha >= 1.0) || (to == 0.0 && alpha <= 0.0) {
        *FADE.lock().unwrap() = None;
        if to == 1.0 {
            LIVE.store(true, Relaxed);
            crate::game::widescreen::look_switched(true);
        }
        return;
    }
    if let Some(picture) = twin_kept() {
        crate::platform::mac::display::set_fade(picture, alpha);
    }
}

/// The frame drawn in the original's look and shown (instead of the port's drawing, while `live`):
/// DirectDraw without Metal shows it as with the Software Renderer, flipped and paced as usual.
/// The render states are put back for when the port's look returns. False when it could not be
/// drawn (then the port's drawing runs).
pub fn live_frame() -> bool {
    if !bridge::software::prepare_alongside() {
        return false;
    }
    let metal = crate::state().ddraw.metal.take();
    with_original_look(|| {
        let states = bridge::software::draw_with_software(true);
        game_draw_screen::original();
        bridge::software::draw_with_software(false);
        bridge::software::restore_states(&states);
    });
    crate::state().ddraw.metal = metal;
    true
}
/// Hook on `battle_square_draw` (the battle's see-through squares: the move range, the overlays,
/// the battle modes'): in the original's look drawn in one steady pattern (`stipple_opacity`).
pub fn square_draw(x: i32, y: i32, red: f32, green: f32, blue: f32, height: f32, flag: u32) -> bridge::Flow<()> {
    if !drawing() {
        return bridge::Flow::RunOriginal;
    }
    SQUARES.store(true, Relaxed);
    bridge::battle::battle_square_draw::original(x, y, red, green, blue, height, flag);
    SQUARES.store(false, Relaxed);
    bridge::Flow::Done(())
}

/// Hook on `set_stipple_opacity` (the Software Renderer's translucency): `SQUARE_OPACITY` for
/// the see-through squares of `square_draw`; as is otherwise.
pub fn stipple_opacity(opacity: f32) -> bridge::Flow<()> {
    if !SQUARES.load(Relaxed) || !(opacity > 0.0 && opacity < 1.0) {
        return bridge::Flow::RunOriginal;
    }
    bridge::software::set_stipple_opacity::original(SQUARE_OPACITY);
    bridge::Flow::Done(())
}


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
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

/// Set while the moment is drawn again in the original's look.
static DRAWING: AtomicBool = AtomicBool::new(false);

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
    *crate::platform::ddraw::TWIN_PICTURE.lock().unwrap() = Some(path);
    crate::game::widescreen::as_original(|| {
        with_original_look(|| {
            let states = bridge::software::draw_with_software(true);
            game_draw_screen::original();
            bridge::software::draw_with_software(false);
            bridge::software::restore_states(&states);
        })
    });
    let saved = crate::platform::ddraw::TWIN_PICTURE.lock().unwrap().take().is_none();
    let s = crate::state();
    s.ddraw.metal = metal;
    for (pixels, kept) in backs {
        bridge::software::put_back(pixels, &kept);
    }
    s.clock.rewind(clock);
    saved
}

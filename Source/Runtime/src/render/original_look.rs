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

/// The setting `start-in-original-look` (main.rs): the window shows the original's look from the
/// game's first frame, as after F1 in the main menu, without a fade. Set before the game runs: no
/// location is loaded yet, so the camera and the projection need no switch (`switch`); the way
/// back moves the camera of a location loaded meanwhile (`widescreen::look_started`).
pub fn start_live() {
    LIVE.store(true, Relaxed);
    crate::game::widescreen::look_started();
}

/// Whether the window shows the original's look or is fading to it: a video then shows the
/// game's own picture, line-doubled with black lines between, without the port's video layer
/// (ddraw.rs).
pub fn shown() -> bool {
    match *FADE.lock().unwrap() {
        Some((_, _, to)) => to == 1.0,
        None => live(),
    }
}

/// Set while a battle square is drawn for a screenshot in the original's look.
static SQUARES: AtomicBool = AtomicBool::new(false);
/// The see-through level the battle's squares get in the original's look for a screenshot: the stipple
/// pattern of every other pixel (the Software Renderer's sixth, a checkerboard). The squares' level
/// pulses, and some of the Software Renderer's 12 patterns along the way read as lines.
const SQUARE_OPACITY: f32 = 0.5;

/// Set while the moment is drawn again in the original's look for a picture (`draw_twin`: F2, F3 and
/// the switch's fade), not for the window (`live_frame`).
static TWIN: AtomicBool = AtomicBool::new(false);

/// True while the moment is drawn again in the original's look for a picture (F2, F3 or the fade).
pub fn drawing_twin() -> bool {
    TWIN.load(Relaxed)
}

/// True while the moment is drawn again for a screenshot (F2, F3): the port's messages (quick_save.rs'
/// toast) stay out of it. The fade's picture has them, as the window in the original's look does:
/// left out, the message the switch shows was faded out under it and came back at its end.
pub fn drawing_shot() -> bool {
    SHOT.load(Relaxed)
}

/// True while the moment is drawn again in the original's look: the port's own additions to the
/// picture that have no switch of their own (the menu's name and version) stay out of it.
pub fn drawing() -> bool {
    DRAWING.load(Relaxed)
}

/// The port's additions to the interface laid out as the original's while `draw` runs, then put
/// back: the menu items we add, the item list's and the bag's order, the bag's cells, the heal
/// button's shutter. (The state's switches are still the port's here: each checks its own.)
fn with_original_interface(draw: impl FnOnce()) {
    use crate::game::items::{bag_rows, item_order, walk_heal};
    crate::game::menus::continue_game::as_original(|| {
        item_order::as_original(|| bag_rows::as_original(|| walk_heal::as_original(draw)))
    });
}

/// A tick of the game (`screen_update`): while the window shows the original's look, with its
/// interface laid out as drawn (`with_original_interface`) and the interface switches the
/// player's clicks meet at the original's, so a click hits what it shows: the bag's cell, the
/// item list's row, the menu's item, the push button shut. The effects the tick makes are the
/// original's with the Software Renderer: a hit's blood is the original's few drops (blood.rs),
/// and a shot makes no smoke (`renderer_is_software`). Neither changes the game: a replay plays
/// the same, rand calls included.
pub fn tick(update: impl FnOnce()) {
    if !live() {
        update();
        RECTS_STALE.store(false, Relaxed);
        return;
    }
    with_original_interface(|| {
        let s = crate::state();
        let kept = (
            std::mem::replace(&mut s.original_push_button, true),
            std::mem::replace(&mut s.item_stats, false),
            std::mem::replace(&mut s.original_blood, true),
        );
        TICK.store(true, Relaxed);
        update();
        TICK.store(false, Relaxed);
        let s = crate::state();
        (s.original_push_button, s.item_stats, s.original_blood) = kept;
    });
    RECTS_STALE.store(false, Relaxed);
}

/// Set while a tick runs in the original's look (`tick`).
static TICK: AtomicBool = AtomicBool::new(false);

/// Hook on `renderer_is_software`: yes in a tick in the original's look, so the effects it makes
/// are the Software Renderer's (with Direct3D's answer a pistol or rifle shot made a see-through
/// smoke, drawn by the Software Renderer as a big green blotch). Only the answer: the flag itself
/// set for the tick made a location loaded in it measure its depth table for the Software
/// Renderer, and back in the port's look its characters were not drawn.
pub fn renderer_is_software() -> bridge::Flow<u32> {
    if !TICK.load(Relaxed) {
        return bridge::Flow::RunOriginal;
    }
    bridge::Flow::Done(1)
}

/// Set from a switch of the look in the window until the next tick: the characters' screen
/// rectangles the last tick worked out are for the other look's frame and camera.
static RECTS_STALE: AtomicBool = AtomicBool::new(false);

/// Whether a character's screen rectangle (the selection brackets, the status over it) is to be
/// worked out again for the drawing (screen_rects.rs) whatever the switches say: in a picture of
/// the original's look drawn alongside the port's (F2, a fade), whose frame and camera are not
/// the tick's, and from a switch to the next tick. Otherwise the brackets jumped as the looks
/// switched.
pub fn redraw_rects() -> bool {
    drawing_twin() || RECTS_STALE.load(Relaxed)
}

/// The port's drawing switches set to the original's while `with_original_look` runs, then put
/// back: the interface (`with_original_interface`), the fields of the state, then the switches
/// kept as atomics.
fn with_original_look(draw: impl FnOnce()) {
    with_original_interface(|| with_original_state(draw));
}

/// The state's switches at the original's while `draw` runs.
fn with_original_state(draw: impl FnOnce()) {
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
        whole_pixel_markers = true,
        original_arrows = true,
        frame_shake = true,
        original_text_edges = true,
        original_fonts = true,
        upscale_interface = false,
        upscale_portraits = false,
        original_status_label = true,
        original_unit_info = true,
        original_blood = true,
        original_shock_end = true,
        item_stats = false,
        turn_marks = false,
        original_push_button = true,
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
    SHOT.store(true, Relaxed);
    let drawn = draw_twin(Twin::Save(path));
    SHOT.store(false, Relaxed);
    drawn
}

/// Set while the moment is drawn again for a screenshot (F2, F3, `twin_picture`): only then do the
/// battle's squares take the steady pattern; in the window they pulse, as in the original.
static SHOT: AtomicBool = AtomicBool::new(false);

/// The moment drawn again in the original's look, kept (640×480 RGB 565) rather than saved.
fn twin_kept() -> Option<Vec<u16>> {
    draw_twin(Twin::Keep).then(|| crate::platform::ddraw::TWIN_KEPT.lock().unwrap().take()).flatten()
}

/// The Software Renderer made ready beside Direct3D (`prepare_alongside`, which does its work
/// once): without Metal, as the drawing that follows. Its Lock of the render target only asks for
/// the picture's size; with Metal it read the twin back into memory, which then counted as the
/// interface's, and the frame's background was painted with the sharp filter instead of MetalFX.
fn prepare() -> bool {
    let metal = crate::state().ddraw.metal.take();
    let ready = bridge::software::prepare_alongside();
    crate::state().ddraw.metal = metal;
    ready
}

/// `draw_screen` in the original's look: the Software Renderer, its depths and remapped colours.
/// The facing arrows pulse by whole ticks there, as the original's at 30 frames a second
/// (facing_arrows.rs): left a step per drawn frame, they pulsed two to four times as fast at the
/// window's refresh rate.
fn draw_screen_as_original() {
    if !crate::state().frame_arrows && bridge::program::CURRENT_SCREEN.get() == bridge::program::SCREEN_LOCATION {
        crate::game::motion::facing_arrows::before_draw(bridge::program::TICKS.get(), 0.0);
    }
    with_original_look(|| {
        let software = bridge::software::drawing_with_software();
        let states = bridge::software::draw_with_software(true);
        prepare_depths();
        REMAP_DUE.store(true, Relaxed);
        game_draw_screen::original();
        REMAP_DUE.store(false, Relaxed);
        bridge::software::draw_with_software(software);
        bridge::software::restore_states(&states);
    })
}

/// Draws with the game's mouse at the mouse's point of the 640 frame, the game's own cursor
/// with it. The game's mouse is the wide frame's point (or, just back from the original's look,
/// the 640 frame's until the window gives it again), so the cursor in the original's picture
/// sat half the extra width off the Mac's: a ghost in the fade over the wide frame, and a jump
/// of the cursor where the original's look takes over, until the game had the 640 frame's point.
fn at_narrow_mouse(draw: impl FnOnce()) {
    let mouse = (bridge::input::MOUSE_X.get(), bridge::input::MOUSE_Y.get());
    let (x, y) = crate::platform::mac::window::mouse_in_narrow().map_or_else(
        || {
            let half = (crate::platform::mac::display::shown_width().saturating_sub(crate::game::widescreen::NARROW) / 2) as i32;
            ((mouse.0 - half).clamp(0, crate::game::widescreen::NARROW as i32 - 1), mouse.1)
        },
        |(x, y)| (x as i32, y as i32),
    );
    bridge::input::MOUSE_X.set(x);
    bridge::input::MOUSE_Y.set(y);
    draw();
    bridge::input::MOUSE_X.set(mouse.0);
    bridge::input::MOUSE_Y.set(mouse.1);
}

/// Draws the moment again in the original's look, its Flip doing `twin` with the picture; false
/// when it could not be drawn.
fn draw_twin(twin: Twin) -> bool {
    if !prepare() {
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
    TWIN.store(true, Relaxed);
    at_narrow_mouse(|| crate::game::widescreen::as_original(draw_screen_as_original));
    TWIN.store(false, Relaxed);
    let drawn = crate::platform::ddraw::TWIN_PICTURE.lock().unwrap().take().is_none();
    let s = crate::state();
    s.ddraw.metal = metal;
    for (pixels, kept) in backs {
        bridge::software::put_back(pixels, &kept);
    }
    s.clock.rewind(clock);
    drawn
}

/// The location's depths in the original's look. The game measures a depth → Z table for the
/// renderer it draws with when a location loads (bridge::renderer::measure_zbuffer_depths), and
/// the background's and objects' depth pictures it writes every frame were made with it: with
/// the Direct3D table, written into the Software Renderer's depth copy, characters showed in front
/// of scenery. So the table is measured once more with the Software Renderer, and the depth copy
/// is turned from the one table's values into the other's (`remap`) once the frame's depths are
/// written (`unlock_depths`). Held: the measurement's arguments and the remap (None until the
/// original's look first draws on the location).
static DEPTHS: std::sync::Mutex<(Option<[u32; 6]>, Option<std::sync::Arc<Vec<u16>>>)> = std::sync::Mutex::new((None, None));

/// A location measured its depth table with these arguments (depth_calibration.rs): the original's
/// look measures its own the next time it draws.
pub fn new_depth_table(arguments: [u32; 6]) {
    *DEPTHS.lock().unwrap() = (Some(arguments), None);
}

/// For each value of the game's table (`own`), the Software Renderer's (`software`) at the same
/// depth: the tables go up with the depth, so a value maps to the software value of the first
/// depth that reaches it.
fn remap(own: &[u16], software: &[u16]) -> Vec<u16> {
    let mut out = vec![0u16; 0x1_0000];
    let mut depth = 0usize;
    for (z, value) in out.iter_mut().enumerate() {
        while depth + 1 < own.len() && (own[depth] as usize) < z {
            depth += 1;
        }
        *value = software[depth];
    }
    out
}

/// Called while the Software Renderer draws, before the frame: measures the Software Renderer's
/// table for the location if not yet done (the game's own is put back after).
fn prepare_depths() {
    let (arguments, made) = DEPTHS.lock().unwrap().clone();
    let (Some([at, scale_low, scale_high, offset_low, offset_high, last]), None) = (arguments, made) else { return };
    let bytes = bridge::renderer::DEPTH_TABLE_BYTES;
    let own = bridge::software::keep(at, bytes);
    bridge::renderer::measure_zbuffer_depths::original(at, scale_low, scale_high, offset_low, offset_high, last);
    let software = bridge::software::keep(at, bytes);
    bridge::software::put_back(at, &own);
    let words = |b: &[u8]| b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<u16>>();
    DEPTHS.lock().unwrap().1 = Some(std::sync::Arc::new(remap(&words(&own), &words(&software))));
}

/// Set for the drawing in the original's look (after `prepare_depths`), until the first
/// `unlock_depths` of the frame: the location's scenery has then written its depths (seen: the
/// frame unlocks twice, with the same depths).
static REMAP_DUE: AtomicBool = AtomicBool::new(false);

/// Entry hook on `unlock_depths`: in the original's look, once the location's scenery wrote its
/// depths, they are turned into the Software Renderer's units, once a frame.
pub fn depths_written() {
    if !REMAP_DUE.swap(false, Relaxed) {
        return;
    }
    if let Some(remap) = DEPTHS.lock().unwrap().1.clone() {
        bridge::software::remap_depth_copy(&remap);
    }

}

/// How long the switch between the looks fades.
const FADE_TIME: Duration = Duration::from_millis(400);

/// The switch between the looks under way: when it started (`Clock::now`), the original's
/// opacity then, and where it goes (1: the original's look, 0: the port's).
static FADE: std::sync::Mutex<Option<(Duration, f32, f32)>> = std::sync::Mutex::new(None);

/// Back from the original's look in the window, its picture stays whole this long before it
/// fades, over the port's first frames after the switch.
const RETURN_HOLD: Duration = Duration::from_millis(60);

/// The original's opacity now: 1 while it is shown, 0 while the port's is, between while fading.
/// The fade goes at one speed, the whole way in FADE_TIME: a fade turned back near its end takes
/// only the short way back (spread over the whole FADE_TIME, F1 pressed again and again left
/// the picture hanging between the looks).
fn opacity(now: Duration) -> f32 {
    match *FADE.lock().unwrap() {
        Some((start, from, to)) => from + (to - from).signum() * (now.saturating_sub(start).as_secs_f32() / FADE_TIME.as_secs_f32()).min((to - from).abs()),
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
    let mut start = now;
    if !to_original && live() {
        LIVE.store(false, Relaxed);
        RECTS_STALE.store(true, Relaxed);
        crate::state().ddraw.forget_painted();
        crate::game::widescreen::look_switched(false);
        crate::game::motion::camera::cut_next_drawing();
        start += RETURN_HOLD;
    }
    // The original draws the camera on the game's whole pixel, the port's look up to a pixel off
    // it (camera.rs): the port's picture goes onto it while the original's fades in.
    crate::game::motion::camera::settle_for_original(to_original);
    *FADE.lock().unwrap() = Some((start, from, if to_original { 1.0 } else { 0.0 }));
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
            RECTS_STALE.store(true, Relaxed);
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
    if !prepare() {
        return false;
    }
    let metal = crate::state().ddraw.metal.take();
    at_narrow_mouse(draw_screen_as_original);
    crate::state().ddraw.metal = metal;
    true
}
/// Hook on `battle_square_draw` (the battle's see-through squares: the move range, the overlays,
/// the battle modes'): in the original's look for a screenshot drawn in one steady pattern
/// (`stipple_opacity`).
pub fn square_draw(x: i32, y: i32, red: f32, green: f32, blue: f32, height: f32, flag: u32) -> bridge::Flow<()> {
    if !SHOT.load(Relaxed) {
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


/// The Software Renderer flag each texture's header was read with (`texture_load`).
static HEADERS: std::sync::Mutex<Option<std::collections::HashMap<u32, bool>>> = std::sync::Mutex::new(None);

/// Hook on `texture_load`: the loader reads a texture's header once, from the file of the
/// renderer that loads it first, and some textures have a software file of their own. A texture
/// first loaded by one renderer and then by the other in the original's look read the second
/// file's pixels by the first file's header and ran past its end, a fatal error (an attack's
/// effect after F1). So a header read with the other renderer is read again. A game that never
/// draws in the other renderer reads each header once, as the original.
pub fn texture_load(index: u32) -> bridge::Flow<()> {
    use bridge::{renderer::TEXTURE_SLOTS, software::drawing_with_software};
    let software = drawing_with_software();
    let mut headers = HEADERS.lock().unwrap();
    let headers = headers.get_or_insert_with(Default::default);
    if let Some(header) = TEXTURE_SLOTS.slot(index).get().and_then(|r| r.header().get())
        && header.read().get() != 0
        && headers.get(&index) != Some(&software)
    {
        header.read().set(0);
    }
    headers.insert(index, software);
    bridge::Flow::RunOriginal
}

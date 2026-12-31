//! behind_inventory.rs: the location goes on beside the inventory, where a wide frame had black
//! bars.
//!
//! **The original** draws the inventory as a screen of its own, 640×480, and neither ticks nor
//! draws the location meanwhile.
//!
//! **Here** each frame of the inventory in full screen first draws the location once more, as wide
//! as the screen, into a picture of its own (`draw`; render/renderer.rs, `begin_behind`), which the
//! window shows behind the inventory's 640 frame (`display::Behind`) without the interface: that is
//! only noted there (render/pictures.rs), so with an interface that is painted
//! (`--no-gpu-interface`) the bars stay. The inventory itself is drawn as ever, and its mouse is
//! its own.
//!
//! **What moves:** all that goes by the clock (light, mist, fire, dust). Of the location's tick only
//! what is for the eye runs (`tick`): animated scenery that loops, without its scripts, and the
//! characters that stand with nothing to do, by their own tick (`character_update`: their idle
//! animations). Nobody walks, fights or decides anything, and no script runs, as in the original.
//!
//! **The border** (`border`) at each side of the inventory is its own art: the metal edge of its bag's
//! frame, between two dark lines, with a soft shadow on the location.
//!
//! `--no-location-behind-inventory`: black bars.

use bridge::camera::CAMERA;
use bridge::characters::{Character, character_update};
use bridge::location::{BACKGROUND_SPRITE_PERIOD, BackgroundSprite, location_frame_thunk};
use bridge::program::{CURRENT_SCREEN, SCREEN_INVENTORY, SCREEN_LOCATION};
use bridge::world::objects;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, OnceLock};

use super::NARROW;
use crate::platform::mac::cursor::{Frame, guest_frame};
use crate::platform::mac::display::HEIGHT;
use crate::render::pictures::{Look, Picture, whole_look};
use crate::render::upscale_model::Kind;

/// Off with `--no-location-behind-inventory`.
pub static ON: AtomicBool = AtomicBool::new(true);

/// More objects than any location holds (a guard against a broken list).
const MOST_OBJECTS: usize = 10_000;

/// Whether the inventory is open and the location shows beside it.
fn showing() -> bool {
    ON.load(Relaxed) && CURRENT_SCREEN.get() == SCREEN_INVENTORY && super::enabled() && super::wanted() > NARROW && crate::state().ddraw.metal.is_some() && crate::render::pictures::interface_enabled()
}

/// Before the inventory's frame is drawn: the location's for behind it. `between_ticks` runs a
/// drawing with the frame's width and all that is blended between ticks set up for the screen
/// drawn (ui_mouse.rs).
pub fn draw(between_ticks: impl FnOnce(&dyn Fn())) {
    if !showing() || !crate::state().ddraw.begin_behind() {
        return;
    }
    CURRENT_SCREEN.set(SCREEN_LOCATION);
    between_ticks(&|| {
        location_frame_thunk::original();
        // While the frame is still as wide as the location's.
        crate::state().ddraw.end_behind();
    });
    CURRENT_SCREEN.set(SCREEN_INVENTORY);
    // The panel's layer and what else was noted belong to no frame shown.
    crate::platform::mac::display::clear_layer();
    crate::render::fonts::drop_drawn();
    crate::render::portraits::drop_drawn();
    crate::render::pictures::drop_drawn();
}

/// Around the drawing of a screen (`draw_screen`): the inventory's, which gives the camera's scale back
/// with its place clamped for the inventory's own 640 frame, leaves the location's camera where it
/// is. On a map zoomed to fit the wide frame it otherwise moved.
pub fn keep_camera(draw: impl FnOnce()) {
    let kept = (super::enabled() && CURRENT_SCREEN.get() == SCREEN_INVENTORY).then(|| (CAMERA.x().get(), CAMERA.y().get()));
    draw();
    if let Some((x, y)) = kept {
        CAMERA.x().set(x);
        CAMERA.y().set(y);
    }
}

/// Around the game's tick (`update`): in the inventory's, the location's animations go on.
pub fn tick(update: impl FnOnce()) {
    let open = showing();
    update();
    // Not on the tick that closes it: the location's own comes next.
    if !open || !showing() {
        return;
    }
    // The list first: a character's tick may add an effect to it.
    let all: Vec<_> = objects(MOST_OBJECTS).filter(|o| o.enabled().get() != 0 && o.deleted().get() == 0 && o.has_class()).collect();
    let (mut scenery, mut characters) = (0, 0);
    for object in all {
        if let Some(sprite) = object.as_looping_sprite() {
            next_frame(sprite);
            scenery += 1;
        } else if let Some(character) = object.as_character().filter(|c| idle(*c)) {
            character_update(character);
            characters += 1;
        }
    }
    if crate::state().log_camera {
        eprintln!("gorky17: widescreen: behind the inventory: a tick of {characters} idle characters and {scenery} looping scenery sprites");
    }
}

/// A tick of looping scenery's frame, as its own update counts it (`background_sprite_update`),
/// without the scripts that one runs.
fn next_frame(sprite: BackgroundSprite) {
    let (Some(frame), Some(rate), Some(set)) = (sprite.frame().get(), sprite.rate().get(), sprite.sprites().get()) else { return };
    let (period, frames) = (BACKGROUND_SPRITE_PERIOD.get(), set.frame_count().get());
    if period == 0 || frames == 0 {
        return;
    }
    let counted = sprite.counted().get().wrapping_add(rate.get());
    sprite.counted().set(counted % period);
    frame.set((frame.get() % frames + counted / period % frames) % frames);
}

/// Whether a character only stands there: no step queued or under way, no walk, no death, nothing held.
fn idle(c: Character) -> bool {
    c.action().get().is_none()
        && c.queue_read().get() == c.queue_write().get()
        && c.walk_playing().get() == 0
        && c.action_playing().get() == 0
        && c.away().get() == 0
        && c.fading().get() == 0
        && c.draw_state().get() == 0
}

/// The border's columns: a dark line, the metal edge's three, a dark line.
const BORDER: usize = 5;
/// The metal edge in the inventory's background (frame 0 of its sprites): its columns, and rows
/// where nothing else touches it.
const EDGE_COLUMNS: std::ops::Range<usize> = 8..11;
const EDGE_ROWS: std::ops::Range<usize> = 120..400;
/// The shadow beside the border, a column each, from it outwards: how dark.
const SHADOW: [f32; 5] = [0.55, 0.4, 0.27, 0.15, 0.06];

/// The border's picture, `HEIGHT` rows: the edge's rows, mirrored where they end.
fn border_look() -> Option<Arc<Look>> {
    static LOOK: OnceLock<Option<Arc<Look>>> = OnceLock::new();
    LOOK.get_or_init(|| {
        let art = guest_frame(crate::game::battle::portrait::inventory_sprites()?, 0)?;
        if art.width < EDGE_COLUMNS.end || art.height < EDGE_ROWS.end {
            return None;
        }
        let row = |y: usize| {
            let k = y % (2 * EDGE_ROWS.len());
            EDGE_ROWS.start + if k < EDGE_ROWS.len() { k } else { 2 * EDGE_ROWS.len() - 1 - k }
        };
        let pixels = (0..HEIGHT)
            .flat_map(|y| std::iter::once(Some(0)).chain(EDGE_COLUMNS.map(|x| art.pixels[row(y) * art.width + x]).collect::<Vec<_>>()).chain([Some(0)]))
            .collect();
        Some(Arc::new(whole_look(&Arc::new(Frame { width: BORDER, height: HEIGHT, pixels }), Kind::Interface)))
    })
    .clone()
}

/// The border at both sides of the inventory's frame, in its pixels, under all it draws.
pub fn border() -> Vec<Picture> {
    let Some(look) = border_look() else { return Vec::new() };
    let (wide, high, frame) = (BORDER as i32, HEIGHT as i32, NARROW as i32);
    let piece = |look: Option<Arc<Look>>, x: i32, w: i32, tint: [f32; 4]| Picture { look, part: [0, 0, w, high], x, y: 0, clip: [x, 0, x + w - 1, high - 1], tint, order: 0 };
    let shadows = SHADOW.iter().enumerate().flat_map(|(k, &dark)| {
        let k = k as i32;
        [-wide - 1 - k, frame + wide + k].map(|x| piece(None, x, 1, [0.0, 0.0, 0.0, dark]))
    });
    let edges = [-wide, frame].map(|x| piece(Some(look.clone()), x, wide, [1.0; 4]));
    shadows.chain(edges).collect()
}

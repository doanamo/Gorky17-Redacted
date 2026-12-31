//! background_plane.rs: the location's background, its colours and its depths, drawn on the GPU
//! from its whole map, which is uploaded and upscaled once, instead of the game's blits of the
//! view's part of it into the locked picture and Z-buffer every frame.
//!
//! **The original** (Runtime/Direct3D.md, "The location's background"): a location's background is one
//! picture of the whole map, or a .bkg's pieces, with a depth picture laid out the same way,
//! loaded with the location (`camera_load_background`) and never changed while it lasts. Every
//! frame `location_frame` locks the Z-buffer, blits the view's part of the depths
//! (`camera_draw_depths`) and lets the background sprites (.ba, .aba) overwrite them with their
//! own, then locks the picture, blits the colours (`camera_draw_background`) and draws the
//! sprites over them.
//!
//! **Here** (Direct3D on Metal, MetalFX filter): the renderer holds the map's colours upscaled by
//! MetalFX and its depths upscaled along them (`Renderer::background_map`), and draws both as the
//! camera sees them, between pixels and at any zoom (zoom.rs, `View`). The colour Lock is always
//! skipped (as if it failed: the game then skips everything in it), and the background sprites'
//! frames are drawn over the plane upscaled as the map (`draw_sprites`). The depth Lock is
//! skipped too unless a background sprite has depths of its own (.spz): then its blit is
//! skipped, and the sprites' depths, written into memory filled with a value they are told apart
//! from, are painted over the plane's at the Unlock, unless they were put into the map's (renderer/placed_sprites.rs).
//! The scenery's depths the shadow pass and its feet calibration read come from the map then
//! (`Renderer::scenery_values`, `scenery_depth`). F1's original look, the Software Renderer,
//! `--no-skip-empty-locks` and, while zoomed, `--no-sharp-zoom` keep the game's blits. So do the other filters and
//! `--no-upscale-whole-map`, unless the model makes the backgrounds finer (`neural-upscaled-backgrounds`): it needs the plane.

use std::hash::{Hash, Hasher};

use bridge::camera::{Camera, CAMERA, WHOLE_BACKGROUND};
use bridge::location::BackgroundSprite;
use bridge::sprites::SpriteSet;
use std::collections::HashMap;
use std::sync::atomic::Ordering;
use std::sync::{Arc, LazyLock, Mutex};

use crate::platform::mac::cursor::Frame as SpriteFrame;
use bridge::renderer::{Pixels, LOCK_FOR_LOCATION_DEPTHS};
use bridge::{Flow, GameStr};

use crate::render::deband;
use crate::render::full_colour::JpegTables;
use crate::render::renderer::placed_sprites::PlacedSprite;
use crate::render::renderer::{fill_picture, widen565, Mem, Renderer, PLANE_DEPTH_FILL};
use crate::render::upscale_model::Kind;
use crate::render::upscale_model::tiles::Source;
use crate::render::zoom::View;

/// Pixels sampled across a whole picture for its key (a grid this many a side).
const KEY_GRID: i32 = 64;

/// A frame the plane draws: the map as the camera sees it, inside a clip rectangle of the screen
/// (game pixels, inclusive).
struct Frame {
    view: View,
    clip: [i32; 4],
}

/// One of the camera's two pictures: the colours or the depths.
#[derive(Clone, Copy, PartialEq)]
enum Layer {
    Colours,
    Depths,
}

/// The camera's picture `layer`: its kind, whole picture, pieces and their pixels' start.
type Layout = (u32, Option<Pixels>, i32, Option<bridge::camera::BackgroundPieces>, Option<Pixels>);
fn layout(camera: Camera, layer: Layer) -> Layout {
    match layer {
        Layer::Colours => (camera.background_kind().get(), camera.background().get(), camera.background_piece_count().get(), camera.background_pieces().get(), camera.background_file().get()),
        Layer::Depths => (camera.depths_kind().get(), camera.depths().get(), camera.depth_piece_count().get(), camera.depth_pieces().get(), camera.depths_file().get()),
    }
}

/// The frame the plane draws now, and the renderer drawing it, if it may: the switch on or the model's backgrounds, Direct3D
/// on Metal (`Renderer::plane_wanted`), not drawing in the original's look, no row spans, a map (made now if
/// new).
fn frame() -> Option<(Frame, &'static mut Renderer)> {
    let s = crate::state();
    if !(s.upscale_whole_map || crate::render::upscale_model::draws(Kind::Backgrounds)) || crate::render::original_look::drawing() || crate::render::empty_locks::ORIGINAL_LOCKS.load(Ordering::Relaxed) {
        return None;
    }
    let camera = CAMERA;
    let view = View::now();
    let zoomed = view.zoom > 1.0;
    // Row spans clip the blits in a way not known.
    if (zoomed && s.software_zoom) || camera.row_spans().get() != 0 {
        return None;
    }
    let (w, h) = (camera.map_width().get(), camera.map_height().get());
    if w <= 0 || h <= 0 {
        return None;
    }
    let key = key(camera, w, h)?;
    // Zoomed, the camera's clip rectangle is the part of the unzoomed picture that fills the frame.
    let clip = if zoomed {
        [0, 0, crate::game::widescreen::active() as i32 - 1, 479]
    } else {
        [camera.clip_left().get(), camera.clip_top().get(), camera.clip_right().get(), camera.clip_bottom().get()]
    };
    let renderer = s.ddraw.metal.as_mut().filter(|r| r.plane_wanted())?;
    let size = (w as usize, h as usize);
    let colours = || map_colours(camera, w, h).map(|m| m.values.clone()).unwrap_or_else(|| Arc::new(picture(camera, w, h, Layer::Colours).iter().map(|&p| 0xff00_0000 | widen565(p)).collect()));
    if !renderer.background_map(key, size, colours, || Some(depths_part(camera, [0, 0, w, h]))) {
        return None;
    }
    Some((Frame { view, clip }, renderer))
}

/// The part of the map in view: left, top, right, bottom.
pub fn view() -> [i32; 4] {
    let view = View::now();
    let [[left, top], [right, bottom]] = [[0.0, 0.0], [crate::game::widescreen::active() as f32, 480.0]].map(|at| view.map_point(at));
    [left.floor() as i32, top.floor() as i32, right.ceil() as i32, bottom.ceil() as i32]
}

/// The render target's and its Z-buffer's memory.
fn target() -> Option<(Mem, Mem)> {
    match crate::state().ddraw.target_and_depth() {
        Some((t, Some(z))) => Some((t, z)),
        _ => None,
    }
}

/// The background sprites (.ba, .aba) that draw this frame, in the game's order.
pub fn sprites() -> impl Iterator<Item = BackgroundSprite> {
    bridge::world::objects(4096).filter(|o| o.enabled().get() != 0).filter_map(|o| o.as_background_sprite())
}

/// True when a background sprite writes depths of its own this frame: then the Z-buffer's Lock
/// stays, for it.
fn sprites_have_depths() -> bool {
    sprites().any(has_depths)
}

/// Whether a background sprite has depths of its own: its depths' set, or made for it (the port's boards).
fn has_depths(sprite: BackgroundSprite) -> bool {
    let boards = || Some(crate::render::sprite_depths::boards::are(sprite.sprites().get()?, [sprite.x().get()?.get(), sprite.y().get()?.get()]));
    sprite.depth_sprites().get().is_some_and(|set| set.frame_count().get() > 0) || boards() == Some(true)
}

/// Hook on `lock_depths`: location_frame's depth pass, with the plane's depths drawn instead of
/// the blit's. Skipped (false, as if it failed) when no background sprite writes depths after
/// the blit; otherwise the Lock is taken for them and `draw_depths` draws the plane.
pub fn lock_depths(_pointer: u32, _pitch: u32, _flag: u32) -> Flow<bool> {
    if bridge::caller() != LOCK_FOR_LOCATION_DEPTHS {
        return Flow::RunOriginal;
    }
    let Some(((f, renderer), (t, z))) = frame().zip(target()) else {
        if let Some(r) = crate::state().ddraw.metal.as_mut() {
            r.plane_off();
        }
        return Flow::RunOriginal;
    };
    if sprites_have_depths() {
        return Flow::RunOriginal;
    }
    if renderer.plane_depths(t, z, f.view, f.clip, false, Some(&[])) {
        Flow::Done(false)
    } else {
        renderer.plane_off();
        Flow::RunOriginal
    }
}

/// Hook on `camera_draw_depths`, in a Z-buffer Lock taken for the background sprites: the
/// plane's depths instead of the blit's. Zoomed, the sprites write into the camera's zoom buffer,
/// which the game then stretches into the Z-buffer: it is filled as the Z-buffer is, so there too
/// only their depths differ.
pub fn draw_depths(camera: Camera) -> Flow {
    let Some(((f, renderer), (t, z))) = frame().zip(target()) else { return Flow::RunOriginal };
    if !renderer.is_locked(z) {
        return Flow::RunOriginal;
    }
    if renderer.plane_depths(t, z, f.view, f.clip, true, placed_sprites().as_deref()) {
        if let Some(buffer) = camera.target().get().filter(|_| camera.drawing_zoomed().get()) {
            fill_picture(buffer.address(), camera.pitch().get(), PLANE_DEPTH_FILL);
        }
        // The blit's MMX copies leave the x87 stack emptied: so does the plane.
        bridge::emms();
        Flow::Done(())
    } else {
        renderer.plane_off();
        Flow::RunOriginal
    }
}

/// The background sprites that write depths this frame, as they show; None if one can't be had.
fn placed_sprites() -> Option<Vec<PlacedSprite>> {
    sprites().filter(|s| has_depths(*s) && s.hidden().get() == 0).map(|sprite| {
        let (set, index) = (sprite.sprites().get()?, sprite.frame().get()?.get());
        let at = [sprite.x().get()?.get(), sprite.y().get()?.get()];
        let depths = crate::render::sprite_depths::depths(Some(set), sprite.depth_sprites().get(), index, at)?;
        let frame = crate::platform::mac::cursor::guest_frame(set, index)?;
        let key = crate::render::pictures::plain(&frame).key;
        let (key, wide) = sprite_colours(&frame, key, at).map_or((key, None), |(key, wide)| (key, Some(wide)));
        Some(PlacedSprite { frame, key, at, wide, finer: crate::render::finer_frames::shown((sprite, set), index), depths })
    }).collect()
}

/// empty_locks.rs, at location_frame's colour Lock: true when the Lock is skipped because the
/// plane draws the background's colours, and the background sprites over them.
pub fn skip_colour_lock() -> bool {
    let Some(((f, renderer), (t, z))) = frame().zip(target()) else { return false };
    if !renderer.plane_colours(t, Some(z), f.view, f.clip) {
        return false;
    }
    crate::render::upscale_model::soon::look(view());
    for sprite in sprites() {
        draw_sprite(sprite, renderer, (t, z), &f);
    }
    crate::render::scorch::draw(renderer, t, z, f.view, f.clip);
    crate::render::blood::draw(renderer, t, z, f.view, f.clip);
    true
}

/// A background sprite's animation as drawn: the frame it shows and the one before, each with its
/// look's key and the map point of its corner, and how many draws each lasted.
struct Animation {
    index: u32,
    now: Shown,
    before: Option<(u32, Shown)>,
    /// Draws since its frame changed, and the draws the frame before lasted (0: not known).
    since: u32,
    period: u32,
}

type Shown = (Arc<SpriteFrame>, u64, [i32; 2], Option<Arc<Vec<u32>>>);

/// The background sprites' animations, by sprite and sprite set (a location's objects may be
/// made again at the same addresses).
static ANIMATIONS: LazyLock<Mutex<HashMap<(BackgroundSprite, SpriteSet), Animation>>> = LazyLock::new(Default::default);

/// At most this many animations are followed; past it they all start again.
const MAX_ANIMATIONS: usize = 512;

/// A background sprite's frame, unless hidden, over the plane just drawn, upscaled as the map is
/// (`Renderer::plane_sprite`), as `background_sprite_draw` draws it sharp into memory. With
/// `smooth-scenery-animation` it is crossfaded from the frame before over as many draws as that
/// frame lasted (`fade`): the game steps the animation slower than the frames are drawn.
fn draw_sprite(sprite: BackgroundSprite, renderer: &mut Renderer, (t, z): (Mem, Mem), f: &Frame) {
    if sprite.hidden().get() != 0 {
        return;
    }
    let (Some(set), Some(x), Some(y), Some(index)) = (sprite.sprites().get(), sprite.x().get(), sprite.y().get(), sprite.frame().get()) else { return };
    let index = index.get();
    let Some(frame) = crate::platform::mac::cursor::guest_frame(set, index) else { return };
    let key = crate::render::pictures::plain(&frame).key;
    let at = [x.get(), y.get()];
    let (key, wide) = match sprite_colours(&frame, key, at) {
        Some((key, wide)) => (key, Some(wide)),
        None => (key, None),
    };
    let now: Shown = (frame, key, at, wide);
    let (before, weight) = if crate::state().smooth_scenery_animation {
        let mut all = ANIMATIONS.lock().unwrap();
        if all.len() >= MAX_ANIMATIONS {
            all.clear();
        }
        let a = all.entry((sprite, set)).or_insert_with(|| Animation { index, now: now.clone(), before: None, since: 0, period: 0 });
        if a.index != index {
            let last = std::mem::replace(&mut a.now, now.clone());
            a.before = Some((a.index, last));
            a.index = index;
            a.period = a.since;
            a.since = 0;
        }
        a.now = now.clone();
        let w = fade(a.since, a.period);
        a.since = a.since.saturating_add(1);
        (a.before.clone().filter(|_| w < 1.0), w)
    } else {
        (None, 1.0)
    };
    let (index_before, before) = before.unwrap_or_else(|| (index, now.clone()));
    let size = &now.0;
    let on_finer = renderer.map_is_finer([at[0], at[1], at[0] + size.width as i32, at[1] + size.height as i32]);
    let finer = finer_frames(sprite, set, [index, index_before], at, on_finer);
    renderer.plane_sprite(t, Some(z), [layer(&now), layer(&before)], weight, finer, f.view, f.clip);
}

/// The model's pictures of a background sprite's frames `numbers`, and their weight (finer_frames.rs).
fn finer_frames(sprite: BackgroundSprite, set: SpriteSet, numbers: [u32; 2], at: [i32; 2], map_ready: bool) -> Option<([crate::render::upscale_model::finer::Texture; 2], f32)> {
    if !crate::render::upscale_model::on(Kind::AnimatedScenery) {
        return None;
    }
    let camera = CAMERA;
    let size = (camera.map_width().get(), camera.map_height().get());
    let map = map_colours(camera, size.0, size.1)?;
    let frame = |number: u32| {
        let frame = crate::platform::mac::cursor::guest_frame(set, number)?;
        let (_, colours) = sprite_colours(&frame, crate::render::pictures::plain(&frame).key, at)?;
        Some(((frame.width, frame.height), colours))
    };
    let on = crate::render::finer_frames::Map { key: map.key, size: (map.width, map.values.len() / map.width.max(1)), colours: &map.values };
    crate::render::finer_frames::textures((sprite, set), numbers, at, on, map_ready, frame)
}

/// Everything the model makes finer of the location loaded now: its map, then every frame of its animated scenery (hidden
/// objects' too: any may show later), as they are asked for when they are drawn, those of an object as one set.
pub fn model_sources() -> Vec<(Kind, String, Source, u32)> {
    let camera = CAMERA;
    let (w, h) = (camera.map_width().get(), camera.map_height().get());
    let Some(map) = (w > 0 && h > 0).then(|| map_colours(camera, w, h)).flatten() else { return Vec::new() };
    let size = (w as usize, h as usize);
    let mut all = vec![(Kind::Backgrounds, crate::render::scenery_pictures::map_name(), Source { picture: map.values.clone(), size, part: None }, 0)];
    for sprite in bridge::world::objects(4096).filter_map(|o| o.as_background_sprite()) {
        let (Some(set), Some(x), Some(y)) = (sprite.sprites().get(), sprite.x().get(), sprite.y().get()) else { continue };
        let (at, number) = ([x.get(), y.get()], crate::render::upscale_model::finer::next_set());
        for index in 0..set.frame_count().get() {
            let Some(frame) = crate::platform::mac::cursor::guest_frame(set, index) else { continue };
            let Some((_, colours)) = sprite_colours(&frame, crate::render::pictures::plain(&frame).key, at) else { continue };
            let part = Some((at, (frame.width, frame.height), colours));
            all.push((Kind::AnimatedScenery, crate::render::finer_frames::FRAME.into(), Source { picture: map.values.clone(), size, part }, number));
        }
    }
    all
}

/// A frame shown, as the renderer takes it.
fn layer((frame, key, at, wide): &Shown) -> (&SpriteFrame, u64, [i32; 2], Option<&[u32]>) {
    (frame, *key, *at, wide.as_deref().map(|v| v.as_slice()))
}

/// Each animated scenery frame's colours as drawn, by its look's key, its map point and the map's.
static SPRITE_COLOURS: LazyLock<Mutex<HashMap<(u64, [i32; 2], u64), Arc<Vec<u32>>>>> = LazyLock::new(Default::default);

/// With `full-colour`: the colours of a background sprite's `frame` (look `key`) drawn with its
/// corner at map point `at`, and a key for them. A pixel that is still the map's under it takes
/// the map's colour (`colours`), so the frame meets the map without a seam; its own pixels,
/// known only in 565, are smoothed within their steps (deband.rs), with the map's colours
/// where the frame is transparent. Made once per frame picture and place.
fn sprite_colours(frame: &SpriteFrame, key: u64, at: [i32; 2]) -> Option<(u64, Arc<Vec<u32>>)> {
    if !crate::state().full_colour || frame.width == 0 || frame.height == 0 {
        return None;
    }
    let camera = CAMERA;
    let map = map_colours(camera, camera.map_width().get(), camera.map_height().get())?;
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    (key, at, map.key).hash(&mut hash);
    let combined = hash.finish();
    let mut all = SPRITE_COLOURS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(wide) = all.get(&(key, at, map.key)) {
        return Some((combined, wide.clone()));
    }
    if all.len() >= MAX_ANIMATIONS {
        all.clear();
    }
    let wide = Arc::new(map.under(frame, at, deband::THREADS)?);
    all.insert((key, at, map.key), wide.clone());
    Some((combined, wide))
}

/// The weight of an animation's frame now against the one before, `since` draws after it
/// came, when the frame before lasted `period` draws (0: not known): from one draw's share up
/// to whole on its last draw, as long as the frame before lasted; whole at once when not known.
fn fade(since: u32, period: u32) -> f32 {
    if period == 0 { 1.0 } else { ((since + 1) as f32 / period as f32).min(1.0) }
}

/// The scenery's depth at game pixel (`x`, `y`) as the game's Z-buffer `z` would hold it this
/// frame (render/shadows/map.rs: the shadows' feet).
pub fn scenery_depth(z: &Mem, x: u32, y: u32) -> u16 {
    match crate::state().ddraw.metal.as_ref() {
        Some(r) => r.scenery_depth(z, x, y),
        None => z.depth(x, y),
    }
}

/// What the camera says of its background: the map's size and its two pictures' layouts.
type Shape = (i32, i32, Layout, Layout);

/// The key of the background loaded now and the shape it was worked out for; none after a load.
static KEY: Mutex<Option<(Shape, u64)>> = Mutex::new(None);

/// `camera_load_background`, the only place the background changes: its key is worked out anew at
/// the next use. Forgotten after the load, not before, so that a key asked for meanwhile (pictures
/// half loaded) doesn't stay.
pub fn load(this: Camera, name: Option<GameStr>, a: u32) -> Flow<u32> {
    let result = bridge::camera::camera_load_background::original(this, name, a);
    *KEY.lock().unwrap_or_else(|e| e.into_inner()) = None;
    let loaded = name.map(|n| n.to_bytes()).unwrap_or_default();
    crate::render::ground::background_loaded(&loaded);
    crate::render::sprite_depths::background_loaded();
    crate::render::shadows::ramps::background_loaded();
    crate::render::clouds::background_loaded(&loaded);
    crate::render::scenery_pictures::background_loaded(&loaded);
    crate::render::mist::background_loaded(&loaded);
    crate::render::dust::background_loaded(&loaded);
    crate::render::depth_of_field::background_loaded();
    Flow::Done(result)
}

/// The key for the background as loaded now, worked out once per load (`sampled_key`). None
/// without colours.
fn key(camera: Camera, w: i32, h: i32) -> Option<u64> {
    let shape = (w, h, layout(camera, Layer::Colours), layout(camera, Layer::Depths));
    let mut known = KEY.lock().unwrap_or_else(|e| e.into_inner());
    // The shape is compared too: cheap, and right even if the fields change without a load.
    if let Some((_, key)) = known.filter(|(of, _)| *of == shape) {
        return Some(key);
    }
    let key = sampled_key(camera, w, h)?;
    *known = Some((shape, key));
    Some(key)
}

/// A key for the background as loaded now: its two pictures' layouts, and pixels sampled across
/// them (a new location can reuse the memory of the last). None without colours.
fn sampled_key(camera: Camera, w: i32, h: i32) -> Option<u64> {
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    (w, h).hash(&mut hash);
    let sample = |p: Pixels, hash: &mut std::collections::hash_map::DefaultHasher| p.with_slice(1, |s| s.first().copied()).hash(hash);
    for which in [Layer::Colours, Layer::Depths] {
        let (kind, whole, count, pieces, file) = layout(camera, which);
        kind.hash(&mut hash);
        if kind == WHOLE_BACKGROUND {
            match whole {
                Some(picture) => {
                    for gy in 0..KEY_GRID {
                        for gx in 0..KEY_GRID {
                            let (x, y) = (gx * (w - 1) / (KEY_GRID - 1), gy * (h - 1) / (KEY_GRID - 1));
                            sample(picture.offset(y * w + x), &mut hash);
                        }
                    }
                }
                None if which == Layer::Colours => return None,
                None => {}
            }
            continue;
        }
        match (pieces, file) {
            (Some(pieces), Some(file)) if count > 0 => {
                for i in 0..count as u32 {
                    let p = pieces.piece(i);
                    let (pw, ph, offset) = (p.width().get(), p.height().get(), p.offset().get());
                    (p.x().get(), p.y().get(), pw, ph, offset).hash(&mut hash);
                    let start = file.bytes(offset as i32);
                    for k in 0..8 {
                        sample(start.offset((k * (ph - 1) / 7) * pw + k * (pw - 1) / 7), &mut hash);
                    }
                }
            }
            _ if which == Layer::Colours => return None,
            _ => {}
        }
    }
    Some(hash.finish())
}

/// The location's map for the scenery's light (scenery_light.rs): its key (`key`), width and
/// height.
pub fn map_for_light() -> Option<(u64, usize, usize)> {
    let camera = CAMERA;
    let (w, h) = (camera.map_width().get(), camera.map_height().get());
    if w <= 0 || h <= 0 {
        return None;
    }
    Some((key(camera, w, h)?, w as usize, h as usize))
}

/// The part `rect` of the map (left, top, right, bottom in map pixels, the ends exclusive,
/// inside it), read from the game's memory: its colours (565) and depths (the Z-buffer's 16
/// bits, `u16::MAX` where it has none), the port's boards whole (sprite_depths/boards.rs).
pub fn map_part(rect: [usize; 4]) -> (Vec<u16>, Vec<u16>) {
    let rect = rect.map(|v| v as i32);
    (part(CAMERA, rect, Layer::Colours), depths_part(CAMERA, rect))
}

/// The map's colours as the port draws them (0xAARRGGBB, opaque) and the 565 picture they stand
/// for, made once per map (`key`): see `colours`, `finish`.
pub struct MapColours {
    key: u64,
    width: usize,
    pixels: Vec<u16>,
    values: Arc<Vec<u32>>,
}

impl MapColours {
    /// Those of a map read from its file (upscale_model/location_files.rs), on the calling thread alone: a JPEG's `decoded`
    /// colours (0xffRRGGBB).
    pub fn of_jpeg(size: (usize, usize), mut decoded: Vec<u32>, tables: Option<JpegTables>) -> MapColours {
        let pixels: Vec<u16> = decoded.iter().map(|&v| crate::render::full_colour::narrow(v)).collect();
        if !crate::state().full_colour {
            return MapColours::of_565(size, pixels);
        }
        let known = decoded.len();
        finish(&mut decoded, size, known, tables, 1);
        MapColours { key: 0, width: size.0, pixels, values: Arc::new(decoded) }
    }

    /// The same of a .bkg's.
    pub fn of_565(size: (usize, usize), pixels: Vec<u16>) -> MapColours {
        let full_colour = crate::state().full_colour;
        let mut values: Vec<u32> = pixels.iter().map(|&p| if full_colour { 0xfe00_0000 } else { 0xff00_0000 } | widen565(p)).collect();
        if full_colour {
            finish(&mut values, size, 0, None, 1);
        }
        MapColours { key: 0, width: size.0, pixels, values: Arc::new(values) }
    }

    pub fn size(&self) -> (usize, usize) {
        (self.width, self.pixels.len() / self.width.max(1))
    }

    pub fn values(&self) -> &Arc<Vec<u32>> {
        &self.values
    }

    /// The colours of a background sprite's `frame` on this map (`sprite_colours`), on `threads` threads. None without `full-colour`.
    pub fn under(&self, frame: &SpriteFrame, at: [i32; 2], threads: usize) -> Option<Vec<u32>> {
        if !crate::state().full_colour || frame.width == 0 || frame.height == 0 {
            return None;
        }
        let (w, h) = (frame.width, frame.height);
        let mut values = Vec::with_capacity(w * h);
        let mut rough = Vec::with_capacity(w * h);
        for (i, p) in frame.pixels.iter().enumerate() {
            let (mx, my) = (at[0] + (i % w) as i32, at[1] + (i / w) as i32);
            let (v, r) = match p {
                Some(p) => match self.at(mx, my, *p) {
                    Some(v) => (v, false),
                    None => (0xfe00_0000 | widen565(*p), true),
                },
                None => (self.value(mx, my).unwrap_or(0xff00_0000), false),
            };
            values.push(v);
            rough.push(r);
        }
        deband::deband(&mut values, &rough, w, h, threads);
        Some(values)
    }

    /// The colour drawn for the map pixel at (`x`, `y`) if it is still `p` (565), else none.
    fn at(&self, x: i32, y: i32, p: u16) -> Option<u32> {
        if x < 0 || y < 0 || x as usize >= self.width {
            return None;
        }
        let i = y as usize * self.width + x as usize;
        (self.pixels.get(i) == Some(&p)).then(|| self.values[i])
    }

    /// The colour drawn for the map pixel at (`x`, `y`), if inside.
    fn value(&self, x: i32, y: i32) -> Option<u32> {
        if x < 0 || y < 0 || x as usize >= self.width {
            return None;
        }
        self.values.get(y as usize * self.width + x as usize).copied()
    }
}

static MAP_COLOURS: Mutex<Option<Arc<MapColours>>> = Mutex::new(None);

/// The current map's colours (`colours`), made now if new.
fn map_colours(camera: Camera, w: i32, h: i32) -> Option<Arc<MapColours>> {
    let key = key(camera, w, h)?;
    let mut cache = MAP_COLOURS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(m) = cache.as_ref().filter(|m| m.key == key && m.pixels.len() == (w * h) as usize) {
        return Some(m.clone());
    }
    *cache = None;
    let pixels = picture(camera, w, h, Layer::Colours);
    let values = colours(camera, w, h, &pixels);
    let m = Arc::new(MapColours { key, width: w as usize, pixels, values: Arc::new(values) });
    *cache = Some(m.clone());
    Some(m)
}

/// The colours of the map `pixels` (`w` × `h`, 565): without `full-colour`, widened. With it, a
/// JPEG's 8-bit colours where they were seen (full_colour.rs), deblocked when all were
/// (`deblock-scenery`, deblock.rs); the pixels known only in 565 (a .bkg's all) smoothed within
/// their steps (deband.rs).
fn colours(camera: Camera, w: i32, h: i32, pixels: &[u16]) -> Vec<u32> {
    let s = crate::state();
    if !s.full_colour {
        return pixels.iter().map(|&p| 0xff00_0000 | widen565(p)).collect();
    }
    let started = std::time::Instant::now();
    // Alpha 0xfe: known only in 565 so far; `refine` makes what it finds opaque.
    let mut out: Vec<u32> = pixels.iter().map(|&p| 0xfe00_0000 | widen565(p)).collect();
    let (mut full, mut tables) = (0, None);
    if let (WHOLE_BACKGROUND, Some(whole)) = (camera.background_kind().get(), camera.background().get()) {
        // Rows `w` pixels apart, as the JPEG loader wrote them.
        full = crate::render::full_colour::refine(whole.address(), pixels, &mut out);
        tables = crate::render::full_colour::jpeg_tables(whole.address()).map(|(_, t)| t);
    }
    let how = finish(&mut out, (w as usize, h as usize), full, tables, deband::THREADS);
    if s.log_bridge {
        eprintln!("bridge: background map {w}x{h}: {how}, in {:.1?}", started.elapsed());
    }
    out
}

/// The map's colours `out` with `full-colour`, `full` of them a JPEG's 8-bit ones (alpha 0xff), made what is drawn, on `threads` threads: what was done.
fn finish(out: &mut [u32], (w, h): (usize, usize), full: usize, tables: Option<JpegTables>, threads: usize) -> String {
    let mut how = format!("{full} pixels in the JPEG's 8-bit colours");
    // A lossless-quality file (every step 1) leaves nothing to fill in.
    if let Some(t) = tables.filter(|t| crate::state().deblock_scenery && full == out.len() && !t.luma.iter().chain(&t.chroma).all(|&q| q <= 1)) {
        crate::render::deblock::deblock(out, w, h, &t, threads);
        how += &format!(", deblocked (luma DC step {}, {} chroma)", t.luma[0], if t.half_chroma { "4:2:0" } else { "full" });
    }
    let rough: Vec<bool> = out.iter().map(|&v| v >> 24 != 0xff).collect();
    deband::deband(out, &rough, w, h, threads);
    how + &format!(", {} pixels smoothed", rough.iter().filter(|&&r| r).count())
}

/// For the zoom's stretch (ddraw.rs), where the plane isn't used: what puts the map's colours (`colours`) into the zoom
/// buffer's row `y` from column `x` (its `pixels`, `out` their values), which the game blitted
/// there from the map moved by the camera's position (`camera_blit`), where a pixel is still
/// the map's. Looked up once per stretch.
pub fn zoom_wide() -> impl Fn(usize, usize, &[u16], &mut [u32]) {
    let camera = CAMERA;
    let (w, h) = (camera.map_width().get(), camera.map_height().get());
    let (cx, cy) = (camera.x().get(), camera.y().get());
    let map = (crate::state().full_colour && w > 0 && h > 0).then(|| map_colours(camera, w, h)).flatten();
    move |y, x, pixels, out| {
        let Some(map) = &map else { return };
        let (mx, my) = (cx + x as i32, cy + y as i32);
        for (k, (o, &p)) in out.iter_mut().zip(pixels).enumerate() {
            if let Some(v) = map.at(mx + k as i32, my, p) {
                *o = v;
            }
        }
    }
}

/// The camera's picture `which` of the whole map, `w` × `h` 16-bit values (colours black, depths
/// the farthest where no piece lies).
fn picture(camera: Camera, w: i32, h: i32, which: Layer) -> Vec<u16> {
    part(camera, [0, 0, w, h], which)
}

/// The map's depths in `rect` (as `part`), the port's boards whole as in its colours (sprite_depths/boards.rs).
fn depths_part(camera: Camera, rect: [i32; 4]) -> Vec<u16> {
    let mut depths = part(camera, rect, Layer::Depths);
    crate::render::sprite_depths::boards::mend(&mut depths, rect, |rect| part(camera, rect, Layer::Depths));
    depths
}

/// The part `rect` (left, top, right, bottom, the ends exclusive, inside the map) of the
/// camera's picture `which`, as `picture`.
fn part(camera: Camera, rect: [i32; 4], which: Layer) -> Vec<u16> {
    let [left, top, right, bottom] = rect;
    let across = (right - left) as usize;
    let empty = if which == Layer::Colours { 0 } else { u16::MAX };
    let mut out = vec![empty; across * (bottom - top) as usize];
    // A picture of `pw` × `ph` values from `start`, its corner at map point (`x`, `y`).
    let mut copy = |start: Pixels, x: i32, y: i32, pw: i32, ph: i32| {
        let (x0, x1) = (x.max(left), (x + pw).min(right));
        if x0 >= x1 {
            return;
        }
        for my in y.max(top)..(y + ph).min(bottom) {
            let o = (my - top) as usize * across + (x0 - left) as usize;
            start.offset((my - y) * pw + (x0 - x)).with_slice((x1 - x0) as usize, |s| out[o..o + s.len()].copy_from_slice(s));
        }
    };
    let (kind, whole, count, pieces, file) = layout(camera, which);
    if kind == WHOLE_BACKGROUND {
        if let Some(picture) = whole {
            copy(picture, 0, 0, camera.map_width().get(), camera.map_height().get());
        }
    } else if let (Some(pieces), Some(file)) = (pieces, file) {
        for i in 0..count.max(0) as u32 {
            let p = pieces.piece(i);
            copy(file.bytes(p.offset().get() as i32), p.x().get(), p.y().get(), p.width().get(), p.height().get());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::fade;

    #[test]
    fn a_frame_fades_in_over_as_many_draws_as_the_last_lasted() {
        assert_eq!(fade(0, 0), 1.0);
        assert_eq!(fade(0, 4), 0.25);
        assert_eq!(fade(3, 4), 1.0);
        assert_eq!(fade(9, 4), 1.0);
    }
}

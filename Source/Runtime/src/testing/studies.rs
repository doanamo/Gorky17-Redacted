//! Studies: options that look into the running game and print or save what they
//! find; they change nothing. Those that look at guest memory by its addresses are the bridge's
//! (`bridge::study`: `--find-pixels`, `--save-globals`, `--log-shadow`'s blocks); the options are
//! parsed here.
//!
//! `--find-pixels X,Y,LENGTH@FRAME`: where the game keeps the pictures it copies to the screen.
//! At that flipped frame, the run of LENGTH pixels at (X, Y) of the finished picture is searched
//! for in guest memory (the heaps, outside the screen's own surfaces); the distance to the row
//! below, if found within 64 KB, is the row length of the picture it was copied from, so a hit
//! with a row length means the screen got those pixels one to one (no scaling), and the row
//! length tells how wide that picture is. Prints `gorky17: find-pixels: …` lines and goes on.

use bridge::battle::{GAME_OVER_MODE, VICTORY_MODE, game_over_start, victory_start};
use bridge::camera::{CAMERA, VIEW_3D, VIEW_SCALES};
use bridge::canvas::get_string;
use bridge::heroes::{ACTIVE_HERO, PARTY, hero_add_experience, hero_level_experience};
use bridge::items::{AREA_SHAPE_TILES, Item};
use bridge::location::{DRAWING_OBJECT, PANORAMA_HEIGHT, PANORAMA_ON};
use bridge::characters::Character;
use bridge::models::{Animation, MeshFaces, PERSPECTIVE, PERSPECTIVE_SCALE};
use bridge::program::CURRENT_SCREEN;
use bridge::renderer::{PROJECTION_FAR, PROJECTION_HEIGHT, PROJECTION_NEAR, PROJECTION_WIDTH, RENDER_DEVICE, VIEW_CENTRE_X, VIEW_SCALE_X};
use bridge::shadows::{SHADOW_CASTERS, SHADOW_SETTING};
use bridge::world::{Point, WorldObject, objects};
use bridge::{GameStr, Var, place};

/// The parsed option: x, y, length, frame.
pub fn parse(text: &str) -> Option<(u32, u32, u32, u32)> {
    let (run, frame) = text.split_once('@')?;
    let v: Vec<u32> = run.split(',').map(|p| p.trim().parse().ok()).collect::<Option<_>>()?;
    let frame: u32 = frame.trim().parse().ok()?;
    (v.len() == 3 && v[2] > 0).then(|| (v[0], v[1], v[2], frame))
}

/// `--save-globals FIRST-LAST:FOLDER`: the game's global variables (the exe's `.data` section)
/// saved at every flipped frame from FIRST to LAST as FOLDER/globals_NNNNNN.bin, for finding
/// variables by how they change (Tools/Analysis/Scripts/FindCamera.py; `bridge::study`).
pub fn parse_globals(text: &str) -> Option<(u32, u32, std::path::PathBuf)> {
    let (frames, folder) = text.split_once(':')?;
    let (first, last) = frames.split_once('-')?;
    Some((first.trim().parse().ok()?, last.trim().parse().ok()?, std::path::PathBuf::from(folder)))
}

/// The parsed `--dump-items FRAME[,FRAME...]`.
pub fn parse_frames(text: &str) -> Vec<u32> {
    text.split(',').filter_map(|f| f.trim().parse().ok()).collect()
}

/// `--victory FRAME`: a battle won, as the game's debug key F7 does (`victory_start` on the
/// victory mode): the heroes' victory animation and music, then the battle summary, to see them
/// in repros.
pub fn victory() {
    victory_start(VICTORY_MODE);
    eprintln!("gorky17: victory: started");
}

/// `--game-over FRAME`: the game over screen started as the game's debug key does
/// (`game_over_start` on the game over mode), to see it in repros.
pub fn game_over() {
    game_over_start(GAME_OVER_MODE);
    eprintln!("gorky17: game over: started");
}

/// `--panorama FRAME`: the cutscene letterbox (the scriptlet command PANORAMA_ON) turned on, to
/// see its bars in repros; the bars' height (the setting gui_panorama_height) left as it is.
pub fn panorama() {
    PANORAMA_ON.set(1);
    eprintln!("gorky17: panorama: on, bars {} rows", PANORAMA_HEIGHT.get());
}

/// `--level-up FRAME`: the active hero gains a level the game's own way, to see the level-up
/// screen in repros: just enough pending experience for the next level (`hero_level_experience`
/// of its level, less its experience), then `hero_add_experience`, which opens the stats popup
/// as a mode with 5 points to spend (`stats_popup_open`).
pub fn level_up() {
    let Some(hero) = ACTIVE_HERO.get() else {
        eprintln!("gorky17: level-up: no active hero");
        return;
    };
    let (Some(experience), Some(level)) = (hero.experience().get_checked(), hero.level().get_checked()) else { return };
    let needed = hero_level_experience(hero, level.get());
    let have = experience.get();
    hero.pending_experience().set(needed.saturating_sub(have) + 1);
    hero_add_experience(hero);
    eprintln!("gorky17: level-up: hero {:#x} level {} experience {have} -> {} (needed {needed})", place(hero), level.get(), experience.get());
}

/// x, y, z of a position, for the logs.
fn position(p: &[Var<f32>]) -> String {
    format!("{:.0},{:.0},{:.0}", p[0].get(), p[1].get(), p[2].get())
}

/// A string for the logs (at most 40 bytes), `<0x0>` for none.
fn text(s: Option<GameStr>) -> String {
    s.map_or("<0x0>".into(), |s| String::from_utf8_lossy(&s.to_bytes().into_iter().take(40).collect::<Vec<u8>>()).into_owned())
}

/// `--dump-reach`: lists every weapon's reach pattern (`Item::reach_step`): its object name, owner
/// (and whether an object of that name is a hero),
/// its attack kind and damage, the efficiencies (percent) at each range distance (the larger of the x
/// and y steps), its effective range (the farthest distance at its best efficiency) and its full
/// reach, and before that line its steps (offset, line, hit shape) and the tiles of its four hit
/// shapes (`Item::area_tile`), on a `gorky17: reach shapes frame N:` line. Prints `gorky17: reach frame N:` lines and goes on.
pub fn dump_reach(frame: u32) {
    for item in objects(5000).filter_map(|object| object.as_item()) {
        if item.weapon() == 0 || item.reach_step_count().get() <= 0 {
            continue;
        }
        let mut by_distance: std::collections::BTreeMap<i32, std::collections::BTreeSet<u8>> = Default::default();
        for step in (0..item.reach_step_count().get().min(1000) as u32).map(|i| item.reach_step(i)) {
            if step.line().get() != -1 {
                let distance = (step.dx().get() as i32).abs().max((step.dy().get() as i32).abs());
                by_distance.entry(distance).or_default().insert(step.efficiency().get());
            }
        }
        let best = by_distance.values().flatten().copied().max().unwrap_or(0);
        let effective = by_distance.iter().filter(|(_, e)| e.contains(&best)).map(|(d, _)| *d).max().unwrap_or(0);
        let reach = by_distance.keys().copied().max().unwrap_or(0);
        let profile: Vec<String> = by_distance
            .iter()
            .map(|(d, e)| format!("{d}:{}", e.iter().map(|e| e.to_string()).collect::<Vec<_>>().join("/")))
            .collect();
        let steps: Vec<String> = (0..item.reach_step_count().get().min(1000) as u32)
            .map(|i| item.reach_step(i))
            .map(|s| format!("{},{},{},{}", s.dx().get(), s.dy().get(), s.line().get(), s.shape().get()))
            .collect();
        let shapes: Vec<String> = (0..4u32)
            .map(|shape| {
                let tiles: Vec<String> = (0..item.area_tile_count(shape).get().clamp(0, AREA_SHAPE_TILES as i32) as u32)
                    .map(|i| item.area_tile(shape * AREA_SHAPE_TILES + i))
                    .map(|t| format!("{},{}", t.dx().get(), t.dy().get()))
                    .collect();
                format!("shape{shape}=[{}]", tiles.join(" "))
            })
            .collect();
        eprintln!("gorky17: reach shapes frame {frame}: {} steps(dx,dy,line,shape)=[{}] {}", text(item.object().name()), steps.join(" "), shapes.join(" "));
        let owner = text(item.owner().get_checked());
        let hero = objects(5000).any(|object| object.name_text().eq_ignore_ascii_case(&owner) && object.is_hero());
        eprintln!(
            "gorky17: reach frame {frame}: {} owner={owner} hero={} kind={} damage={} effective={effective} reach={reach} best={best} {}",
            text(item.object().name()),
            if hero { "yes" } else { "no" },
            item.attack_kind().get_checked().map_or("-".into(), |k| k.get().to_string()),
            item.damage().get_checked().map_or("-".into(), |d| d.get().to_string()),
            profile.join(" ")
        );
    }
}

/// The percentages of a weapon's damage that light, medium and heavy armour stop, as "0/15/20".
fn armour_stops(item: Item) -> String {
    [item.light_armour_stops(), item.medium_armour_stops(), item.heavy_armour_stops()]
        .map(|stops| stops.get_checked().map_or("-".into(), |s| s.get().to_string()))
        .join("/")
}

/// `--dump-items`: lists the game's item objects (the location's objects that are items): its object name, item
/// id, owner name (empty for loot in a chest or on the ground), kind (10 = ammo with a count),
/// count, where it is kept (1 in the bag, 0xb the ammo slot, 0xd the armour slot, from
/// `inventory_update`), the deleted flag, for weapons the id of the ammo they use (-1 = none:
/// the weapon is thrown itself), its damage and the percentages that light, medium and heavy
/// armour stop, the name (`get_string` of the item id, as the tooltip shows it), the
/// position `item_draw` (`f_004adb20`) draws it at and, for weapons with charges, the charges.
/// Each item also shows its `enabled` flag. Then the party: each hero's name, position and health, and every hero object with its party flag and
/// deleted mark. Prints `gorky17: items frame N:` lines and goes on.
pub fn dump_items(frame: u32) {
    let number = |v: Option<Var<u32>>| v.map_or(0xffff_ffff, |v| v.get());
    eprintln!("gorky17: items frame {frame}:");
    let mut n = 0;
    for object in objects(5000) {
        n += 1;
        let Some(item) = object.as_item() else { continue };
        let charges = if item.weapon() != 0 && item.has_charges() != 0 { format!(" charges={}", item.charges()) } else { String::new() };
        eprintln!(
            "  item {:#x} {} id58={:#x} owner={} kind={:#x} count={} place={:#x} enabled={} deleted={:#x} ammo={:#x} damage={} armour_stops={} name={:?} pos={}{charges}",
            place(item),
            text(object.name()),
            item.id().get(),
            text(item.owner().get_checked()),
            number(item.kind().get_checked()),
            number(item.count().get_checked()),
            number(item.place().get_checked()),
            object.enabled().get(),
            item.deleted().get(),
            if item.weapon() != 0 { item.ammo_id().unwrap_or(0xffff_ffff) } else { 0xffff_ffff },
            if item.weapon() != 0 { item.damage().get_checked().map_or("-".into(), |d| d.get().to_string()) } else { "-".into() },
            if item.weapon() != 0 { armour_stops(item) } else { "-".into() },
            text(Some(get_string(item.id().get()))),
            item.placement().map_or("-".into(), |p| position(&p)),
        );
    }
    eprintln!("gorky17: items frame {frame}: {n} objects");
    let party: Vec<String> = (0..PARTY.count().get().min(8))
        .map(|i| match PARTY.hero(i).get() {
            Some(hero) => {
                let character = hero.object().as_character();
                let at = character.and_then(|c| c.placement()).map_or("-".into(), |p| position(&p));
                let health = character.and_then(|c| c.health().get_checked()).map_or("-".into(), |h| h.get().to_string());
                format!("{} at {at} hp {health}", text(hero.name()))
            }
            None => "<0x0>".into(),
        })
        .collect();
    eprintln!("gorky17: items frame {frame}: party {party:?}");
    // Every hero object of the level's list (party.rs): name, party flag (0 = in the party) and
    // the deleted mark (set by the scriptlet command DELETEOBJECT).
    let heroes: Vec<String> = crate::game::items::party::heroes()
        .into_iter()
        .map(|hero| format!("{} flag={} deleted={}", hero.name_text(), crate::game::items::party::flag(hero), hero.deleted().get()))
        .collect();
    eprintln!("gorky17: items frame {frame}: heroes {heroes:?}");
}

/// `--log-objects FIRST-LAST`: for the location's drawings FIRST to LAST (camera.rs counts
/// them, as `--log-camera` prints), every object of the game's list that the drawing handles
/// (`drawn` not 0): its address, vtable and the 32-bit fields of its first OBJECT_BYTES that
/// changed since the drawing before (also as floats), and the position its drawing reads
/// (a character's or an item's), for finding what moves a character and when
/// (Tools/Analysis/Scripts/ObjectLog.py). Prints `gorky17: objects:` lines and goes on.
pub fn parse_range(text: &str) -> Option<(u64, u64)> {
    let (first, last) = text.split_once('-')?;
    Some((first.trim().parse().ok()?, last.trim().parse().ok()?))
}

const OBJECT_BYTES: usize = 0x2000;

thread_local! {
    static OBJECTS: std::cell::RefCell<std::collections::HashMap<WorldObject, Vec<u8>>> = Default::default();
}

/// A word of an object's bytes.
fn word(bytes: &[u8], i: usize) -> u32 {
    u32::from_le_bytes(bytes[i..i + 4].try_into().unwrap())
}

/// The position a world object's drawing reads: a character's or an item's (x, y, z, angle).
fn placement(o: WorldObject) -> Option<[Var<f32>; 4]> {
    match o.as_character() {
        Some(c) => c.placement(),
        None => o.as_item()?.placement(),
    }
}

pub fn log_objects(draw: u64, tick: u32) {
    eprintln!("gorky17: objects: draw {draw} tick {tick}");
    OBJECTS.with(|o| {
        let mut o = o.borrow_mut();
        for it in objects(5000).filter(|it| it.enabled().get() != 0) {
            let now = bridge::study::object_bytes(it, OBJECT_BYTES);
            let mut line = format!("gorky17: objects: draw {draw} obj {:#x} vt {:#x}", place(it), word(&now, 0));
            if let Some(p) = placement(it) {
                line += &format!(" pos {},{},{} angle {}", p[0].get(), p[1].get(), p[2].get(), p[3].get());
            }
            match o.get(&it) {
                Some(before) => {
                    for i in (0..OBJECT_BYTES).step_by(4) {
                        let (a, b) = (word(before, i), word(&now, i));
                        if a != b {
                            line += &format!(" {i:#x}={a:#x}>{b:#x}({}>{})", f32::from_bits(a), f32::from_bits(b));
                        }
                    }
                }
                None => line += " new",
            }
            eprintln!("{line}");
            o.insert(it, now);
        }
    });
}

/// " pos x,y,z cam x,y" for a character being drawn, for the shadow logs.
fn character_at(o: Option<WorldObject>) -> String {
    let Some(p) = o.and_then(|o| o.as_character()).and_then(|c| c.placement()) else { return String::new() };
    format!(" pos {},{},{} cam {},{}", p[0].get(), p[1].get(), p[2].get(), CAMERA.x().get(), CAMERA.y().get())
}

/// `--log-shadow`: one line per Direct3D draw (kind, vertex and index counts, the ranges of
/// x, y, z and rhw, the Z-test states) and, when the draw count passes a multiple of 50, the
/// shadow object's light position and its caster count, the projection scale and the
/// perspective flag, the 3D camera and the camera pipeline's words (`bridge::study`). Prints
/// `gorky17: shadow:` lines and goes on.
pub fn log_shadow_draw(kind: u32, v: &[crate::render::renderer::Vertex], indices: Option<&[u16]>, states: &std::collections::BTreeMap<u32, u32>) {
    use std::sync::atomic::{AtomicU64, Ordering};
    static DRAWS: AtomicU64 = AtomicU64::new(0);
    let n = DRAWS.fetch_add(1, Ordering::Relaxed);
    let range = |f: &dyn Fn(&crate::render::renderer::Vertex) -> f32| v.iter().map(f).fold((f32::MAX, f32::MIN), |(a, b), x| (a.min(x), b.max(x)));
    let (x, y, z, w) = (range(&|p| p.x), range(&|p| p.y), range(&|p| p.z), range(&|p| p.rhw));
    // The plane z = a x + b y + c through all the vertices (least squares): the depth gradient
    // across the screen, a and b per pixel.
    let grad = {
        let n = v.len() as f64;
        let (mx, my, mz) = (v.iter().map(|p| p.x as f64).sum::<f64>() / n, v.iter().map(|p| p.y as f64).sum::<f64>() / n, v.iter().map(|p| p.z as f64).sum::<f64>() / n);
        let (mut sxx, mut sxy, mut syy, mut sxz, mut syz) = (0.0, 0.0, 0.0, 0.0, 0.0);
        for p in v {
            let (dx, dy, dz) = (p.x as f64 - mx, p.y as f64 - my, p.z as f64 - mz);
            sxx += dx * dx;
            sxy += dx * dy;
            syy += dy * dy;
            sxz += dx * dz;
            syz += dy * dz;
        }
        let det = sxx * syy - sxy * sxy;
        if det.abs() > 1e-9 { ((sxz * syy - syz * sxy) / det, (syz * sxx - sxz * sxy) / det) } else { (0.0, 0.0) }
    };
    let o = DRAWING_OBJECT.get();
    let oh = crate::render::shadows::map::object_hex(o);
    let perspective = PERSPECTIVE.get() as u8;
    eprintln!(
        "gorky17: shadow: draw {n} obj {oh} kind {kind} v {} i {} x {:.1}..{:.1} y {:.1}..{:.1} z {:.5}..{:.5} rhw {:.6}..{:.6} zenable {:?} zwrite {:?} grad {:.6},{:.6}{}",
        v.len(), indices.map_or(0, |i| i.len()), x.0, x.1, y.0, y.1, z.0, z.1, w.0, w.1, states.get(&7), states.get(&14), grad.0, grad.1, character_at(o)
    );
    // The shadow map study: the vertex nearest the drawn object's feet (render/shadows/penumbra.rs), and
    // the feet in camera space, to fit the screen depth against the camera's.
    if let Some((_, feet)) = crate::render::shadows::penumbra::STUDY_FEET.lock().unwrap().iter().find(|e| e.0 == o) {
        let d = |p: &crate::render::renderer::Vertex| (p.x - feet.screen.0).hypot(p.y - feet.screen.1);
        // The scenery's depth under the feet: the Z-buffer in guest memory, where the game wrote
        // the background's depths this frame (16 bits, 0..65535 = 0..1).
        let scenery = crate::state().ddraw.depth_mem().map(|z| z.depth(feet.screen.0.round() as u32, feet.screen.1.round() as u32) as f32 / 65535.0);
        if let Some(zs) = scenery {
            eprintln!("gorky17: shadow: scenery draw {n} obj {oh} feet {:.2} {:.2} camera z {:.5} scenery z {zs:.5} perspective {perspective}", feet.screen.0, feet.screen.1, feet.camera[2]);
        }
        if let Some(p) = v.iter().min_by(|a, b| d(a).total_cmp(&d(b))) {
            eprintln!(
                "gorky17: shadow: pair draw {n} obj {oh} vertex {:.2} {:.2} {:.6} {:.6} dist {:.2} feet {:.2} {:.2} camera {:.5} {:.5} {:.5} perspective {perspective} k {}",
                p.x, p.y, p.z, p.rhw, d(p), feet.screen.0, feet.screen.1, feet.camera[0], feet.camera[1], feet.camera[2], PERSPECTIVE_SCALE.get()
            );
        }
    }
    // The shadow map study, stricter: every vertex taken back from the screen into the caster's
    // model space, its camera depth from the screen depth by two guesses (H1: -z; H2: the fit
    // -(z + 0.030861) / 1.022620); how many land inside the caster's box (1 model unit to spare).
    if let Some((_, c)) = crate::render::shadows::penumbra::STUDY_FEET.lock().unwrap().iter().find(|e| e.0 == o) {
        let (w, h) = (PROJECTION_WIDTH.get() as f32, PROJECTION_HEIGHT.get() as f32);
        let k = PERSPECTIVE_SCALE.get();
        let inv = invert3(c.m);
        let inside = |depth: &dyn Fn(f32) -> f32| {
            v.iter().filter(|p| {
                let vz = depth(p.z);
                // Screen x = (k vx / vz + 1) W / 2, screen y = (1 - k vy / vz) H / 2.
                let vx = (2.0 * p.x / w - 1.0) * vz / k;
                let vy = (1.0 - 2.0 * p.y / h) * vz / k;
                let d = [vx - c.t[0], vy - c.t[1], vz - c.t[2]];
                let q: [f32; 3] = std::array::from_fn(|r| inv[3 * r] * d[0] + inv[3 * r + 1] * d[1] + inv[3 * r + 2] * d[2]);
                (0..3).all(|i| q[i] >= c.min[i] - 1.0 && q[i] <= c.max[i] + 1.0)
            }).count()
        };
        if perspective != 0 && !v.is_empty() {
            eprintln!(
                "gorky17: shadow: inside draw {n} obj {oh} vertices {} h1 {} h2 {}",
                v.len(), inside(&|z| -z), inside(&|z| -(z + 0.030861) / 1.022620)
            );
        } else if !v.is_empty() {
            // Orthographic (the walk): screen x = (vx + 1) W / 2, y = (1 - vy) H / 2, no divide;
            // depth by two guesses (o1: -z; o2: the feet fit -(z + 0.079565) / 1.145265).
            let inside_ortho = |depth: &dyn Fn(f32) -> f32| {
                v.iter().filter(|p| {
                    let (vx, vy, vz) = (2.0 * p.x / w - 1.0, 1.0 - 2.0 * p.y / h, depth(p.z));
                    let d = [vx - c.t[0], vy - c.t[1], vz - c.t[2]];
                    let q: [f32; 3] = std::array::from_fn(|r| inv[3 * r] * d[0] + inv[3 * r + 1] * d[1] + inv[3 * r + 2] * d[2]);
                    (0..3).all(|i| q[i] >= c.min[i] - 1.0 && q[i] <= c.max[i] + 1.0)
                }).count()
            };
            eprintln!(
                "gorky17: shadow: inside-ortho draw {n} obj {oh} vertices {} o1 {} o2 {} z {:.5}..{:.5} camera z {:.5}",
                v.len(), inside_ortho(&|z| -z), inside_ortho(&|z| -(z + 0.079565) / 1.145265), z.0, z.1, c.t[2]
            );
        }
    }
    // The texture coordinates' ranges (widescreen: the shadow receivers map screen tiles to the
    // shadow texture).
    let (u, tv) = (range(&|p| p.u), range(&|p| p.v));
    eprintln!("gorky17: shadow: uv draw {n} u {:.4}..{:.4} v {:.4}..{:.4}", u.0, u.1, tv.0, tv.1);
    if n % 50 == 0 {
        log_shadow_camera(n);
        let light = SHADOW_CASTERS.light().coordinates().map(|c| c.get());
        eprintln!(
            "gorky17: shadow: globals draw {n}: light {:.2} {:.2} {:.2} casters {} projection scale {:.3} perspective {perspective} shadow-option {}",
            light[0], light[1], light[2], SHADOW_CASTERS.count().get(), PERSPECTIVE_SCALE.get(), SHADOW_SETTING.get()
        );
        // The 3D camera (camera_build_projection, f_0042cf60, perspective branch): field of view,
        // target and eye, near and far, and the scale words it uses.
        let (target, eye) = (VIEW_3D.target().coordinates().map(|c| c.get()), VIEW_3D.eye().coordinates().map(|c| c.get()));
        let scale = |i: u32| VIEW_SCALES.scale(i).get();
        eprintln!(
            "gorky17: shadow: view draw {n}: fov {} target {} {} {} eye {} {} {} near {} far {} scales {} {} {} {} roll {}",
            VIEW_3D.field_of_view().get(), target[0], target[1], target[2], eye[0], eye[1], eye[2],
            PROJECTION_NEAR.get(), PROJECTION_FAR.get(), scale(0), scale(1), scale(2), scale(3), VIEW_3D.roll().get()
        );
    }
}

/// `--log-shadow`, with the globals: the camera pipeline's state as words (`bridge::study`) and
/// every character's world position, for fitting the projection offline
/// (Tools/Analysis/Scripts/FitProjection.py).
pub fn log_shadow_camera(draw: u64) {
    bridge::study::log_camera_blocks(draw);
    for it in objects(5000).filter(|it| it.enabled().get() != 0) {
        if let Some(p) = it.as_character().and_then(|c| c.placement()) {
            eprintln!("gorky17: shadow: char draw {draw} obj {:#x} pos {},{},{}", place(it), p[0].get(), p[1].get(), p[2].get());
        }
    }
}

/// `--log-shadow`: the game's caster registration (`shadow_project_caster`, `f_00419970`: the
/// ground height, two mesh words, the caster's bounding box min and max, the object being
/// drawn, the model). Logs the box in model units with the object's world position and the
/// camera scroll.
pub fn log_shadow_caster(ground: f32, min: Point, max: Point, object: Option<WorldObject>) {
    if !crate::state().log_shadow {
        return;
    }
    let (lo, hi) = (min.coordinates().map(|c| c.get()), max.coordinates().map(|c| c.get()));
    eprintln!(
        "gorky17: shadow: caster obj {} ground {ground} min {},{},{} max {},{},{}{} screen {} centre {} scale {} renderer {} active {}",
        crate::render::shadows::map::object_hex(object), lo[0], lo[1], lo[2], hi[0], hi[1], hi[2], character_at(object),
        PROJECTION_WIDTH.get(), VIEW_CENTRE_X.get(), VIEW_SCALE_X.get(),
        RENDER_DEVICE.get_checked().map_or(0, |r| r.mode_width().get()), crate::game::widescreen::active()
    );
}

/// `--trace-sprites` (widescreen: which code draws the interface): each `draw_sprite_frame`
/// call (thiscall: the sprite set; x, y, frame, clip) from a caller not seen before with that
/// set is printed once, with its position and the screen.
pub fn trace_sprite(set: bridge::sprites::SpriteSet, x: i32, y: i32, frame: u32) {
    use std::collections::HashSet;
    use std::sync::Mutex;
    static SEEN: Mutex<Option<HashSet<(bridge::Caller, bridge::Place)>>> = Mutex::new(None);
    let from = bridge::caller();
    let mut seen = SEEN.lock().unwrap();
    if seen.get_or_insert_with(HashSet::new).insert((from, bridge::place(set))) {
        eprintln!("gorky17: sprite: from {from:#x} set {:#x} frame {frame} at {x},{y} screen {}", bridge::place(set), bridge::program::CURRENT_SCREEN.get());
    }
}


/// `--dump-video FILE OUT [--processed]`: decodes the video FILE (a path, read only) and writes
/// every picture's luma plane to OUT, then the run ends (no game). With `--processed`, the luma
/// of the video layer's picture after its processing (`--video-lookahead`, `--video-nlmeans`;
/// 0.299 R + 0.587 G + 0.114 B, rounded) instead of the decoder's own. OUT holds a text line
/// `width height count` and then, per picture, its time as an 8-byte little-endian f64 and its
/// width × height luma bytes. For `Tools/Analysis/Scripts/VideoFields.py`: were the cinematics'
/// 180 rows made from interlaced fields? With `--chroma`, the decoder's colour planes instead
/// (`width height` in the line are theirs, half the video's each way; per picture the U plane,
/// then the V plane), for `VideoChroma.py`.
pub fn dump_video(file: &str, out: &str, processed: bool, chroma: bool) -> Result<String, String> {
    let mut video = crate::platform::mac::ffmpeg::Decoder::open(std::path::Path::new(file))?;
    let mut pictures = Vec::new();
    if processed {
        let luma = |v: &u32| (0.299 * ((v >> 16) & 0xff) as f32 + 0.587 * ((v >> 8) & 0xff) as f32 + 0.114 * (v & 0xff) as f32).round() as u8;
        while let Some((t, p)) = video.next_processed() {
            pictures.push((t, p.iter().map(luma).collect::<Vec<u8>>()));
        }
    } else if chroma {
        while let Some(p) = video.next_chroma() {
            pictures.push(p);
        }
    } else {
        while let Some(p) = video.next_luma() {
            pictures.push(p);
        }
    }
    let (w, h) = if chroma { (video.width.div_ceil(2), video.height.div_ceil(2)) } else { (video.width, video.height) };
    let mut data = format!("{w} {h} {}\n", pictures.len()).into_bytes();
    for (t, y) in &pictures {
        data.extend_from_slice(&t.to_le_bytes());
        data.extend_from_slice(y);
    }
    std::fs::write(out, data).map_err(|e| format!("{out}: {e}"))?;
    Ok(format!("{w}x{h}, {} pictures", pictures.len()))
}

/// The inverse of a 3 × 3 matrix (rows), for the shadow map study.
fn invert3(m: [f32; 9]) -> [f32; 9] {
    let [a, b, c, d, e, f, g, h, i] = m.map(|x| x as f64);
    let det = a * (e * i - f * h) - b * (d * i - f * g) + c * (d * h - e * g);
    let r = [e * i - f * h, c * h - b * i, b * f - c * e, f * g - d * i, a * i - c * g, c * d - a * f, d * h - e * g, b * g - a * h, a * e - b * d];
    r.map(|x| (x / det) as f32)
}

/// `--log-meshes` (`Runtime/Models.md`, "The models' shapes"): each mesh part the game draws
/// (`mesh_faces_a`, `f_00446f20`, or `mesh_faces_b`, `f_00447460`: the face list, the face count,
/// a vertex callback) is printed whole at its 1st, 300th and 600th drawing (a shape again only if
/// its model-space positions changed: the poses are written into them before each drawing, so
/// spread-out samples show how far they move): a line `mesh: list … faces … obj … character …
/// shape …`, then a `mesh-face:` line per face with the face's plane (normal, d) and, per corner,
/// the position index, the vertex index and the model-space position, then each corner's texture
/// coordinates (u v). Read by
/// `Tools/Analysis/Scripts/MeshAngles.py`. Changes nothing.
pub fn log_mesh(faces: Option<MeshFaces>, count: i32, function: &str) {
    use std::cell::RefCell;
    use std::collections::HashMap;
    thread_local! {
        /// Per face list: its drawings so far, and the shapes (hash of its positions) printed.
        static SEEN: RefCell<HashMap<bridge::Place, (u32, Vec<u64>)>> = RefCell::new(HashMap::new());
    }
    if !crate::state().log_meshes {
        return;
    }
    let Some(faces) = faces else { return };
    if !(1..=100_000).contains(&count) {
        return;
    }
    let list = place(faces);
    let mut lines = Vec::with_capacity(count as usize);
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for i in 0..count as u32 {
        let face = faces.face(i);
        let n = face.normal().coordinates().map(|c| c.get());
        let mut line = format!("gorky17: mesh-face: {list:#x} {i} {} {} {} {}", n[0], n[1], n[2], face.d().get());
        let mut uv = String::new();
        for k in 0..3 {
            let Some((vertex, p)) = face.vertex(k).get_checked().and_then(|v| Some((v, v.position().get_checked()?))) else { return };
            let p = p.coordinates();
            for c in p {
                hash = (hash ^ c.get().to_bits() as u64).wrapping_mul(0x100_0000_01b3);
            }
            line += &format!(" {} {} {} {} {}", vertex.position_index().get(), vertex.index().get(), p[0].get(), p[1].get(), p[2].get());
            uv += &format!(" {} {}", vertex.u().get(), vertex.v().get());
        }
        lines.push(line + &uv);
    }
    let new = SEEN.with_borrow_mut(|seen| {
        let (drawings, shapes) = seen.entry(list).or_default();
        *drawings += 1;
        if ![1, 300, 600].contains(drawings) || shapes.contains(&hash) {
            return false;
        }
        shapes.push(hash);
        true
    });
    if !new {
        return;
    }
    let object = DRAWING_OBJECT.get();
    let character = object.is_some_and(|o| o.as_character().is_some());
    eprintln!(
        "gorky17: mesh: list {list:#x} faces {count} obj {} character {character} function {function} shape {hash:016x} screen {}",
        crate::render::shadows::map::object_hex(object),
        CURRENT_SCREEN.get()
    );
    for line in lines {
        eprintln!("{line}");
    }
}

thread_local! {
    /// What `log_animation` last saw of each character: its animation and frame.
    static ANIMATIONS: std::cell::RefCell<std::collections::HashMap<Character, (Option<Animation>, i32)>> = Default::default();
}

/// `--log-animations`: after a character's tick, a line when its body has changed to another
/// animation or started it again: its animation set, the old one and the frame it was at, the new
/// one's frames, whether it blends in (`blend`), the character's queued steps from the one it is
/// at (`steps_ahead`), the angle it has and the one it turns to.
pub fn log_animation(this: Character) {
    if !crate::state().log_animations {
        return;
    }
    let player = this.animation();
    let now = (player.animation().get(), player.frame().get());
    let Some((before, frame)) = ANIMATIONS.with(|seen| seen.borrow_mut().insert(this, now)) else { return };
    let last = before.map_or(-1, |a| a.last_frame().get());
    if before == now.0 && (now.1 >= frame || frame >= last) {
        return;
    }
    let text = |a: Option<Animation>| a.map_or("none".into(), |a| String::from_utf8_lossy(&a.name().to_bytes()).into_owned());
    let frames = now.0.map_or((0, 0), |a| (a.first_frame().get(), a.last_frame().get()));
    let blend = if player.blending().get() == bridge::models::BLEND_INTO_NEW { "blend" } else { "at once" };
    let angle = this.angle().get().map_or(0.0, |angle| angle.get());
    let steps: Vec<String> = crate::game::motion::walk_ease::steps_ahead(this).take(8).map(|step| format!("{:#x}", step.kind().get())).collect();
    let step = format!("steps [{}] angle {angle:.2} to {:.2}", steps.join(" "), this.turn_target().get());
    eprintln!(
        "gorky17: animation: tick {} {} set {}: {} at {frame} of {last} -> {} {}-{} {blend}, {step}",
        bridge::program::TICKS.get(),
        this.object().name_text(),
        this.animation_names().get(),
        text(before),
        text(now.0),
        frames.0,
        frames.1
    );
}

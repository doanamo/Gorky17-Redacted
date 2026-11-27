//! Studies (Phase 4b): options that look into the running game and print or save what they
//! find; they change nothing.
//!
//! `--find-pixels X,Y,LENGTH@FRAME`: where the game keeps the pictures it
//! copies to the screen. At that flipped frame, the run of LENGTH pixels at (X, Y) of the
//! finished picture is searched for in guest memory (the heaps, 0x10000000–0x7ff00000, outside
//! the screen's own surfaces). For each place found, the row below on screen (the same LENGTH
//! pixels at (X, Y+1)) is looked for at the next addresses up to 64 KB on: its distance is the
//! row length of the picture it was copied from, so a hit with a row length means the screen
//! got those pixels one to one (no scaling), and the row length tells how wide that picture is.
//!
//! Prints `gorky17: find-pixels: …` lines and goes on.

use bridge::raw::base;

/// The parsed option: x, y, length, frame.
pub fn parse(text: &str) -> Option<(u32, u32, u32, u32)> {
    let (run, frame) = text.split_once('@')?;
    let v: Vec<u32> = run.split(',').map(|p| p.trim().parse().ok()).collect::<Option<_>>()?;
    let frame: u32 = frame.trim().parse().ok()?;
    (v.len() == 3 && v[2] > 0).then(|| (v[0], v[1], v[2], frame))
}

fn guest(addr: u32, len: usize) -> &'static [u8] {
    // SAFETY: guest memory is one 4 GB block (cpu.rs); never-used pages read as zeros.
    unsafe { std::slice::from_raw_parts(base().add(addr as usize), len) }
}

/// Searches for the run in the picture at `pixels` (`pitch` bytes per row); `screens` are the
/// screen surfaces' memory ranges, skipped.
pub fn search(pixels: u32, pitch: u32, (x, y, length): (u32, u32, u32), screens: &[(u32, u32)]) {
    let run = guest(pixels + y * pitch + 2 * x, 2 * length as usize).to_vec();
    let below = guest(pixels + (y + 1) * pitch + 2 * x, 2 * length as usize).to_vec();
    if run.iter().all(|&b| b == run[0]) {
        eprintln!("gorky17: find-pixels: the run at {x},{y} is one colour; pick another");
        return;
    }
    const FROM: u32 = 0x1000_0000;
    const TO: u32 = 0x7ff0_0000;
    let memory = guest(FROM, (TO - FROM) as usize);
    let mut found = 0;
    let mut at = 0;
    while let Some(i) = memory[at..].windows(run.len()).position(|w| w == &run[..]) {
        let addr = FROM + (at + i) as u32;
        at += i + 1;
        if screens.iter().any(|&(start, end)| addr >= start && addr < end) {
            continue;
        }
        found += 1;
        let rest = &memory[(addr - FROM) as usize + 2..((addr - FROM) as usize + 65536).min(memory.len())];
        let row = rest.windows(below.len()).position(|w| w == &below[..]).map(|p| p as u32 + 2);
        match row {
            Some(r) => eprintln!("gorky17: find-pixels: {x},{y} ({length} pixels) at {addr:#x}; the row below {r} bytes on ({} pixels a row)", r / 2),
            None => eprintln!("gorky17: find-pixels: {x},{y} ({length} pixels) at {addr:#x}; the row below not within 64 KB"),
        }
        if found >= 20 {
            break;
        }
    }
    eprintln!("gorky17: find-pixels: {found} places");
}

/// `--save-globals FIRST-LAST:FOLDER`: the game's global variables (the exe's `.data` section,
/// 0x51b000-0x6d4638) saved at every flipped frame from FIRST to LAST as
/// FOLDER/globals_NNNNNN.bin, for finding variables by how they change
/// (Tools/Analysis/Scripts/FindCamera.py).
pub fn parse_globals(text: &str) -> Option<(u32, u32, std::path::PathBuf)> {
    let (frames, folder) = text.split_once(':')?;
    let (first, last) = frames.split_once('-')?;
    Some((first.trim().parse().ok()?, last.trim().parse().ok()?, std::path::PathBuf::from(folder)))
}

pub const GLOBALS: (u32, u32) = (0x51b000, 0x6d4638);

pub fn save_globals(folder: &std::path::Path, frame: u32) {
    let (from, to) = GLOBALS;
    let path = folder.join(format!("globals_{frame:06}.bin"));
    if let Err(e) = std::fs::create_dir_all(folder).and_then(|_| std::fs::write(&path, guest(from, (to - from) as usize))) {
        eprintln!("gorky17: warning: {}: {e}", path.display());
    }
}

/// The parsed `--dump-items FRAME[,FRAME...]`.
pub fn parse_frames(text: &str) -> Vec<u32> {
    text.split(',').filter_map(|f| f.trim().parse().ok()).collect()
}

/// `--dump-items`: lists the game's item objects (the global list at 0x63bcb8, next pointer at
/// +0x2c0): address, item id (+0x58), owner name (+0x354, a string pointer; empty for loot in a
/// chest or on the ground), kind (+0x368, a pointer to the number; 10 = ammo with a count),
/// count (+0x36c, a pointer), where it is kept (+0x344, a pointer: 1 in the bag, 0xb the ammo
/// slot, 0xd the armour slot, from `inventory_update`), the deleted flag (+0x60), for
/// weapons the id of the ammo they use (+0x1a7c, a pointer; -1 = the weapon is thrown itself)
/// and, for items, the name (`get_string` `f_0045ba60` of the item id, as the tooltip shows it)
/// and the position `item_draw` (`f_004adb20`) draws it at (x, y, z through the pointers at
/// +0x330/+0x334/+0x338). Then the party: each hero's name and position (+0x2456c..), and every hero object with its party flag and deleted mark. Prints `gorky17: items frame N:` lines and goes on.
/// `--victory FRAME`: a battle won, as the game's debug key F7 does (0x45535a: the victory mode
/// 0x64fd68's start, `f_00454890`): the heroes' victory animation and music, then the battle
/// summary (the mode 0x650460, `f_00451d70`), to see them in repros.
pub fn victory(c: &mut bridge::raw::Cpu) {
    let saved = (c.eax, c.ecx, c.edx);
    c.ecx = 0x0064_fd68;
    bridge::raw::call_guest(c, 0x0045_4890, &[]);
    (c.eax, c.ecx, c.edx) = saved;
    eprintln!("gorky17: victory: started");
}

/// `--game-over FRAME`: the game over screen started as the game's debug key does (0x45537f:
/// `game_over_start`, `f_00454350`, on the mode object 0x64fdc0), to see it in repros.
pub fn game_over(c: &mut bridge::raw::Cpu) {
    let saved = (c.eax, c.ecx, c.edx);
    c.ecx = 0x0064_fdc0;
    bridge::raw::call_guest(c, 0x0045_4350, &[]);
    (c.eax, c.ecx, c.edx) = saved;
    eprintln!("gorky17: game over: started");
}

/// `--panorama FRAME`: the cutscene letterbox (the scriptlet command PANORAMA_ON) turned on, to
/// see its bars in repros: the flag 0x64eb14 set; the bars' height (0x64eafc, the setting
/// gui_panorama_height, read at start by `f_0045a130`) left as it is.
pub fn panorama() {
    bridge::raw::wr32(0x0064_eb14, 1);
    eprintln!("gorky17: panorama: on, bars {} rows", bridge::raw::rd32(0x0064_eafc));
}

/// `--level-up FRAME`: the active hero (0x651cb0) gains a level the game's own way, to see the
/// level-up screen in repros: just enough pending experience (+0x245d4) for the next level (the
/// experience a level needs: `hero_level_experience`, `f_0048f9c0`, of the level at [+0x248cc];
/// the experience at [+0x248c8]), then `hero_add_experience` (`f_0048fa30`), which opens the
/// stats popup as a mode with 5 points to spend (`stats_popup_open`).
pub fn level_up(c: &mut bridge::raw::Cpu) {
    use bridge::raw::{rd32, wr32};
    let hero = rd32(0x0065_1cb0);
    if hero == 0 {
        eprintln!("gorky17: level-up: no active hero");
        return;
    }
    let saved = (c.eax, c.ecx, c.edx);
    let (experience, level) = (rd32(hero + 0x248c8), rd32(hero + 0x248cc));
    c.ecx = hero;
    let needed = bridge::raw::call_guest(c, 0x0048_f9c0, &[rd32(level)]);
    let have = rd32(experience);
    wr32(hero + 0x245d4, needed.saturating_sub(have) + 1);
    c.ecx = hero;
    bridge::raw::call_guest(c, 0x0048_fa30, &[]);
    eprintln!("gorky17: level-up: hero {hero:#x} level {} experience {have} -> {} (needed {needed})", rd32(level), rd32(experience));
    (c.eax, c.ecx, c.edx) = saved;
}

pub fn dump_items(c: &mut bridge::raw::Cpu, frame: u32) {
    use bridge::raw::rd32;
    let ok = |p: u32| (0x40_0000..0x7ff0_0000).contains(&p);
    let number = |p: u32| if ok(p) { rd32(p) } else { 0xffff_ffff };
    let cstr = |p: u32| -> String {
        if !ok(p) { return format!("<{p:#x}>"); }
        let b = guest(p, 40);
        let n = b.iter().position(|&c| c == 0).unwrap_or(40);
        String::from_utf8_lossy(&b[..n]).into_owned()
    };
    // x,y,z through three pointers from `at`, if they are readable.
    let position = |at: u32| -> String {
        let p = [rd32(at), rd32(at + 4), rd32(at + 8)];
        if !p.iter().all(|&q| ok(q)) { return "-".into(); }
        let v = p.map(|q| f32::from_bits(rd32(q)));
        format!("{:.0},{:.0},{:.0}", v[0], v[1], v[2])
    };
    eprintln!("gorky17: items frame {frame}:");
    let mut it = rd32(0x0063_bcb8);
    let mut n = 0;
    while ok(it) && n < 5000 {
        let kind = number(rd32(it + 0x368));
        // Only an item (its kind readable) has a name id at +0x58.
        let name = if kind != 0xffff_ffff { cstr(bridge::raw::call_guest(c, 0x0045_ba60, &[rd32(it + 0x58)])) } else { String::new() };
        // Charges: only weapons (vtable 0x6c; other items' vtables are shorter) whose entry 0xd0
        // says they have them, as item_list.rs asks.
        let weapon = kind != 0xffff_ffff && {
            c.ecx = it;
            bridge::raw::call_guest(c, rd32(rd32(it) + 0x6c), &[]) != 0
        };
        let charges = if weapon && rd32(rd32(it) + 0xd0) != 0x004b_6310 { format!(" charges={}", rd32(it + 0x1ab4) as i32) } else { String::new() };
        eprintln!(
            "  item {it:#x} id58={:#x} owner={} kind={kind:#x} count={} place={:#x} deleted={:#x} ammo={:#x} name={name:?} pos={}{charges}",
            rd32(it + 0x58), cstr(rd32(it + 0x354)), number(rd32(it + 0x36c)),
            number(rd32(it + 0x344)), rd32(it + 0x60), number(rd32(it + 0x1a7c)),
            if kind != 0xffff_ffff { position(it + 0x330) } else { String::new() },
        );
        it = rd32(it + 0x2c0);
        n += 1;
    }
    eprintln!("gorky17: items frame {frame}: {n} objects");
    // The party array (0x6b4e78, count at 0x6b4e90; party_refresh f_00481ce0): the heroes' names.
    let count = rd32(0x006b_4e90).min(8);
    let party: Vec<String> = (0..count)
        .map(|i| {
            let hero = rd32(0x006b_4e78 + 4 * i);
            if !ok(hero) { return format!("<{hero:#x}>"); }
            c.ecx = hero;
            let name = cstr(bridge::raw::call_guest(c, rd32(rd32(hero) + 0x18), &[]));
            format!("{name} at {}", position(hero + 0x2_456c))
        })
        .collect();
    eprintln!("gorky17: items frame {frame}: party {party:?}");
    // Every hero object of the level's list (party.rs): name, party flag (0 = in the party) and
    // the deleted mark (+0x60, set by the scriptlet command DELETEOBJECT).
    let heroes: Vec<String> = crate::party::heroes(c)
        .into_iter()
        .map(|hero| {
            c.ecx = hero;
            let name = cstr(bridge::raw::call_guest(c, rd32(rd32(hero) + 0x18), &[]));
            format!("{name} flag={} deleted={}", crate::party::flag(hero), rd32(hero + 0x60))
        })
        .collect();
    eprintln!("gorky17: items frame {frame}: heroes {heroes:?}");
}

/// `--log-objects FIRST-LAST`: for the location's drawings FIRST to LAST (camera.rs counts
/// them, as `--log-camera` prints), every object of the game's list (0x63bcb8, next pointer at
/// +0x2c0) that the drawing handles (+0x5c not 0): its address, vtable and the 32-bit fields
/// of its first OBJECT_BYTES that changed since the drawing before (also as floats), for
/// finding what moves a character and when (Tools/Analysis/Scripts/ObjectLog.py).
/// Prints `gorky17: objects:` lines and goes on.
pub fn parse_range(text: &str) -> Option<(u64, u64)> {
    let (first, last) = text.split_once('-')?;
    Some((first.trim().parse().ok()?, last.trim().parse().ok()?))
}

const OBJECT_BYTES: usize = 0x2000;

thread_local! {
    static OBJECTS: std::cell::RefCell<std::collections::HashMap<u32, Vec<u8>>> = Default::default();
}

pub fn log_objects(draw: u64, tick: u32) {
    use bridge::raw::rd32;
    let ok = |p: u32| (0x40_0000..0x7ff0_0000).contains(&p);
    let mut it = rd32(0x0063_bcb8);
    let mut n = 0;
    eprintln!("gorky17: objects: draw {draw} tick {tick}");
    OBJECTS.with(|o| {
        let mut o = o.borrow_mut();
        while ok(it) && n < 5000 {
            if rd32(it + 0x5c) != 0 {
                let now = guest(it, OBJECT_BYTES).to_vec();
                let mut line = format!("gorky17: objects: draw {draw} obj {it:#x} vt {:#x}", rd32(it));
                // The position the draw reads (x, y, z and the angle, through pointers): items
                // at +0x330/+0x334/+0x338/+0x340, characters at +0x2456c/70/74/7c (camera.rs).
                // Characters (draw entry 0x42a2e0) keep theirs at +0x2456c..+0x2457c.
                let character = rd32(rd32(it) + 0x50) == 0x0042_a2e0;
                let at = if character { 0x2_456c } else { 0x330 };
                let p = [rd32(it + at), rd32(it + at + 4), rd32(it + at + 8), rd32(it + at + 0x10)];
                if p.iter().all(|&q| ok(q)) {
                    let v = p.map(|q| f32::from_bits(rd32(q)));
                    line += &format!(" pos {},{},{} angle {}", v[0], v[1], v[2], v[3]);
                }
                match o.get(&it) {
                    Some(before) => {
                        for i in (0..OBJECT_BYTES).step_by(4) {
                            let a = u32::from_le_bytes(before[i..i + 4].try_into().unwrap());
                            let b = u32::from_le_bytes(now[i..i + 4].try_into().unwrap());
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
            it = rd32(it + 0x2c0);
            n += 1;
        }
    });
}

/// `--log-shadow`: one line per Direct3D draw (kind, vertex and index counts, the ranges of
/// x, y, z and rhw, the Z-test states) and, when the draw count passes a multiple of 50, the
/// shadow object's light position (object 0x56f2e8, +0x240c..+0x2414, set by f_00418dc0 from
/// the camera matrix) and its caster count (+0x2000), the projection scale (0x508558) and the
/// perspective flag (0x5a5b80). Prints `gorky17: shadow:` lines and goes on.
pub fn log_shadow_draw(kind: u32, v: &[crate::direct3d::Vertex], indices: Option<&[u16]>, states: &std::collections::BTreeMap<u32, u32>) {
    use bridge::raw::rd32;
    use std::sync::atomic::{AtomicU64, Ordering};
    static DRAWS: AtomicU64 = AtomicU64::new(0);
    let n = DRAWS.fetch_add(1, Ordering::Relaxed);
    let range = |f: &dyn Fn(&crate::direct3d::Vertex) -> f32| v.iter().map(f).fold((f32::MAX, f32::MIN), |(a, b), x| (a.min(x), b.max(x)));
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
    let o = rd32(0x59_2868);
    let ok = |p: u32| (0x40_0000..0x7ff0_0000).contains(&p);
    let mut at = String::new();
    if ok(o) && ok(rd32(o)) && rd32(rd32(o) + 0x50) == 0x0042_a2e0 {
        let p = [rd32(o + 0x2_456c), rd32(o + 0x2_4570), rd32(o + 0x2_4574)];
        if p.iter().all(|&q| ok(q)) {
            let w = p.map(|q| f32::from_bits(rd32(q)));
            at = format!(" pos {},{},{} cam {},{}", w[0], w[1], w[2], rd32(0x54_c158) as i32, rd32(0x54_c15c) as i32);
        }
    }
    eprintln!(
        "gorky17: shadow: draw {n} obj {:#x} kind {kind} v {} i {} x {:.1}..{:.1} y {:.1}..{:.1} z {:.5}..{:.5} rhw {:.6}..{:.6} zenable {:?} zwrite {:?} grad {:.6},{:.6}{at}",
        rd32(0x59_2868), v.len(), indices.map_or(0, |i| i.len()), x.0, x.1, y.0, y.1, z.0, z.1, w.0, w.1, states.get(&7), states.get(&14), grad.0, grad.1
    );
    // The shadow map study: the vertex nearest the drawn object's feet (shadow_penumbra.rs), and
    // the feet in camera space, to fit the screen depth against the camera's.
    if let Some((_, feet)) = crate::shadow_penumbra::STUDY_FEET.lock().unwrap().iter().find(|e| e.0 == o) {
        let d = |p: &crate::direct3d::Vertex| (p.x - feet.screen.0).hypot(p.y - feet.screen.1);
        // The scenery's depth under the feet: the Z-buffer in guest memory, where the game wrote
        // the background's depths this frame (16 bits, 0..65535 = 0..1).
        let scenery = crate::state().ddraw.depth_mem().map(|z| {
            let (x, y) = (feet.screen.0.round() as u32, feet.screen.1.round() as u32);
            bridge::raw::rd16(z.pixels + y * z.pitch + 2 * x) as f32 / 65535.0
        });
        if let Some(zs) = scenery {
            eprintln!("gorky17: shadow: scenery draw {n} obj {o:#x} feet {:.2} {:.2} camera z {:.5} scenery z {zs:.5} perspective {}", feet.screen.0, feet.screen.1, feet.camera[2], rd32(0x5a_5b80) & 0xff);
        }
        if let Some(p) = v.iter().min_by(|a, b| d(a).total_cmp(&d(b))) {
            eprintln!(
                "gorky17: shadow: pair draw {n} obj {o:#x} vertex {:.2} {:.2} {:.6} {:.6} dist {:.2} feet {:.2} {:.2} camera {:.5} {:.5} {:.5} perspective {} k {}",
                p.x, p.y, p.z, p.rhw, d(p), feet.screen.0, feet.screen.1, feet.camera[0], feet.camera[1], feet.camera[2],
                rd32(0x5a_5b80) & 0xff, f32::from_bits(rd32(0x50_8558))
            );
        }
    }
    // The shadow map study, stricter: every vertex taken back from the screen into the caster's
    // model space, its camera depth from the screen depth by two guesses (H1: -z; H2: the fit
    // -(z + 0.030861) / 1.022620); how many land inside the caster's box (1 model unit to spare).
    if let Some((_, c)) = crate::shadow_penumbra::STUDY_FEET.lock().unwrap().iter().find(|e| e.0 == o) {
        let (w, h) = (rd32(0x51_cbc0) as f32, rd32(0x51_cbc4) as f32);
        let k = f32::from_bits(rd32(0x50_8558));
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
        if rd32(0x5a_5b80) & 0xff != 0 && !v.is_empty() {
            eprintln!(
                "gorky17: shadow: inside draw {n} obj {o:#x} vertices {} h1 {} h2 {}",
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
                "gorky17: shadow: inside-ortho draw {n} obj {o:#x} vertices {} o1 {} o2 {} z {:.5}..{:.5} camera z {:.5}",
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
        let f = |a: u32| f32::from_bits(rd32(a));
        eprintln!(
            "gorky17: shadow: globals draw {n}: light {:.2} {:.2} {:.2} casters {} projection scale {:.3} perspective {} shadow-option {}",
            f(0x56f2e8 + 0x240c), f(0x56f2e8 + 0x2410), f(0x56f2e8 + 0x2414), rd32(0x56f2e8 + 0x2000), f(0x50_8558), rd32(0x5a_5b80) & 0xff, rd32(0x59_178c)
        );
        // The 3D camera (camera_build_projection, f_0042cf60, perspective branch): field of view,
        // target and eye, near and far, and the scale words it uses.
        let fl = |a: u32| f(a);
        eprintln!(
            "gorky17: shadow: view draw {n}: fov {} target {} {} {} eye {} {} {} near {} far {} scales {} {} {} {} roll {}",
            fl(0x5a_5b64), fl(0x5a_5b68), fl(0x5a_5b6c), fl(0x5a_5b70), fl(0x5a_5b74), fl(0x5a_5b78), fl(0x5a_5b7c),
            rd32(0x51_cbc8) as i32, rd32(0x51_cbcc) as i32, fl(0x51_ecc0), fl(0x51_ecc4), fl(0x51_ecc8), fl(0x51_eccc), fl(0x5a_5b84)
        );
    }
}

/// `--log-shadow`, with the globals: the camera pipeline's state as words (hex, then float)
/// and every character's world position, for fitting the projection offline
/// (Tools/Analysis/Scripts/FitProjection.py).
pub fn log_shadow_camera(draw: u64) {
    use bridge::raw::rd32;
    let block = |name: &str, from: u32, to: u32| {
        let mut line = format!("gorky17: shadow: block {name} draw {draw}");
        for a in (from..to).step_by(4) {
            let w = rd32(a);
            line += &format!(" {a:x}={w:x}({})", f32::from_bits(w));
        }
        eprintln!("{line}");
    };
    block("view", 0x64_8b40, 0x64_8bf0);
    block("frustum", 0x64_2600, 0x64_2630);
    block("camera", 0x5a_5b50, 0x5a_5b90);
    block("matrix", 0x6b_6ad0, 0x6b_6b40);
    block("screen", 0x51_cbc0, 0x51_cbd0);
    block("scroll", 0x54_c158, 0x54_c170);
    block("scales", 0x50_8550, 0x50_8570);
    block("ecc", 0x51_ecc0, 0x51_ecd0);
    let ok = |p: u32| (0x40_0000..0x7ff0_0000).contains(&p);
    let mut it = rd32(0x0063_bcb8);
    let mut n = 0;
    while ok(it) && n < 5000 {
        if rd32(it + 0x5c) != 0 && rd32(rd32(it) + 0x50) == 0x0042_a2e0 {
            let p = [rd32(it + 0x2_456c), rd32(it + 0x2_4570), rd32(it + 0x2_4574)];
            if p.iter().all(|&q| ok(q)) {
                let v = p.map(|q| f32::from_bits(rd32(q)));
                eprintln!("gorky17: shadow: char draw {draw} obj {it:#x} pos {},{},{}", v[0], v[1], v[2]);
            }
        }
        it = rd32(it + 0x2c0);
        n += 1;
    }
}

/// `--log-shadow`: the game's caster registration (`f_00419970`, thiscall; stack: return
/// address, ground height, two mesh words, the caster's bounding box min and max (pointers to
/// 3 floats each), the object being drawn, the model). Logs the box in model units with the
/// object's world position and the camera scroll, then lets the original run (returns false).
pub fn log_shadow_caster(c: &bridge::raw::Cpu) -> bool {
    use bridge::raw::rd32;
    if !crate::state().log_shadow {
        return false;
    }
    let f = |a: u32| f32::from_bits(rd32(a));
    let arg = |i: u32| rd32(c.esp + 4 * i);
    let (min, max, obj) = (arg(4), arg(5), arg(6));
    let ok = |p: u32| (0x40_0000..0x7ff0_0000).contains(&p);
    let mut at = String::new();
    if ok(obj) && ok(rd32(obj)) && rd32(rd32(obj) + 0x50) == 0x0042_a2e0 {
        let p = [rd32(obj + 0x2_456c), rd32(obj + 0x2_4570), rd32(obj + 0x2_4574)];
        if p.iter().all(|&q| ok(q)) {
            let w = p.map(|q| f32::from_bits(rd32(q)));
            at = format!(" pos {},{},{} cam {},{}", w[0], w[1], w[2], rd32(0x54_c158) as i32, rd32(0x54_c15c) as i32);
        }
    }
    eprintln!(
        "gorky17: shadow: caster obj {obj:#x} ground {} min {},{},{} max {},{},{}{at} screen {} centre {} scale {} renderer {} active {}",
        f(c.esp + 4), f(min), f(min + 4), f(min + 8), f(max), f(max + 4), f(max + 8),
        rd32(0x51_cbc0), f32::from_bits(rd32(0x54_5688)), f32::from_bits(rd32(0x54_5690)),
        if ok(rd32(0x54_b138)) { rd32(rd32(0x54_b138) + 8) } else { 0 }, crate::widescreen::active()
    );
    false
}

/// `--trace-sprites` (widescreen: which code draws the interface): each `draw_sprite_frame`
/// call (thiscall: the sprite set; x, y, frame, clip) from a caller not seen before with that
/// set is printed once, with its position and the screen (0x53d0c8).
pub fn trace_sprite(c: &bridge::raw::Cpu) {
    use std::collections::HashSet;
    use std::sync::Mutex;
    static SEEN: Mutex<Option<HashSet<(u32, u32)>>> = Mutex::new(None);
    let rd = bridge::raw::rd32;
    let (caller, set) = (rd(c.esp), c.ecx);
    let mut seen = SEEN.lock().unwrap();
    if seen.get_or_insert_with(HashSet::new).insert((caller, set)) {
        let (x, y, frame) = (rd(c.esp + 4) as i32, rd(c.esp + 8) as i32, rd(c.esp + 12));
        eprintln!("gorky17: sprite: from {caller:#x} set {set:#x} frame {frame} at {x},{y} screen {}", rd(0x0053_d0c8));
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
    let mut video = crate::ffmpeg::Decoder::open(std::path::Path::new(file))?;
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

/// `--log-meshes` (`RUNTIME.md`, "The models' shapes"):
/// each mesh part the game draws (`mesh_faces_a`, `f_00446f20`, or `mesh_faces_b`, `f_00447460`:
/// cdecl, the face list, the face count, a vertex callback) is printed whole at its 1st, 300th and
/// 600th drawing (a shape again only if its model-space positions changed: the poses are written
/// into them before each drawing, so spread-out samples show how far they move): a line
/// `mesh: list … faces … obj … character … shape …`, then a `mesh-face:` line per face with the
/// face's plane (normal, d) and, per corner, the position index (+8 of the vertex), the vertex
/// index (+0xC) and the model-space position (behind the pointer at +0). Read by
/// `Tools/Analysis/Scripts/MeshAngles.py`. Changes nothing.
pub fn log_mesh(c: &bridge::raw::Cpu, function: u32) {
    use bridge::raw::rd32;
    use std::cell::RefCell;
    use std::collections::HashMap;
    thread_local! {
        /// Per face list: its drawings so far, and the shapes (hash of its positions) printed.
        static SEEN: RefCell<HashMap<u32, (u32, Vec<u64>)>> = RefCell::new(HashMap::new());
    }
    if !crate::state().log_meshes {
        return;
    }
    let ok = |p: u32| (0x1_0000..0x7ff0_0000).contains(&p);
    let (faces, count) = (rd32(c.esp + 4), rd32(c.esp + 8));
    if !ok(faces) || count == 0 || count > 100_000 {
        return;
    }
    let f = |a: u32| f32::from_bits(rd32(a));
    let mut lines = Vec::with_capacity(count as usize);
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for i in 0..count {
        let face = faces + 0x20 * i;
        let mut line = format!("gorky17: mesh-face: {faces:#x} {i} {} {} {} {}", f(face), f(face + 4), f(face + 8), f(face + 0xc));
        for k in 0..3 {
            let vertex = rd32(face + 0x10 + 4 * k);
            if !ok(vertex) || !ok(rd32(vertex)) {
                return;
            }
            let p = rd32(vertex);
            for a in [p, p + 4, p + 8] {
                hash = (hash ^ rd32(a) as u64).wrapping_mul(0x100_0000_01b3);
            }
            line += &format!(" {} {} {} {} {}", rd32(vertex + 8), rd32(vertex + 0xc), f(p), f(p + 4), f(p + 8));
        }
        lines.push(line);
    }
    let new = SEEN.with_borrow_mut(|seen| {
        let (drawings, shapes) = seen.entry(faces).or_default();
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
    let object = rd32(0x59_2868);
    let character = ok(object) && ok(rd32(object)) && rd32(rd32(object) + 0x50) == 0x0042_a2e0;
    eprintln!("gorky17: mesh: list {faces:#x} faces {count} obj {object:#x} character {character} function {function:#x} shape {hash:016x} screen {}", rd32(0x53_d0c8));
    for line in lines {
        eprintln!("{line}");
    }
}

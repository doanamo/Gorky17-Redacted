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

use crate::cpu::base;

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
/// +0x330/+0x334/+0x338). Then the party: each hero's name and position (+0x2456c..). Prints `gorky17: items frame N:` lines and goes on.
pub fn dump_items(c: &mut crate::cpu::Cpu, frame: u32) {
    use crate::cpu::rd32;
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
        let name = if kind != 0xffff_ffff { cstr(crate::call_guest(c, 0x0045_ba60, &[rd32(it + 0x58)])) } else { String::new() };
        eprintln!(
            "  item {it:#x} id58={:#x} owner={} kind={kind:#x} count={} place={:#x} deleted={:#x} ammo={:#x} name={name:?} pos={}",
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
            let name = cstr(crate::call_guest(c, rd32(rd32(hero) + 0x18), &[]));
            format!("{name} at {}", position(hero + 0x2_456c))
        })
        .collect();
    eprintln!("gorky17: items frame {frame}: party {party:?}");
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
    use crate::cpu::rd32;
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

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

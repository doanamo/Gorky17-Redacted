//! Studies: tools that look at guest memory by its addresses, for finding where the game keeps
//! what (the runtime's testing/studies.rs has the options). They read and print; they change nothing.

use crate::machine::{base, rd32};
use crate::world::WorldObject;

fn guest(address: u32, len: usize) -> &'static [u8] {
    // SAFETY: guest memory is one 4 GB block; never-used pages read as zeros.
    unsafe { std::slice::from_raw_parts(base().add(address as usize), len) }
}

/// `--find-pixels`: the run of `length` pixels at (x, y) of the finished picture at `pixels`
/// (`pitch` bytes a row) is searched for in the heaps (0x10000000-0x7ff00000), outside
/// `screens` (the screen surfaces' memory ranges). For each place found, the row below on screen
/// is looked for at the next addresses up to 64 KB on: its distance is the row length of the
/// picture it was copied from. Prints `gorky17: find-pixels:` lines.
pub fn find_pixels(pixels: u32, pitch: u32, (x, y, length): (u32, u32, u32), screens: &[(u32, u32)]) {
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

/// The game's global variables: the exe's `.data` section.
const GLOBALS: (u32, u32) = (0x0051_b000, 0x006d_4638);

/// `--save-globals`: the game's global variables saved as `folder/globals_NNNNNN.bin`, for
/// finding variables by how they change (Tools/Analysis/Scripts/FindCamera.py).
pub fn save_globals(folder: &std::path::Path, frame: u32) {
    let (from, to) = GLOBALS;
    let path = folder.join(format!("globals_{frame:06}.bin"));
    if let Err(e) = std::fs::create_dir_all(folder).and_then(|_| std::fs::write(&path, guest(from, (to - from) as usize))) {
        eprintln!("gorky17: warning: {}: {e}", path.display());
    }
}

/// `--log-shadow`: the camera pipeline's state as words, each block a line (address=word in hex,
/// then as a float), for fitting the projection offline (Tools/Analysis/Scripts/FitProjection.py).
pub fn log_camera_blocks(draw: u64) {
    let blocks = [
        ("view", 0x0064_8b40, 0x0064_8bf0),
        ("frustum", 0x0064_2600, 0x0064_2630),
        ("camera", 0x005a_5b50, 0x005a_5b90),
        ("matrix", 0x006b_6ad0, 0x006b_6b40),
        ("screen", 0x0051_cbc0, 0x0051_cbd0),
        ("scroll", 0x0054_c158, 0x0054_c170),
        ("scales", 0x0050_8550, 0x0050_8570),
        ("ecc", 0x0051_ecc0, 0x0051_ecd0),
    ];
    for (name, from, to) in blocks {
        let mut line = format!("gorky17: shadow: block {name} draw {draw}");
        for a in (from..to).step_by(4) {
            let w = rd32(a);
            line += &format!(" {a:x}={w:x}({})", f32::from_bits(w));
        }
        eprintln!("{line}");
    }
}

/// `--log-objects`: an object's first `count` bytes (its class's vtable first), to compare
/// between drawings.
pub fn object_bytes(object: WorldObject, count: usize) -> Vec<u8> {
    guest(object.0.get(), count).to_vec()
}

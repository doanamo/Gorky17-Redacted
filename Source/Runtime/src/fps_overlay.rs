//! fps_overlay.rs: a frame rate and timing overlay in the window's top right corner, turned on
//! and off by our own console command `fps` (the user asked for it), or from the start with
//! `--fps`.
//!
//! **What it shows**, averaged over half a second (a frame is one `Flip` of the game):
//! - `FPS`: the game's frames a second (whole), the mean time between them, (`MAX`) the longest.
//! - `CPU`: the game thread's own work a frame: the frame's time less its waits (at `Flip` for
//!   the display's next refresh or the 60 Hz timer, and on the Direct3D path for the GPU in its
//!   read-backs, `Lock`); in brackets the whole program's CPU use (all threads: game, window,
//!   sound) as a share of one core.
//! - `GPU`: the GPU's busy time a frame: how long at least one command buffer of the game's
//!   queue (Direct3D path, direct3d.rs; none with the Software Renderer) or the window's
//!   (display.rs) ran, from their own GPU start and end times, overlaps counted once (`busy`);
//!   in brackets its share of the time. It counts time, not how hard the GPU works then: at a
//!   low clock the same work is busy longer, and macOS's GPU history may show less.
//!
//! **The game's own counter** is a tuning variable also called `fps` (0x592794): when set,
//! `location_frame` (`f_004205b0`) calls `fps_counter_draw` (`f_0040fee0`), which prints
//! "%dfps, tm: %.1f MB (%d) %d, %d,  snd:%d" at the top left of a location (DATAMINE.md, "The
//! developer console"). The console tries commands before variables, so our command hides it;
//! `fps game` turns the game's own counter on and off instead.
//!
//! **The command** is registered as the game registers its own (`console_command_register`
//! `f_00418ca0` fills a 16-byte node: name, function, previous, next, and puts it first in the
//! list 0x56f280): our node and its name are in the runtime's part of the guest heap, the
//! function is a placeholder address (kernel32.rs) that `rt_dispatch_external` hands to `call`.
//! It is registered when the console first runs (console.rs), after the game's own.

use crate::cpu::{Cpu, rd32, read_cstr, stdcall_return, wr32, write_bytes};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// Whether the overlay is shown (`fps`, `--fps`).
static ENABLED: AtomicBool = AtomicBool::new(false);

/// The console's command list (`console_command_register`).
const COMMAND_LIST: u32 = 0x0056_f280;
/// The game's own `fps` tuning variable (an int, 0 = off).
const GAME_FPS: u32 = 0x0059_2794;
/// The placeholder name of our command's function.
const COMMAND_FUNCTION: &str = "GORKY17!console_fps";
/// How long each shown average covers.
const PERIOD: Duration = Duration::from_millis(500);

pub fn enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

pub fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::Relaxed);
    if !on {
        *STATS.lock().unwrap() = Stats::default();
        *TEXT.lock().unwrap() = Vec::new();
        GENERATION.fetch_add(1, Ordering::Relaxed);
    }
}

/// Puts our `fps` command at the head of the console's command list (game thread; once).
pub fn register_command() {
    static DONE: AtomicBool = AtomicBool::new(false);
    if DONE.swap(true, Ordering::Relaxed) {
        return;
    }
    let heap = &mut crate::state().k32.heap;
    let (Some(node), Some(name)) = (heap.alloc(0, 16, true), heap.alloc(0, 4, true)) else {
        eprintln!("gorky17: warning: no guest memory for the console command fps");
        return;
    };
    write_bytes(name, b"fps\0");
    let head = rd32(COMMAND_LIST);
    wr32(node, name);
    wr32(node + 4, crate::kernel32::placeholder(COMMAND_FUNCTION));
    wr32(node + 8, 0);
    wr32(node + 0xc, head);
    if head != 0 {
        wr32(head + 8, node);
    }
    wr32(COMMAND_LIST, node);
}

/// Our command's function (cdecl, one argument: the rest of the line). `fps` toggles the
/// overlay, `fps on` / `fps off` set it, `fps game` toggles the game's own counter.
pub fn call(c: &mut Cpu, name: &str) -> bool {
    if name != COMMAND_FUNCTION {
        return false;
    }
    let args = crate::cpu::arg(c, 0);
    let line = if args == 0 { String::new() } else { String::from_utf8_lossy(&read_cstr(args)).trim().to_ascii_lowercase() };
    match line.as_str() {
        "on" | "1" => set_enabled(true),
        "off" | "0" => set_enabled(false),
        "game" => wr32(GAME_FPS, (rd32(GAME_FPS) == 0) as u32),
        _ => set_enabled(!enabled()),
    }
    stdcall_return(c, 0, 0); // cdecl: the caller removes the argument
    true
}

/// Sums over the current period; game thread (`frame_done`, `game_gpu`) and window thread
/// (`window_gpu`).
#[derive(Default)]
struct Stats {
    start: Option<Instant>,
    last: Option<Instant>,
    frames: u32,
    frame: f64,
    frame_max: f64,
    vsync: f64,
    gpu_wait: f64,
    /// The GPU start and end times (seconds) of both queues' command buffers finished in the
    /// period (`busy`).
    gpu_spans: Vec<(f64, f64)>,
    process_cpu: Option<f64>,
}

static STATS: Mutex<Stats> = Mutex::new(Stats { start: None, last: None, frames: 0, frame: 0.0, frame_max: 0.0, vsync: 0.0, gpu_wait: 0.0, gpu_spans: Vec::new(), process_cpu: None });
/// The lines shown, made at the end of each period.
static TEXT: Mutex<Vec<String>> = Mutex::new(Vec::new());
/// Changes with each new text (the window remakes its texture then).
static GENERATION: AtomicU64 = AtomicU64::new(0);

/// The Direct3D path at `Flip` (direct3d.rs): the GPU start and end times (seconds) of its
/// command buffers finished since the last one, and how long the game thread waited for the GPU.
pub fn game_gpu(spans: &[(f64, f64)], waited: Duration) {
    let mut s = STATS.lock().unwrap();
    s.gpu_spans.extend_from_slice(spans);
    s.gpu_wait += waited.as_secs_f64();
}

/// The window (display.rs): the GPU start and end times of its finished command buffers.
pub fn window_gpu(spans: &[(f64, f64)]) {
    STATS.lock().unwrap().gpu_spans.extend_from_slice(spans);
}

/// The time the GPU was busy (seconds): how long at least one of `spans` ran. The two queues'
/// command buffers run side by side, and a window's command buffer starts by waiting for the
/// game's frame (`ready`, display.rs) while the game's queue works on it: adding their times up
/// counted the overlap twice and the waits as work (more than the frame, 20 ms at 60 fps).
fn busy(spans: &[(f64, f64)]) -> f64 {
    let mut spans: Vec<(f64, f64)> = spans.iter().copied().filter(|(a, b)| b > a).collect();
    spans.sort_by(|x, y| x.0.total_cmp(&y.0));
    let mut total = 0.0;
    let mut current: Option<(f64, f64)> = None;
    for (a, b) in spans {
        current = match current {
            Some((ca, cb)) if a <= cb => Some((ca, cb.max(b))),
            Some((ca, cb)) => {
                total += cb - ca;
                Some((a, b))
            }
            None => Some((a, b)),
        };
    }
    total + current.map(|(a, b)| b - a).unwrap_or(0.0)
}

/// The end of a game frame, at `Flip` (ddraw.rs); `vsync`: how long it waited for the refresh.
pub fn frame_done(vsync: Duration) {
    if !enabled() {
        return;
    }
    let now = Instant::now();
    let mut s = STATS.lock().unwrap();
    let Some(last) = s.last.replace(now) else {
        s.start = Some(now);
        s.process_cpu = process_cpu_seconds();
        s.gpu_spans.clear();
        s.gpu_wait = 0.0;
        return;
    };
    let frame = (now - last).as_secs_f64();
    s.frames += 1;
    s.frame += frame;
    s.frame_max = s.frame_max.max(frame);
    s.vsync += vsync.as_secs_f64();
    let start = s.start.unwrap_or(now);
    if now - start < PERIOD {
        return;
    }
    let wall = (now - start).as_secs_f64();
    let cpu_now = process_cpu_seconds();
    let process = match (s.process_cpu, cpu_now) {
        (Some(a), Some(b)) => Some((b - a) / wall * 100.0),
        _ => None,
    };
    let lines = describe(&s, wall, process);
    *s = Stats { start: Some(now), last: Some(now), process_cpu: cpu_now, ..Stats::default() };
    drop(s);
    *TEXT.lock().unwrap() = lines;
    GENERATION.fetch_add(1, Ordering::Relaxed);
}

/// The overlay's lines for a period of `wall` seconds.
fn describe(s: &Stats, wall: f64, process: Option<f64>) -> Vec<String> {
    let n = s.frames.max(1) as f64;
    let ms = |v: f64| v / n * 1e3;
    let frame = ms(s.frame);
    let cpu = (frame - ms(s.vsync) - ms(s.gpu_wait)).max(0.0);
    let gpu_busy = busy(&s.gpu_spans);
    let gpu = ms(gpu_busy);
    // The GPU's busy share of the period (both queues).
    let gpu_usage = gpu_busy / wall * 100.0;
    // Every number has a fixed width, capped at its largest value, so the box keeps its size
    // and the columns stay put: frames a second whole (4 digits), ms 9999.99, usage 9999%. The
    // ms columns line up, and so do the brackets: "(USAGE nnnn%)" is as wide as "(MAX nnnn.nn)".
    let fps = (s.frames as f64 / wall).min(9999.0);
    let ms = |v: f64| v.min(9999.99);
    let usage = |v: f64| v.min(9999.0);
    vec![
        format!("FPS {:4.0} {:7.2} MS (MAX {:7.2})", fps, ms(frame), ms(s.frame_max * 1e3)),
        match process {
            Some(p) => format!("CPU {:12.2} MS (USAGE {:4.0}%)", ms(cpu), usage(p)),
            None => format!("CPU {:12.2} MS (USAGE    -%)", ms(cpu)),
        },
        format!("GPU {:12.2} MS (USAGE {:4.0}%)", ms(gpu), usage(gpu_usage)),
    ]
}

/// The program's CPU time so far, user and system, all threads (seconds).
fn process_cpu_seconds() -> Option<f64> {
    // struct rusage on macOS: two struct timeval (long tv_sec; int tv_usec; padded to 16
    // bytes), then 14 longs: 144 bytes.
    #[repr(C)]
    struct Rusage([i64; 18]);
    unsafe extern "C" {
        fn getrusage(who: i32, usage: *mut Rusage) -> i32;
    }
    let mut u = Rusage([0; 18]);
    // SAFETY: RUSAGE_SELF (0) into a buffer of the struct's size.
    if unsafe { getrusage(0, &mut u) } != 0 {
        return None;
    }
    let seconds = |sec: i64, usec: i64| sec as f64 + (usec as i32) as f64 * 1e-6;
    Some(seconds(u.0[0], u.0[1]) + seconds(u.0[2], u.0[3]))
}

/// Changes with each new text of the overlay (display.rs shows a repeated picture again then).
pub fn generation() -> u64 {
    GENERATION.load(Ordering::Relaxed)
}

/// The overlay's picture for the window, when it changed since `generation`: (new generation,
/// pixels 0xAARRGGBB, width, height); `Some((g, [], 0, 0))` when there is nothing to show.
pub fn picture_since(generation: u64) -> Option<(u64, Vec<u32>, usize, usize)> {
    let now = GENERATION.load(Ordering::Relaxed);
    if now == generation {
        return None;
    }
    let lines = TEXT.lock().unwrap().clone();
    let (pixels, w, h) = rasterize(&lines);
    Some((now, pixels, w, h))
}

/// A glyph's cell: 5 × 7 pixels and the space after and below it.
const CELL: (usize, usize) = (6, 9);
/// The box's padding around the text.
const PAD: usize = 3;
const BACKGROUND: u32 = 0xb000_0000;
const TEXT_COLOUR: u32 = 0xffff_ffff;
const FIRST_LINE_COLOUR: u32 = 0xffff_e070;

/// The lines on a dark translucent box (0xAARRGGBB): pixels, width, height. Empty for no lines.
pub fn rasterize(lines: &[String]) -> (Vec<u32>, usize, usize) {
    let columns = lines.iter().map(|l| l.chars().count()).max().unwrap_or(0);
    if columns == 0 {
        return (Vec::new(), 0, 0);
    }
    let w = columns * CELL.0 - 1 + 2 * PAD;
    let h = lines.len() * CELL.1 - 2 + 2 * PAD;
    let mut pixels = vec![BACKGROUND; w * h];
    for (row, line) in lines.iter().enumerate() {
        let colour = if row == 0 { FIRST_LINE_COLOUR } else { TEXT_COLOUR };
        for (col, ch) in line.chars().enumerate() {
            let bits = glyph(ch);
            for (y, bits) in bits.iter().enumerate() {
                for x in 0..5 {
                    if bits & (0x10 >> x) != 0 {
                        pixels[(PAD + row * CELL.1 + y) * w + PAD + col * CELL.0 + x] = colour;
                    }
                }
            }
        }
    }
    (pixels, w, h)
}

/// A 5 × 7 glyph, one row a byte (bit 4 the left column); blank for characters it lacks.
fn glyph(ch: char) -> [u8; 7] {
    match ch.to_ascii_uppercase() {
        '0' => [0x0e, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0e],
        '1' => [0x04, 0x0c, 0x04, 0x04, 0x04, 0x04, 0x0e],
        '2' => [0x0e, 0x11, 0x01, 0x02, 0x04, 0x08, 0x1f],
        '3' => [0x1f, 0x02, 0x04, 0x02, 0x01, 0x11, 0x0e],
        '4' => [0x02, 0x06, 0x0a, 0x12, 0x1f, 0x02, 0x02],
        '5' => [0x1f, 0x10, 0x1e, 0x01, 0x01, 0x11, 0x0e],
        '6' => [0x06, 0x08, 0x10, 0x1e, 0x11, 0x11, 0x0e],
        '7' => [0x1f, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
        '8' => [0x0e, 0x11, 0x11, 0x0e, 0x11, 0x11, 0x0e],
        '9' => [0x0e, 0x11, 0x11, 0x0f, 0x01, 0x02, 0x0c],
        'A' => [0x0e, 0x11, 0x11, 0x1f, 0x11, 0x11, 0x11],
        'B' => [0x1e, 0x11, 0x11, 0x1e, 0x11, 0x11, 0x1e],
        'C' => [0x0e, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0e],
        'D' => [0x1c, 0x12, 0x11, 0x11, 0x11, 0x12, 0x1c],
        'E' => [0x1f, 0x10, 0x10, 0x1e, 0x10, 0x10, 0x1f],
        'F' => [0x1f, 0x10, 0x10, 0x1e, 0x10, 0x10, 0x10],
        'G' => [0x0e, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0f],
        'H' => [0x11, 0x11, 0x11, 0x1f, 0x11, 0x11, 0x11],
        'I' => [0x0e, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0e],
        'J' => [0x07, 0x02, 0x02, 0x02, 0x02, 0x12, 0x0c],
        'K' => [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11],
        'L' => [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1f],
        'M' => [0x11, 0x1b, 0x15, 0x15, 0x11, 0x11, 0x11],
        'N' => [0x11, 0x11, 0x19, 0x15, 0x13, 0x11, 0x11],
        'O' => [0x0e, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0e],
        'P' => [0x1e, 0x11, 0x11, 0x1e, 0x10, 0x10, 0x10],
        'Q' => [0x0e, 0x11, 0x11, 0x11, 0x15, 0x12, 0x0d],
        'R' => [0x1e, 0x11, 0x11, 0x1e, 0x14, 0x12, 0x11],
        'S' => [0x0f, 0x10, 0x10, 0x0e, 0x01, 0x01, 0x1e],
        'T' => [0x1f, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        'U' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0e],
        'V' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x0a, 0x04],
        'W' => [0x11, 0x11, 0x11, 0x15, 0x15, 0x15, 0x0a],
        'X' => [0x11, 0x11, 0x0a, 0x04, 0x0a, 0x11, 0x11],
        'Y' => [0x11, 0x11, 0x11, 0x0a, 0x04, 0x04, 0x04],
        'Z' => [0x1f, 0x01, 0x02, 0x04, 0x08, 0x10, 0x1f],
        '.' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x0c, 0x0c],
        ':' => [0x00, 0x0c, 0x0c, 0x00, 0x0c, 0x0c, 0x00],
        '%' => [0x18, 0x19, 0x02, 0x04, 0x08, 0x13, 0x03],
        '(' => [0x02, 0x04, 0x08, 0x08, 0x08, 0x04, 0x02],
        ')' => [0x08, 0x04, 0x02, 0x02, 0x02, 0x04, 0x08],
        '+' => [0x00, 0x04, 0x04, 0x1f, 0x04, 0x04, 0x00],
        '-' => [0x00, 0x00, 0x00, 0x1f, 0x00, 0x00, 0x00],
        '/' => [0x00, 0x01, 0x02, 0x04, 0x08, 0x10, 0x00],
        _ => [0; 7],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_overlay_character_has_a_glyph() {
        let stats = Stats { frames: 30, frame: 0.5, frame_max: 0.02, vsync: 0.3, gpu_wait: 0.01, gpu_spans: vec![(0.0, 0.05)], ..Stats::default() };
        for lines in [describe(&stats, 0.5, Some(42.0)), describe(&Stats::default(), 0.5, None)] {
            for ch in lines.concat().chars().filter(|&c| c != ' ') {
                assert_ne!(glyph(ch), [0; 7], "no glyph for {ch:?}");
            }
        }
    }

    #[test]
    fn the_box_fits_the_text() {
        let (pixels, w, h) = rasterize(&["FPS 60".to_string(), "1".to_string()]);
        assert_eq!((w, h), (6 * 6 - 1 + 6, 2 * 9 - 2 + 6));
        assert_eq!(pixels.len(), w * h);
        // The F's top row, in the first line's colour.
        assert_eq!(pixels[PAD * w + PAD], FIRST_LINE_COLOUR);
        assert_eq!(pixels[0], BACKGROUND);
        assert_eq!(rasterize(&[]).1, 0);
    }

    #[test]
    fn describe_splits_the_frame() {
        let stats = Stats { frames: 30, frame: 0.5, frame_max: 0.02, vsync: 0.3, gpu_wait: 0.03, ..Stats::default() };
        let lines = describe(&stats, 0.5, None);
        assert_eq!(lines, ["FPS   60   16.67 MS (MAX   20.00)", "CPU         5.67 MS (USAGE    -%)", "GPU         0.00 MS (USAGE    0%)"]);
        let stats = Stats { frames: 1200, frame: 0.5, vsync: 0.0, gpu_wait: 0.0, gpu_spans: vec![(1.0, 1.05), (2.0, 2.01)], ..stats };
        let lines = describe(&stats, 0.5, Some(42.4));
        assert_eq!(lines[0], "FPS 2400    0.42 MS (MAX   20.00)");
        assert_eq!(lines[1], "CPU         0.42 MS (USAGE   42%)");
        assert_eq!(lines[2], "GPU         0.05 MS (USAGE   12%)");
    }

    #[test]
    fn overlapping_gpu_work_counts_once() {
        assert_eq!(busy(&[]), 0.0);
        // The window's buffer (waiting, then drawing) inside and past the game's: 1.0-1.5.
        assert_eq!(busy(&[(1.2, 1.5), (1.0, 1.3)]), 0.5);
        // Apart, one inside another, one touching: 0.25 + 1.0.
        assert_eq!(busy(&[(5.0, 5.25), (2.0, 3.0), (2.5, 2.75), (3.0, 3.0)]), 1.25);
    }

    #[test]
    fn the_box_keeps_its_size() {
        // Tiny and huge values (a long load, many cores busy) give lines of the same lengths.
        let small = describe(&Stats { frames: 1, frame: 0.001, ..Stats::default() }, 0.5, Some(0.0));
        let big = Stats { frames: 100_000, frame: 2.0e6, frame_max: 50.0, gpu_spans: vec![(0.0, 2.0e6)], ..Stats::default() };
        let big = describe(&big, 0.5, Some(50_000.0));
        assert_eq!(big, ["FPS 9999 9999.99 MS (MAX 9999.99)", "CPU      9999.99 MS (USAGE 9999%)", "GPU      9999.99 MS (USAGE 9999%)"]);
        let none = describe(&Stats::default(), 0.5, None);
        // Every line the same length, the closing brackets in one column.
        for lines in [&small, &big, &none] {
            for line in lines.iter() {
                assert_eq!(line.len(), big[0].len(), "{line:?}");
                assert!(line.ends_with(')'), "{line:?}");
            }
        }
    }
}

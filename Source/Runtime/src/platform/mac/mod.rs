//! The Mac side: the window and its event loop, the Metal display, flips paced by the display,
//! the cursor, sound output and FFmpeg's decoding.

// Unsafe: AppKit and Core Animation (objc2 bindings).
#[allow(unsafe_code)]
pub mod window;
// Unsafe: Metal and Core Animation (objc2 bindings), their objects moved to the window thread.
#[allow(unsafe_code)]
pub mod display;
// Unsafe: CADisplayLink and Core Video (objc2 bindings and C).
#[allow(unsafe_code)]
pub mod vsync;
// Unsafe: Core Graphics' cursor functions.
#[allow(unsafe_code)]
pub mod trap;
// Unsafe: the Objective-C runtime's autorelease pools.
#[allow(unsafe_code)]
pub mod autorelease;
pub mod cursor;
pub mod audio;
// Unsafe: FFmpeg's C API.
#[allow(unsafe_code)]
pub mod ffmpeg;
// Unsafe: file descriptors (stderr through a pipe) and the guest fault handler's C string.
#[allow(unsafe_code)]
pub mod crash_report;
// Unsafe: FFmpeg's C declarations (bindgen).
#[allow(unsafe_code, non_upper_case_globals, non_camel_case_types, non_snake_case, dead_code, clippy::all)]
pub mod ffmpeg_bindings;

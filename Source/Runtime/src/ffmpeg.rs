//! FFmpeg: decodes the game's videos (R5; PROJECT.md, decision log 2026-11-14). The runtime calls
//! FFmpeg's libraries (BuildFFmpeg.sh: a minimal LGPL-only build, linked dynamically) from this
//! Rust code, through the declarations in ffmpeg_bindings.rs, which Tools/Bindings generates
//! with bindgen from that build's headers and which are committed.
//!
//! **Which FFmpeg may be loaded:** FFmpeg keeps each library's ABI backward compatible within a
//! major version: a later minor or micro release only adds (functions, and fields at the end of
//! structs), so it is a drop-in replacement; only a major version change may break it. macOS's
//! loader applies the same rule (FFmpeg's libraries declare the major version as their
//! compatibility version). The LGPL wants users to be able to replace the libraries, so `check`
//! accepts each library with **the same major version and at least the minor.micro the bindings
//! were made from** (older ones may lack what we use), and refuses others with a clear message
//! instead of reading struct fields at wrong offsets. The license is reported, not enforced: the
//! LGPL-only build is what we ship (BuildFFmpeg.sh checks it); what a user swaps in is theirs.
//!
//! **Rules that keep that compatibility** (FFmpeg's ABI covers fields, not struct sizes): FFmpeg's
//! structs (AVFrame, AVPacket, AVCodecContext, AVFormatContext...) are only ever allocated and
//! freed by FFmpeg's own functions (av_frame_alloc, av_packet_alloc...) and used through
//! pointers; never made in Rust (no `Default`, no values on the stack, no `size_of`).

use crate::ffmpeg_bindings as sys;
use std::ffi::CStr;

/// FFmpeg's version numbers: major << 16 | minor << 8 | micro (AV_VERSION_INT).
fn version(major: u32, minor: u32, micro: u32) -> u32 {
    major << 16 | minor << 8 | micro
}

/// FFmpeg's ABI rule: `loaded` can replace `built` (the bindings' version) when the major
/// versions are equal and `loaded` is at least as new.
fn compatible(loaded: u32, built: u32) -> bool {
    loaded >> 16 == built >> 16 && loaded >= built
}

fn text(v: u32) -> String {
    format!("{}.{}.{}", v >> 16, v >> 8 & 0xff, v & 0xff)
}

/// Checks the loaded libraries against the bindings. Ok: one line with FFmpeg's license and
/// each library's version (and the bindings' where it's newer); Err: what isn't compatible.
pub fn check() -> Result<String, String> {
    // SAFETY: these functions take nothing and return a number or a static string.
    let loaded = unsafe {
        [
            ("avformat", sys::avformat_version(), version(sys::LIBAVFORMAT_VERSION_MAJOR, sys::LIBAVFORMAT_VERSION_MINOR, sys::LIBAVFORMAT_VERSION_MICRO)),
            ("avcodec", sys::avcodec_version(), version(sys::LIBAVCODEC_VERSION_MAJOR, sys::LIBAVCODEC_VERSION_MINOR, sys::LIBAVCODEC_VERSION_MICRO)),
            ("avutil", sys::avutil_version(), version(sys::LIBAVUTIL_VERSION_MAJOR, sys::LIBAVUTIL_VERSION_MINOR, sys::LIBAVUTIL_VERSION_MICRO)),
            ("swscale", sys::swscale_version(), version(sys::LIBSWSCALE_VERSION_MAJOR, sys::LIBSWSCALE_VERSION_MINOR, sys::LIBSWSCALE_VERSION_MICRO)),
            ("swresample", sys::swresample_version(), version(sys::LIBSWRESAMPLE_VERSION_MAJOR, sys::LIBSWRESAMPLE_VERSION_MINOR, sys::LIBSWRESAMPLE_VERSION_MICRO)),
        ]
    };
    for (name, got, want) in loaded {
        if !compatible(got, want) {
            return Err(format!(
                "FFmpeg's lib{name} is version {}, but the runtime needs {}.x at least {} (its declarations come from FFmpeg {}): rebuild with BuildFFmpeg.sh, or run Tools/Bindings again",
                text(got),
                want >> 16,
                text(want),
                sys::FFMPEG_VERSION
            ));
        }
    }
    // SAFETY: avutil_license returns a static, NUL-terminated string.
    let license = unsafe { CStr::from_ptr(sys::avutil_license()) }.to_string_lossy();
    let libs: Vec<String> = loaded
        .iter()
        .map(|(name, got, want)| match got == want {
            true => format!("lib{name} {}", text(*got)),
            false => format!("lib{name} {} (bindings {})", text(*got), text(*want)),
        })
        .collect();
    Ok(format!("FFmpeg ({license}): {}; bindings from FFmpeg {}", libs.join(", "), sys::FFMPEG_VERSION))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loaded_ffmpeg_matches_the_bindings() {
        let line = check().expect("FFmpeg check");
        assert!(line.starts_with("FFmpeg (LGPL version 2.1 or later): libavformat 63."), "{line}");
        assert_eq!(text(version(63, 1, 102)), "63.1.102");
    }

    #[test]
    fn same_major_and_at_least_as_new_is_compatible() {
        let built = version(63, 1, 102);
        assert!(compatible(built, built));
        assert!(compatible(version(63, 1, 103), built)); // later micro
        assert!(compatible(version(63, 4, 100), built)); // later minor
        assert!(!compatible(version(63, 1, 101), built)); // older: may lack what we use
        assert!(!compatible(version(63, 0, 200), built));
        assert!(!compatible(version(64, 0, 100), built)); // new major: ABI may differ
        assert!(!compatible(version(62, 9, 100), built));
    }
}

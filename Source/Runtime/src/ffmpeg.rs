//! FFmpeg: decodes the game's videos (R5; PROJECT.md, decision log 2026-11-14). The runtime calls
//! FFmpeg's libraries (BuildFFmpeg.sh: a minimal LGPL-only build, linked dynamically) from this
//! Rust code, through the declarations in ffmpeg_bindings.rs, which Tools/Bindings generates
//! with bindgen from that build's headers and which are committed.
//!
//! Those declarations describe one FFmpeg version exactly (struct layouts change between
//! versions). So before anything else, `check` compares each library the program loaded with
//! the version the declarations were made from; a different FFmpeg stops the run, instead of
//! silently reading the wrong bytes later. It also checks the license is the LGPL-only build's.

use crate::ffmpeg_bindings as sys;
use std::ffi::CStr;

/// What `avutil_license()` says of the LGPL-only build (BuildFFmpeg.sh checks the same).
pub const LICENSE: &str = "LGPL version 2.1 or later";

/// FFmpeg's version numbers: major << 16 | minor << 8 | micro (AV_VERSION_INT).
fn version(major: u32, minor: u32, micro: u32) -> u32 {
    major << 16 | minor << 8 | micro
}

fn text(v: u32) -> String {
    format!("{}.{}.{}", v >> 16, v >> 8 & 0xff, v & 0xff)
}

/// Checks the loaded libraries against the bindings. Ok: one line naming FFmpeg and each
/// library's version; Err: what doesn't match.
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
        if got != want {
            return Err(format!(
                "FFmpeg's lib{name} is version {}, but the runtime's declarations are for {} (FFmpeg {}): rebuild with BuildFFmpeg.sh, or run Tools/Bindings again",
                text(got),
                text(want),
                sys::FFMPEG_VERSION
            ));
        }
    }
    // SAFETY: avutil_license returns a static, NUL-terminated string.
    let license = unsafe { CStr::from_ptr(sys::avutil_license()) }.to_string_lossy();
    if license != LICENSE {
        return Err(format!("FFmpeg's license is \"{license}\", not the LGPL-only build's \"{LICENSE}\""));
    }
    let libs: Vec<String> = loaded.iter().map(|(name, v, _)| format!("lib{name} {}", text(*v))).collect();
    Ok(format!("FFmpeg {} ({license}): {}", sys::FFMPEG_VERSION, libs.join(", ")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loaded_ffmpeg_matches_the_bindings() {
        let line = check().expect("FFmpeg check");
        assert!(line.starts_with("FFmpeg 9.0.2 (LGPL version 2.1 or later): libavformat 63."), "{line}");
        assert_eq!(text(version(63, 1, 102)), "63.1.102");
    }
}

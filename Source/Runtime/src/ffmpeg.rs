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

/// FFmpeg's error codes are C macros, which bindgen can't translate: AVERROR(EAGAIN) (EAGAIN is
/// 35 on macOS: "try again", the decoder needs more input) and AVERROR_EOF (FFERRTAG('E','O','F',
/// ' ')). Checked against av_strerror in the unit tests.
const AVERROR_EAGAIN: i32 = -35;
const AVERROR_EOF: i32 = -0x2046_4f45;

/// One video file being decoded: the picture stream only (sound comes with R4), converted to
/// RGB 565, the game's pixel format.
///
/// Rules (see the top of this file): FFmpeg's structs are made and freed by FFmpeg and used
/// through pointers only.
pub struct Video {
    format: *mut sys::AVFormatContext,
    codec: *mut sys::AVCodecContext,
    packet: *mut sys::AVPacket,
    frame: *mut sys::AVFrame,
    scaler: *mut sys::SwsContext,
    stream: i32,
    /// Seconds per timestamp unit of the stream.
    time_base: f64,
    /// The first frame's timestamp: the video's time 0 (ASF files start after a preroll).
    first_pts: Option<i64>,
    /// `frame` holds a decoded picture not yet shown (its time hadn't come).
    pending: bool,
    ended: bool,
    pub width: u32,
    pub height: u32,
    /// The length in seconds, as the file states it.
    pub duration: f64,
}

impl Video {
    /// Opens `path` and its picture stream's decoder.
    pub fn open(path: &std::path::Path) -> Result<Video, String> {
        let name = std::ffi::CString::new(path.to_string_lossy().as_bytes()).map_err(|_| "bad path".to_string())?;
        let mut v = Video {
            format: std::ptr::null_mut(),
            codec: std::ptr::null_mut(),
            packet: std::ptr::null_mut(),
            frame: std::ptr::null_mut(),
            scaler: std::ptr::null_mut(),
            stream: -1,
            time_base: 0.0,
            first_pts: None,
            pending: false,
            ended: false,
            width: 0,
            height: 0,
            duration: 0.0,
        };
        // SAFETY: FFmpeg's own calls in their documented order; every pointer comes from FFmpeg
        // and is checked before use; `Drop` frees whatever was made, also after a failure.
        unsafe {
            // Quiet: FFmpeg's notes (e.g. "ext header missing" for these MS-MPEG-4 files) carry
            // memory addresses, which would make two deterministic logs differ; failures are
            // reported by the runtime itself.
            sys::av_log_set_level(sys::AV_LOG_QUIET);
            if sys::avformat_open_input(&mut v.format, name.as_ptr(), std::ptr::null(), std::ptr::null_mut()) < 0 {
                return Err(format!("FFmpeg can't open {}", path.display()));
            }
            if sys::avformat_find_stream_info(v.format, std::ptr::null_mut()) < 0 {
                return Err("no stream information".into());
            }
            let mut decoder: *const sys::AVCodec = std::ptr::null();
            v.stream = sys::av_find_best_stream(v.format, sys::AVMediaType::AVMEDIA_TYPE_VIDEO, -1, -1, &mut decoder, 0);
            if v.stream < 0 || decoder.is_null() {
                return Err("no picture stream with a decoder".into());
            }
            let stream = *(*v.format).streams.add(v.stream as usize);
            let tb = (*stream).time_base;
            v.time_base = tb.num as f64 / tb.den as f64;
            v.codec = sys::avcodec_alloc_context3(decoder);
            if v.codec.is_null() || sys::avcodec_parameters_to_context(v.codec, (*stream).codecpar) < 0 {
                return Err("can't set up the decoder".into());
            }
            if sys::avcodec_open2(v.codec, decoder, std::ptr::null_mut()) < 0 {
                return Err("can't open the decoder".into());
            }
            v.width = (*v.codec).width as u32;
            v.height = (*v.codec).height as u32;
            v.duration = (*v.format).duration.max(0) as f64 / sys::AV_TIME_BASE as f64;
            v.packet = sys::av_packet_alloc();
            v.frame = sys::av_frame_alloc();
            if v.packet.is_null() || v.frame.is_null() {
                return Err("out of memory".into());
            }
            v.scaler = sys::sws_getContext(
                v.width as i32,
                v.height as i32,
                (*v.codec).pix_fmt,
                v.width as i32,
                v.height as i32,
                sys::AVPixelFormat::AV_PIX_FMT_RGB565LE,
                sys::SwsFlags::SWS_POINT.0 as i32,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
            );
            if v.scaler.is_null() {
                return Err("no converter to RGB 565".into());
            }
        }
        Ok(v)
    }

    /// Whether the last picture has been shown.
    #[cfg(test)]
    pub fn ended(&self) -> bool {
        self.ended && !self.pending
    }

    /// Decodes the next picture into `frame`; false at the end of the file.
    fn decode_next(&mut self) -> bool {
        // SAFETY: as in `open`; packets are unreferenced after being sent.
        unsafe {
            loop {
                let r = sys::avcodec_receive_frame(self.codec, self.frame);
                if r >= 0 {
                    return true;
                }
                if r == AVERROR_EOF {
                    return false; // the decoder is drained: no more pictures
                }
                if r != AVERROR_EAGAIN {
                    return false; // a decoding error: treated as the end
                }
                // The decoder wants more input: the next packet of our stream, or the end.
                loop {
                    let r = sys::av_read_frame(self.format, self.packet);
                    if r < 0 {
                        sys::avcodec_send_packet(self.codec, std::ptr::null()); // drain
                        break;
                    }
                    let ours = (*self.packet).stream_index == self.stream;
                    if ours {
                        sys::avcodec_send_packet(self.codec, self.packet);
                    }
                    sys::av_packet_unref(self.packet);
                    if ours {
                        break;
                    }
                }
            }
        }
    }

    /// Shows the video at `time` seconds: decodes every picture up to that time and converts the
    /// latest into `pixels` (RGB 565, `pitch` bytes per row, at least width × height). False if
    /// no new picture was due.
    ///
    /// # Safety
    /// `pixels` must point to `pitch * height` writable bytes.
    pub unsafe fn show(&mut self, time: f64, pixels: *mut u8, pitch: usize) -> bool {
        let mut shown = false;
        loop {
            if !self.pending {
                if self.ended || !self.decode_next() {
                    self.ended = true;
                    return shown;
                }
                self.pending = true;
            }
            // SAFETY: `frame` holds a decoded picture.
            let pts = unsafe { (*self.frame).best_effort_timestamp };
            let first = *self.first_pts.get_or_insert(pts);
            if (pts - first) as f64 * self.time_base > time {
                return shown; // not yet: keep it for later
            }
            // SAFETY: the converter was made for this size and format; the caller vouches for
            // `pixels`.
            unsafe {
                let dst = [pixels, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut()];
                let dst_pitch = [pitch as i32, 0, 0, 0];
                sys::sws_scale(
                    self.scaler,
                    (*self.frame).data.as_ptr() as *const *const u8,
                    (*self.frame).linesize.as_ptr(),
                    0,
                    self.height as i32,
                    dst.as_ptr(),
                    dst_pitch.as_ptr(),
                );
                sys::av_frame_unref(self.frame);
            }
            self.pending = false;
            shown = true;
        }
    }
}

impl Drop for Video {
    fn drop(&mut self) {
        // SAFETY: each pointer is null or FFmpeg's, freed once with its own function.
        unsafe {
            if !self.scaler.is_null() {
                sys::sws_freeContext(self.scaler);
            }
            sys::av_frame_free(&mut self.frame);
            sys::av_packet_free(&mut self.packet);
            sys::avcodec_free_context(&mut self.codec);
            if !self.format.is_null() {
                sys::avformat_close_input(&mut self.format);
            }
        }
    }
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
    fn error_codes_are_ffmpegs() {
        let text = |code: i32| {
            let mut buf = [0 as std::ffi::c_char; 64];
            // SAFETY: av_strerror writes a NUL-terminated message into the buffer.
            unsafe { sys::av_strerror(code, buf.as_mut_ptr(), buf.len()) };
            unsafe { CStr::from_ptr(buf.as_ptr()) }.to_string_lossy().into_owned()
        };
        assert_eq!(text(AVERROR_EOF), "End of file");
        assert_eq!(text(AVERROR_EAGAIN), "Resource temporarily unavailable");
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

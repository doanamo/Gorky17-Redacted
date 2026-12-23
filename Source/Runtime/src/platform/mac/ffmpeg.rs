//! FFmpeg: decodes the game's videos (R5) and its MP3 sounds (R4, for miles.rs). The runtime calls
//! FFmpeg's libraries (Build.sh: a minimal LGPL-only build, linked dynamically) from this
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
//! LGPL-only build is what we ship (Build.sh checks it); what a user swaps in is theirs.
//!
//! **Rules that keep that compatibility** (FFmpeg's ABI covers fields, not struct sizes): FFmpeg's
//! structs (AVFrame, AVPacket, AVCodecContext, AVFormatContext...) are only ever allocated and
//! freed by FFmpeg's own functions (av_frame_alloc, av_packet_alloc...) and used through
//! pointers; never made in Rust (no `Default`, no values on the stack, no `size_of`).

use crate::platform::mac::ffmpeg_bindings as sys;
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
                "FFmpeg's lib{name} is version {}, but the runtime needs {}.x at least {} (its declarations come from FFmpeg {}): rebuild with Source/Build.sh, or run Tools/Bindings again",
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
/// RGB 565, the game's pixel format, and for the window's video layer denoised at full
/// precision (`process`). Used on one thread at a time: the game's `Video` runs it on a worker
/// thread; the studies (`--dump-video`) call it directly.
///
/// Rules (see the top of this file): FFmpeg's structs are made and freed by FFmpeg and used
/// through pointers only.
pub struct Decoder {
    format: *mut sys::AVFormatContext,
    codec: *mut sys::AVCodecContext,
    packet: *mut sys::AVPacket,
    frame: *mut sys::AVFrame,
    scaler: *mut sys::SwsContext,
    /// The converter to BGRA 8 at full precision (no dithering, chroma interpolated), the
    /// video's own size: `source`.
    full_scaler: *mut sys::SwsContext,
    /// `source` (denoised) to `full`'s size, bicubic, with `--video-prescale`; null without it
    /// (the same size, or `display::double_rows`).
    doubler: *mut sys::SwsContext,
    /// The picture at full precision, the video's size, before the doubling.
    source: Vec<u32>,
    /// The picture shown last at full precision (`full_width` × `full_height`, 0xAARRGGBB) for the
    /// window's video layer (display.rs), not the game's dithered RGB 565 copy.
    pub full: Vec<u32>,
    /// `full`'s size (`display::video_full_size`: twice the height, the rows a line-doubled
    /// picture fills, and any `--video-prescale`).
    pub full_width: u32,
    pub full_height: u32,
    stream: i32,
    /// Seconds per timestamp unit of the stream.
    time_base: f64,
    /// The first frame's timestamp: the video's time 0 (ASF files start after a preroll).
    first_pts: Option<i64>,
    /// Decoded pictures, oldest first: up to `display::video_lookahead()` already shown (the
    /// look-ahead denoise's past), then those not yet shown, as many as the look-ahead needs
    /// (its future) and at least the next one. `next`: the first not yet shown.
    ahead: std::collections::VecDeque<Ahead>,
    next: usize,
    ended: bool,
    pub width: u32,
    pub height: u32,
    /// The length in seconds, as the file states it.
    pub duration: f64,
}

impl Decoder {
    /// Opens `path` and its picture stream's decoder.
    pub fn open(path: &std::path::Path) -> Result<Decoder, String> {
        let name = std::ffi::CString::new(path.to_string_lossy().as_bytes()).map_err(|_| "bad path".to_string())?;
        let mut v = Decoder {
            format: std::ptr::null_mut(),
            codec: std::ptr::null_mut(),
            packet: std::ptr::null_mut(),
            frame: std::ptr::null_mut(),
            scaler: std::ptr::null_mut(),
            full_scaler: std::ptr::null_mut(),
            doubler: std::ptr::null_mut(),
            source: Vec::new(),
            full: Vec::new(),
            full_width: 0,
            full_height: 0,
            stream: -1,
            time_base: 0.0,
            first_pts: None,
            ahead: std::collections::VecDeque::new(),
            next: 0,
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
            (v.full_width, v.full_height) = crate::platform::mac::display::video_full_size(v.width, v.height);
            v.full_scaler = sys::sws_getContext(
                v.width as i32,
                v.height as i32,
                (*v.codec).pix_fmt,
                v.width as i32,
                v.height as i32,
                sys::AVPixelFormat::AV_PIX_FMT_BGRA,
                (sys::SwsFlags::SWS_BICUBIC.0 | sys::SwsFlags::SWS_FULL_CHR_H_INT.0 | sys::SwsFlags::SWS_ACCURATE_RND.0) as i32,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
            );
            if v.full_scaler.is_null() {
                return Err("no converter to BGRA".into());
            }
            if v.full_width != v.width {
                v.doubler = sys::sws_getContext(
                    v.width as i32,
                    v.height as i32,
                    sys::AVPixelFormat::AV_PIX_FMT_BGRA,
                    v.full_width as i32,
                    v.full_height as i32,
                    sys::AVPixelFormat::AV_PIX_FMT_BGRA,
                    (sys::SwsFlags::SWS_BICUBIC.0 | sys::SwsFlags::SWS_ACCURATE_RND.0) as i32,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null(),
                );
                if v.doubler.is_null() {
                    return Err("no BGRA scaler".into());
                }
            }
            v.source = vec![0; v.width as usize * v.height as usize];
            v.full = vec![0; v.full_width as usize * v.full_height as usize];
        }
        Ok(v)
    }

    /// Decodes pictures into `ahead` until it holds `count` (or the file ends), each kept as the
    /// decoder's frame (for the game's copy) and at full precision (`full_scaler`, for the
    /// window's video layer).
    fn fill(&mut self, count: usize) {
        while self.ahead.len() < count && !self.ended {
            if !self.decode_next() {
                self.ended = true;
                break;
            }
            // SAFETY: `frame` holds a decoded picture; the converter was made for its size and
            // format, `rgb` is that big; the new frame takes over its buffers.
            unsafe {
                let pts = (*self.frame).best_effort_timestamp;
                self.first_pts.get_or_insert(pts);
                let mut rgb = vec![0u32; self.width as usize * self.height as usize];
                let dst = [rgb.as_mut_ptr() as *mut u8, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut()];
                let pitch = [self.width as i32 * 4, 0, 0, 0];
                sys::sws_scale(
                    self.full_scaler,
                    (*self.frame).data.as_ptr() as *const *const u8,
                    (*self.frame).linesize.as_ptr(),
                    0,
                    self.height as i32,
                    dst.as_ptr(),
                    pitch.as_ptr(),
                );
                crate::platform::mac::display::cover_part_block(&mut rgb, self.width as usize, self.height as usize);
                if crate::platform::mac::display::VIDEO_REMOVE_DITHER.load(std::sync::atomic::Ordering::Relaxed) {
                    crate::platform::mac::display::remove_dither(&mut rgb, self.width as usize, self.height as usize);
                }
                let deblock = crate::platform::mac::display::VIDEO_DEBLOCK.load(std::sync::atomic::Ordering::Relaxed);
                crate::platform::mac::display::deblock(&mut rgb, self.width as usize, self.height as usize, deblock);
                let means = if crate::platform::mac::display::video_lookahead() > 0 { crate::platform::mac::display::window_means(&rgb, self.width as usize, self.height as usize) } else { Vec::new() };
                let frame = sys::av_frame_alloc();
                if frame.is_null() {
                    sys::av_frame_unref(self.frame);
                    self.ended = true;
                    break;
                }
                sys::av_frame_move_ref(frame, self.frame);
                self.ahead.push_back(Ahead { pts, frame, rgb, means });
            }
        }
    }

    /// Drops the pictures before `k - radius` (shown, and out of the look-ahead's reach).
    fn trim(&mut self, k: usize, radius: usize) {
        for _ in 0..k.saturating_sub(radius) {
            if let Some(mut e) = self.ahead.pop_front() {
                // SAFETY: the frame was made by `fill` and is freed once.
                unsafe { sys::av_frame_free(&mut e.frame) };
                self.next -= 1;
            }
        }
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

    /// The next picture's time in seconds and its luma plane (width × height bytes, the
    /// decoder's own Y values, before any conversion), or None at the end (`--dump-video`, a
    /// study of how the videos were made). Not for use together with `show`.
    pub fn next_luma(&mut self) -> Option<(f64, Vec<u8>)> {
        self.next_planes(&[0])
    }

    /// The same for the colour planes (`--dump-video --chroma`): the U plane, then the V plane,
    /// each half the size each way (4:2:0), the decoder's own values. None also if the decoder
    /// doesn't give planar YUV 4:2:0.
    pub fn next_chroma(&mut self) -> Option<(f64, Vec<u8>)> {
        // SAFETY: `codec` is open.
        if unsafe { (*self.codec).pix_fmt } != sys::AVPixelFormat::AV_PIX_FMT_YUV420P {
            return None;
        }
        self.next_planes(&[1, 2])
    }

    /// The next picture's time and the given planes of it (0: Y at the video's size; 1, 2: U,
    /// V at half the size each way), one after the other.
    fn next_planes(&mut self, planes: &[usize]) -> Option<(f64, Vec<u8>)> {
        if !self.decode_next() {
            return None;
        }
        // SAFETY: `frame` holds a decoded picture; these MPEG-4 decoders give planar YUV, plane
        // p `linesize[p]` bytes per row, at least its width used (`next_chroma` checks 4:2:0).
        unsafe {
            let f = &*self.frame;
            let pts = f.best_effort_timestamp;
            let first = *self.first_pts.get_or_insert(pts);
            let mut out = Vec::new();
            for &p in planes {
                let (w, h) = if p == 0 { (self.width as usize, self.height as usize) } else { ((self.width as usize).div_ceil(2), (self.height as usize).div_ceil(2)) };
                let stride = f.linesize[p] as usize;
                for row in 0..h {
                    out.extend_from_slice(std::slice::from_raw_parts(f.data[p].add(row * stride), w));
                }
            }
            sys::av_frame_unref(self.frame);
            Some(((pts - first) as f64 * self.time_base, out))
        }
    }

    /// Makes `full` for the window's video layer from picture `k` of `ahead`: the look-ahead
    /// denoise (`display::denoise_window`, over the pictures around it, past and future), the
    /// spatial one (`display::nlmeans`, its strength from the picture's noise as decoded), then
    /// doubled in height if asked. The result before the doubling stays in `source`.
    fn process(&mut self, k: usize) {
        let radius = crate::platform::mac::display::video_lookahead();
        let (w, h) = (self.width as usize, self.height as usize);
        if radius > 0 {
            let from = k.saturating_sub(radius);
            let to = (k + radius + 1).min(self.ahead.len());
            let pictures: Vec<&[u32]> = self.ahead.range(from..to).map(|e| e.rgb.as_slice()).collect();
            let means: Vec<&[[f32; 3]]> = self.ahead.range(from..to).map(|e| e.means.as_slice()).collect();
            crate::platform::mac::display::denoise_window_with(&pictures, &means, k - from, &mut self.source, w, h);
        } else {
            self.source.copy_from_slice(&self.ahead[k].rgb);
        }
        let strength = crate::platform::mac::display::video_nlmeans();
        if strength > 0.0 {
            let noise = crate::platform::mac::display::noise_level(&self.ahead[k].rgb, w, h);
            let detail = crate::platform::mac::display::video_detail();
            let before = if detail > 0.0 { self.source.clone() } else { Vec::new() };
            crate::platform::mac::display::nlmeans(&mut self.source, w, h, noise, strength);
            crate::platform::mac::display::restore_detail(&mut self.source, &before, detail);
        }
        if self.doubler.is_null() && self.full_height != self.height {
            crate::platform::mac::display::double_rows(&self.source, &mut self.full, w);
        } else if self.doubler.is_null() {
            self.full.copy_from_slice(&self.source);
        } else {
            // SAFETY: the scaler was made for these sizes and formats; the buffers are that big.
            unsafe {
                let pitch = [self.width as i32 * 4, 0, 0, 0];
                let src = [self.source.as_ptr() as *const u8, std::ptr::null(), std::ptr::null(), std::ptr::null()];
                let dst = [self.full.as_mut_ptr() as *mut u8, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut()];
                let full_pitch = [self.full_width as i32 * 4, 0, 0, 0];
                sys::sws_scale(self.doubler, src.as_ptr(), pitch.as_ptr(), 0, self.height as i32, dst.as_ptr(), full_pitch.as_ptr());
            }
        }
    }

    /// The next picture, finished: its time, the game's copy and the video layer's pictures
    /// (`process`), or None at the end.
    pub fn next_picture(&mut self) -> Option<Picture> {
        let radius = crate::platform::mac::display::video_lookahead();
        self.fill(self.next + 1 + radius);
        let k = self.next;
        let pts = self.ahead.get(k)?.pts;
        self.next += 1;
        self.process(k);
        let (w, h) = (self.width as usize, self.height as usize);
        let mut game = vec![0u16; w * h];
        // SAFETY: the converter was made for this size and format; the frame holds a decoded
        // picture; `game` is width × height RGB 565 pixels.
        unsafe {
            let frame = self.ahead[k].frame;
            let dst = [game.as_mut_ptr() as *mut u8, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut()];
            let dst_pitch = [2 * w as i32, 0, 0, 0];
            sys::sws_scale(
                self.scaler,
                (*frame).data.as_ptr() as *const *const u8,
                (*frame).linesize.as_ptr(),
                0,
                h as i32,
                dst.as_ptr(),
                dst_pitch.as_ptr(),
            );
        }
        self.trim(k, radius);
        Some(Picture {
            time: (pts - self.first_pts.unwrap_or(pts)) as f64 * self.time_base,
            game,
            full: self.full.clone(),
            source: self.source.clone(),
        })
    }

    /// The next picture's time and its full-precision picture after all of the video layer's
    /// processing (`process`, before the doubling: width × height, 0xAARRGGBB), or None at
    /// the end (`--dump-video --processed`, the denoise study).
    pub fn next_processed(&mut self) -> Option<(f64, Vec<u32>)> {
        self.next_picture().map(|p| (p.time, p.source))
    }
}

/// A finished video picture (`Decoder::next_picture`).
pub struct Picture {
    /// Seconds from the first picture.
    pub time: f64,
    /// The game's copy: RGB 565, width × height, no padding.
    pub game: Vec<u16>,
    /// The window's video layer's picture (`Decoder::full`).
    pub full: Vec<u32>,
    /// The same before the doubling (`Decoder::source`).
    pub source: Vec<u32>,
}

// SAFETY: a Decoder's FFmpeg contexts and frames belong to it alone and are used by whichever
// one thread holds it (FFmpeg allows that); it is moved to the worker once and never shared.
unsafe impl Send for Decoder {}

/// How many finished pictures the worker keeps ready (`Video`).
const READY: usize = 4;

/// A video file as the game plays it: a `Decoder` on its own thread decodes, converts and
/// denoises the pictures ahead (up to `READY` finished), so the game's thread only copies them
/// (the denoise takes a few ms a picture, most of it waiting for the GPU's non-local means).
/// `show` waits for the next picture if
/// the worker hasn't finished it, and never skips one: the pictures and their order are the
/// same as without the worker, so deterministic runs stay deterministic.
pub struct Video {
    pub width: u32,
    pub height: u32,
    /// The length in seconds, as the file states it.
    pub duration: f64,
    /// The picture shown last at full precision for the window's video layer (`Decoder::full`).
    pub full: Vec<u32>,
    pub full_width: u32,
    pub full_height: u32,
    /// The same before the doubling (`Decoder::source`), `width` × `height`: the layer's picture
    /// for a video the game draws 1:1 (`display::find_video_picture`).
    pub source: Vec<u32>,
    pictures: Option<std::sync::mpsc::Receiver<Picture>>,
    /// The next picture, received but not due yet.
    waiting: Option<Picture>,
    /// The worker has sent its last picture.
    done: bool,
    worker: Option<std::thread::JoinHandle<()>>,
    /// How long `show` waited for the worker: in total, the longest wait, and how many times
    /// (`--log-video-waits`; wall-clock time, so not in deterministic logs by default).
    waited: (std::time::Duration, std::time::Duration, u32),
    /// Pictures shown (for the same log line).
    shown: u32,
}

/// `--log-video-waits`: when a video closes, log how long the game waited for its pictures.
pub static LOG_WAITS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

impl Video {
    /// Opens `path` (errors as `Decoder::open`) and starts the worker.
    pub fn open(path: &std::path::Path) -> Result<Video, String> {
        let mut decoder = Decoder::open(path)?;
        let (width, height, duration, full_width, full_height) = (decoder.width, decoder.height, decoder.duration, decoder.full_width, decoder.full_height);
        let (send, pictures) = std::sync::mpsc::sync_channel(READY);
        let worker = std::thread::Builder::new()
            .name("video".into())
            .spawn(move || {
                while let Some(p) = decoder.next_picture() {
                    if send.send(p).is_err() {
                        break; // the video was closed
                    }
                }
            })
            .map_err(|e| format!("no video thread: {e}"))?;
        Ok(Video {
            width,
            height,
            duration,
            full: vec![0; full_width as usize * full_height as usize],
            full_width,
            full_height,
            source: vec![0; width as usize * height as usize],
            pictures: Some(pictures),
            waiting: None,
            done: false,
            worker: Some(worker),
            waited: Default::default(),
            shown: 0,
        })
    }

    /// Whether the last picture has been shown.
    #[cfg(test)]
    pub fn ended(&self) -> bool {
        self.done && self.waiting.is_none()
    }

    /// The time of the next picture, received but not due yet; None if the worker hasn't sent
    /// it yet or the video has ended.
    pub fn next_time(&self) -> Option<f64> {
        self.waiting.as_ref().map(|p| p.time)
    }

    /// Shows the video at `time` seconds: decodes every picture up to that time and converts the
    /// latest into `pixels` (RGB 565, `pitch` bytes per row, at least width × height; rows that
    /// don't fit are left out). False if no new picture was due.
    pub fn show(&mut self, time: f64, pixels: &mut [u8], pitch: usize) -> bool {
        // The newest picture whose time has come (the ones before it are skipped).
        let mut due = None;
        loop {
            if self.waiting.is_none() && !self.done {
                let received = match self.pictures.as_ref().map(|r| r.try_recv()) {
                    Some(Err(std::sync::mpsc::TryRecvError::Empty)) => {
                        let start = std::time::Instant::now();
                        let p = self.pictures.as_ref().and_then(|r| r.recv().ok());
                        let wait = start.elapsed();
                        self.waited = (self.waited.0 + wait, self.waited.1.max(wait), self.waited.2 + 1);
                        p
                    }
                    Some(Ok(p)) => Some(p),
                    _ => None,
                };
                match received {
                    Some(p) => self.waiting = Some(p),
                    None => self.done = true,
                }
            }
            match &self.waiting {
                Some(p) if p.time <= time => due = self.waiting.take(),
                _ => break, // not yet (kept for later), or the end
            }
        }
        let Some(p) = due else { return false };
        let row = 2 * self.width as usize;
        for (y, line) in p.game.chunks_exact(self.width as usize).enumerate() {
            let Some(dst) = pixels.get_mut(y * pitch..y * pitch + row) else { break };
            for (d, s) in dst.chunks_exact_mut(2).zip(line) {
                d.copy_from_slice(&s.to_le_bytes());
            }
        }
        self.full = p.full;
        self.source = p.source;
        self.shown += 1;
        true
    }
}

impl Drop for Video {
    fn drop(&mut self) {
        // Closing the channel stops the worker at its next picture; then it is waited for, so
        // its FFmpeg contexts are freed before the file is opened again.
        self.pictures = None;
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
        if LOG_WAITS.load(std::sync::atomic::Ordering::Relaxed) {
            let (total, longest, times) = self.waited;
            eprintln!(
                "gorky17: video: {} pictures shown; waited for them {times} times, {:.1} ms in all, at most {:.1} ms",
                self.shown,
                total.as_secs_f64() * 1000.0,
                longest.as_secs_f64() * 1000.0
            );
        }
    }
}

/// A decoded picture waiting in `Decoder::ahead`: its timestamp, the decoder's frame (freed when
/// it leaves the queue) and the picture at full precision (BGRA 8, the video's size).
struct Ahead {
    pts: i64,
    frame: *mut sys::AVFrame,
    rgb: Vec<u32>,
    /// Its 3×3 means (`display::window_means`) for the look-ahead; empty while that is off.
    means: Vec<[f32; 3]>,
}

impl Drop for Decoder {
    fn drop(&mut self) {
        // SAFETY: each pointer is null or FFmpeg's, freed once with its own function.
        unsafe {
            if !self.scaler.is_null() {
                sys::sws_freeContext(self.scaler);
            }
            if !self.full_scaler.is_null() {
                sys::sws_freeContext(self.full_scaler);
            }
            if !self.doubler.is_null() {
                sys::sws_freeContext(self.doubler);
            }
            for e in self.ahead.iter_mut() {
                sys::av_frame_free(&mut e.frame);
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

/// The mixer's format (audio.rs): 44.1 kHz, stereo, 16-bit samples, interleaved (left, right).
/// Miles was started with it (`AIL_quick_startup(1, 0, 44100, 16, 2)`).
pub const MIX_RATE: u32 = 44_100;
/// FFmpeg's AV_NOPTS_VALUE (a C macro): "no timestamp".
const AV_NOPTS_VALUE: i64 = i64::MIN;

/// Converts sound into the mixer's format (libswresample).
struct Resampler {
    swr: *mut sys::SwrContext,
    rate: u32,
}

impl Resampler {
    fn new(rate: u32, channels: u32, format: sys::AVSampleFormat) -> Result<Resampler, String> {
        // SAFETY: the layouts are plain values FFmpeg fills (AVChannelLayout is not one of the
        // structs FFmpeg allocates); swr_alloc_set_opts2 makes the context, checked below.
        unsafe {
            let mut input: sys::AVChannelLayout = std::mem::zeroed();
            let mut output: sys::AVChannelLayout = std::mem::zeroed();
            sys::av_channel_layout_default(&mut input, channels as i32);
            sys::av_channel_layout_default(&mut output, 2);
            let mut swr = std::ptr::null_mut();
            let r = sys::swr_alloc_set_opts2(&mut swr, &output, sys::AVSampleFormat::AV_SAMPLE_FMT_S16, MIX_RATE as i32, &input, format, rate as i32, 0, std::ptr::null_mut());
            sys::av_channel_layout_uninit(&mut input);
            sys::av_channel_layout_uninit(&mut output);
            if r < 0 || swr.is_null() || sys::swr_init(swr) < 0 {
                if !swr.is_null() {
                    sys::swr_free(&mut swr);
                }
                return Err(format!("no sound converter from {rate} Hz, {channels} channels"));
            }
            Ok(Resampler { swr, rate })
        }
    }

    /// Converts `count` samples per channel (`data`: FFmpeg's plane pointers, or null to flush)
    /// and appends them to `out`.
    ///
    /// # Safety
    /// `data` must hold the planes of `count` samples in the format given to `new`.
    unsafe fn convert(&mut self, data: *const *const u8, count: usize, out: &mut Vec<i16>) {
        let room = count * MIX_RATE as usize / self.rate as usize + 256 + unsafe { sys::swr_get_delay(self.swr, MIX_RATE as i64) } as usize;
        let start = out.len();
        out.resize(start + 2 * room, 0);
        let dst = [out[start..].as_mut_ptr() as *mut u8];
        // SAFETY: `dst` has room for `room` stereo samples; the caller vouches for `data`.
        let got = unsafe { sys::swr_convert(self.swr, dst.as_ptr(), room as i32, data, count as i32) };
        out.truncate(start + 2 * got.max(0) as usize);
    }
}

impl Drop for Resampler {
    fn drop(&mut self) {
        // SAFETY: FFmpeg's context, freed once.
        unsafe { sys::swr_free(&mut self.swr) };
    }
}

/// The mix (stereo 32-bit float, interleaved, at MIX_RATE) converted to the output device's rate
/// as a continuous stream (libswresample's band-limited filter; audio.rs). It keeps the filter's
/// state between calls, so the pieces join without seams.
pub struct OutputResampler {
    swr: *mut sys::SwrContext,
    rate: u32,
}

// SAFETY: the context is used by one thread at a time (moved once into the audio thread).
unsafe impl Send for OutputResampler {}

impl OutputResampler {
    pub fn new(rate: u32) -> Result<OutputResampler, String> {
        // SAFETY: as Resampler::new.
        unsafe {
            let mut layout: sys::AVChannelLayout = std::mem::zeroed();
            sys::av_channel_layout_default(&mut layout, 2);
            let fmt = sys::AVSampleFormat::AV_SAMPLE_FMT_FLT;
            let mut swr = std::ptr::null_mut();
            let r = sys::swr_alloc_set_opts2(&mut swr, &layout, fmt, rate as i32, &layout, fmt, MIX_RATE as i32, 0, std::ptr::null_mut());
            sys::av_channel_layout_uninit(&mut layout);
            if r < 0 || swr.is_null() || sys::swr_init(swr) < 0 {
                if !swr.is_null() {
                    sys::swr_free(&mut swr);
                }
                return Err(format!("no sound converter from {MIX_RATE} to {rate} Hz"));
            }
            Ok(OutputResampler { swr, rate })
        }
    }

    /// How many output frames `frames` input frames can give at most (with what the filter holds).
    pub fn room(&self, frames: usize) -> usize {
        // SAFETY: a valid context.
        let delay = unsafe { sys::swr_get_delay(self.swr, self.rate as i64) }.max(0) as usize;
        frames * self.rate as usize / MIX_RATE as usize + delay + 32
    }

    /// Converts the stereo frames in `input` and appends the result to `out` (no allocation if
    /// `out` has capacity for `room(input.len() / 2)` more frames).
    pub fn convert(&mut self, input: &[f32], out: &mut Vec<f32>) {
        let room = self.room(input.len() / 2);
        let start = out.len();
        out.resize(start + 2 * room, 0.0);
        let src = [input.as_ptr() as *const u8];
        let dst = [out[start..].as_mut_ptr() as *mut u8];
        // SAFETY: `dst` has room for `room` stereo float frames, `src` holds input.len() / 2.
        let got = unsafe { sys::swr_convert(self.swr, dst.as_ptr(), room as i32, src.as_ptr(), (input.len() / 2) as i32) };
        out.truncate(start + 2 * got.max(0) as usize);
    }
}

impl Drop for OutputResampler {
    fn drop(&mut self) {
        // SAFETY: FFmpeg's context, freed once.
        unsafe { sys::swr_free(&mut self.swr) };
    }
}

/// 16-bit samples (interleaved, `channels` per frame, at `rate` Hz) in the mixer's format.
pub fn convert_pcm16(samples: &[i16], rate: u32, channels: u32) -> Result<Vec<i16>, String> {
    let mut r = Resampler::new(rate, channels, sys::AVSampleFormat::AV_SAMPLE_FMT_S16)?;
    let mut out = Vec::new();
    let planes = [samples.as_ptr() as *const u8];
    // SAFETY: one plane of interleaved 16-bit samples, `samples.len() / channels` per channel.
    unsafe {
        r.convert(planes.as_ptr(), samples.len() / channels as usize, &mut out);
        r.convert(std::ptr::null(), 0, &mut out);
    }
    Ok(out)
}

/// A whole MP3 file in memory (MPEG audio, any layer, rate and channels) in the mixer's format.
pub fn decode_mp3(data: &[u8]) -> Result<Vec<i16>, String> {
    // The parser reads up to AV_INPUT_BUFFER_PADDING_SIZE bytes past the end: a padded copy.
    let mut input = Vec::with_capacity(data.len() + sys::AV_INPUT_BUFFER_PADDING_SIZE as usize);
    input.extend_from_slice(data);
    input.resize(data.len() + sys::AV_INPUT_BUFFER_PADDING_SIZE as usize, 0);
    let mut out = Vec::new();
    let mut resampler: Option<Resampler> = None;
    // SAFETY: FFmpeg's calls in their documented order; every pointer comes from FFmpeg and is
    // checked; everything made here is freed before returning (also on errors, via `free`).
    unsafe {
        sys::av_log_set_level(sys::AV_LOG_QUIET);
        let decoder = sys::avcodec_find_decoder(sys::AVCodecID::AV_CODEC_ID_MP3);
        let mut codec = if decoder.is_null() { std::ptr::null_mut() } else { sys::avcodec_alloc_context3(decoder) };
        let parser = sys::av_parser_init(sys::AVCodecID::AV_CODEC_ID_MP3);
        let mut packet = sys::av_packet_alloc();
        let mut frame = sys::av_frame_alloc();
        let free = |codec: &mut *mut sys::AVCodecContext, packet: &mut *mut sys::AVPacket, frame: &mut *mut sys::AVFrame| {
            if !parser.is_null() {
                sys::av_parser_close(parser);
            }
            sys::av_frame_free(frame);
            sys::av_packet_free(packet);
            sys::avcodec_free_context(codec);
        };
        if codec.is_null() || parser.is_null() || packet.is_null() || frame.is_null() || sys::avcodec_open2(codec, decoder, std::ptr::null_mut()) < 0 {
            free(&mut codec, &mut packet, &mut frame);
            return Err("no MP3 decoder".into());
        }
        let mut at = 0usize;
        let mut failed = None;
        loop {
            // Cut the next frame; at the end, a call with no input returns the last one.
            let mut piece: *mut u8 = std::ptr::null_mut();
            let mut size = 0;
            let left = data.len() - at;
            let used = sys::av_parser_parse2(parser, codec, &mut piece, &mut size, input.as_ptr().add(at), left as i32, AV_NOPTS_VALUE, AV_NOPTS_VALUE, 0);
            if used < 0 {
                break;
            }
            at += used as usize;
            let end = left == 0 && size == 0;
            if size > 0 {
                (*packet).data = piece;
                (*packet).size = size;
                sys::avcodec_send_packet(codec, packet);
            } else if end {
                sys::avcodec_send_packet(codec, std::ptr::null()); // drain
            }
            while sys::avcodec_receive_frame(codec, frame) >= 0 {
                let f = &*frame;
                if resampler.is_none() {
                    match Resampler::new(f.sample_rate as u32, f.ch_layout.nb_channels as u32, sys::AVSampleFormat(f.format)) {
                        Ok(r) => resampler = Some(r),
                        Err(e) => failed = Some(e),
                    }
                }
                if let Some(r) = resampler.as_mut() {
                    r.convert(f.extended_data as *const *const u8, f.nb_samples as usize, &mut out);
                }
                sys::av_frame_unref(frame);
            }
            if end || failed.is_some() {
                break;
            }
        }
        if let Some(r) = resampler.as_mut() {
            r.convert(std::ptr::null(), 0, &mut out);
        }
        drop(resampler);
        free(&mut codec, &mut packet, &mut frame);
        if let Some(e) = failed {
            return Err(e);
        }
    }
    if out.is_empty() {
        return Err("no MP3 frames".into());
    }
    Ok(out)
}

/// The sound stream of a video file, whole, in the mixer's format, lined up with the pictures
/// (Video counts from the first picture's timestamp): silence put in front if the sound starts
/// later, samples dropped if earlier. Also returns how much later (seconds, negative: earlier).
/// None if the file has no sound stream.
pub fn decode_video_sound(path: &std::path::Path) -> Result<Option<(Vec<i16>, f64)>, String> {
    let name = std::ffi::CString::new(path.to_string_lossy().as_bytes()).map_err(|_| "bad path".to_string())?;
    let mut out = Vec::new();
    let mut resampler: Option<Resampler> = None;
    // SAFETY: FFmpeg's calls in their documented order, as in Video::open; everything made here
    // is freed before returning.
    unsafe {
        sys::av_log_set_level(sys::AV_LOG_QUIET);
        let mut format: *mut sys::AVFormatContext = std::ptr::null_mut();
        if sys::avformat_open_input(&mut format, name.as_ptr(), std::ptr::null(), std::ptr::null_mut()) < 0 {
            return Err(format!("FFmpeg can't open {}", path.display()));
        }
        let mut codec: *mut sys::AVCodecContext = std::ptr::null_mut();
        let mut packet = sys::av_packet_alloc();
        let mut frame = sys::av_frame_alloc();
        let mut failed = None;
        let mut decoder: *const sys::AVCodec = std::ptr::null();
        let index = if sys::avformat_find_stream_info(format, std::ptr::null_mut()) < 0 {
            -1
        } else {
            sys::av_find_best_stream(format, sys::AVMediaType::AVMEDIA_TYPE_AUDIO, -1, -1, &mut decoder, 0)
        };
        let mut none = index < 0 || decoder.is_null();
        // The first timestamp of each kind of stream, in seconds.
        let picture_index = sys::av_find_best_stream(format, sys::AVMediaType::AVMEDIA_TYPE_VIDEO, -1, -1, std::ptr::null_mut(), 0);
        let seconds = |stream: i32, pts: i64| {
            let tb = (**(*format).streams.add(stream as usize)).time_base;
            pts as f64 * tb.num as f64 / tb.den as f64
        };
        let (mut first_picture, mut first_sound): (Option<f64>, Option<f64>) = (None, None);
        if !none {
            let stream = *(*format).streams.add(index as usize);
            codec = sys::avcodec_alloc_context3(decoder);
            if codec.is_null() || packet.is_null() || frame.is_null() || sys::avcodec_parameters_to_context(codec, (*stream).codecpar) < 0 || sys::avcodec_open2(codec, decoder, std::ptr::null_mut()) < 0 {
                failed = Some("can't open the sound decoder".to_string());
            }
        }
        if !none && failed.is_none() {
            let mut draining = false;
            loop {
                if !draining {
                    if sys::av_read_frame(format, packet) < 0 {
                        sys::avcodec_send_packet(codec, std::ptr::null());
                        draining = true;
                    } else {
                        let (i, pts) = ((*packet).stream_index, (*packet).pts);
                        if pts != AV_NOPTS_VALUE {
                            if i == picture_index && first_picture.is_none() {
                                first_picture = Some(seconds(i, pts));
                            }
                            if i == index && first_sound.is_none() {
                                first_sound = Some(seconds(i, pts));
                            }
                        }
                        if i == index {
                            sys::avcodec_send_packet(codec, packet);
                        }
                        sys::av_packet_unref(packet);
                    }
                }
                let mut got_any = false;
                while sys::avcodec_receive_frame(codec, frame) >= 0 {
                    got_any = true;
                    let f = &*frame;
                    if resampler.is_none() {
                        match Resampler::new(f.sample_rate as u32, f.ch_layout.nb_channels as u32, sys::AVSampleFormat(f.format)) {
                            Ok(r) => resampler = Some(r),
                            Err(e) => failed = Some(e),
                        }
                    }
                    if let Some(r) = resampler.as_mut() {
                        r.convert(f.extended_data as *const *const u8, f.nb_samples as usize, &mut out);
                    }
                    sys::av_frame_unref(frame);
                }
                if failed.is_some() || (draining && !got_any) {
                    break;
                }
            }
            if let Some(r) = resampler.as_mut() {
                r.convert(std::ptr::null(), 0, &mut out);
            }
            none = out.is_empty() && failed.is_none();
        }
        drop(resampler);
        sys::av_frame_free(&mut frame);
        sys::av_packet_free(&mut packet);
        sys::avcodec_free_context(&mut codec);
        sys::avformat_close_input(&mut format);
        if let Some(e) = failed {
            return Err(e);
        }
        if none {
            return Ok(None);
        }
        let late = match (first_sound, first_picture) {
            (Some(s), Some(p)) => s - p,
            _ => 0.0,
        };
        let frames = (late.abs() * MIX_RATE as f64).round() as usize;
        if late > 0.0 {
            out.splice(0..0, std::iter::repeat_n(0i16, 2 * frames));
        } else {
            out.drain(..(2 * frames).min(out.len()));
        }
        Ok(Some((out, late)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sound_conversion() {
        // One second of 22,050 Hz mono becomes one second of 44.1 kHz stereo (within the
        // resampler's few samples of delay), both channels the same.
        let tone: Vec<i16> = (0..22_050).map(|i| ((i as f64 * 0.05).sin() * 10_000.0) as i16).collect();
        let out = convert_pcm16(&tone, 22_050, 1).unwrap();
        assert!((out.len() as i64 / 2 - 44_100).abs() < 64, "{}", out.len());
        assert!(out.chunks(2).all(|s| s[0] == s[1]));
        assert!(decode_mp3(&[0u8; 100]).is_err());
    }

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

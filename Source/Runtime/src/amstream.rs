//! DirectShow's multimedia streams (AMSTREAM.DLL on Windows): how the game plays its videos,
//! answered with FFmpeg (ffmpeg.rs) decoding into a DirectDraw surface.
//!
//! **What the game does** (RUNTIME.md, "DirectShow multimedia streams (`amstream.rs`)"):
//! `create_video_stream` (`f_00436940`) creates the multimedia stream (`CoCreateInstance`, via
//! ole32.rs), adds a video stream on its DirectDraw object and an audio stream, and opens the
//! file. `play_video` (`f_00436ae0`) gets the video stream's `IDirectDrawMediaStream`, creates one
//! sample with a surface DirectShow makes, starts the stream, and then on each tick of its
//! timer calls the sample's `Update` and the stream's `GetTime`, locks the sample's surface and
//! copies the picture into its own back buffer. The video ends when the time reaches the
//! duration (or on a key).
//!
//! **What we do:** `OpenFile` opens the file with FFmpeg (the path found the way the game's
//! other files are, files.rs). `CreateSample` makes an RGB 565 surface of the video's size
//! (ddraw.rs). The stream's time runs from `SetState(run)` on the runtime's clock (clock.rs, so
//! deterministic runs see the same frames). `Update` decodes every picture up to that time into
//! the surface. If the game added the **audio** stream, `OpenFile` also decodes the file's sound
//! stream whole (ffmpeg.rs, `decode_video_sound`) and `SetState(run)` starts it in the mixer
//! (miles.rs, audio.rs) at the same clock time as the pictures; stopping or releasing the stream
//! stops it.
//!
//! COM objects work as in ddraw.rs: 8 bytes in guest memory (the vtable pointer), method
//! addresses are placeholders named "AMSTREAM.DLL!Interface::Method", so `--trace` logs every
//! call and a method without a stand-in stops the run with its name.

use bridge::raw::{Cpu, arg, rd16, rd32, stdcall_return, wr32};
use crate::ddraw::{Guid, guid, guid_text, read_guid};
use crate::heap::Heap;

const CLSID_AMMULTIMEDIASTREAM: Guid = guid(0x49c47ce5, 0x9ba4, 0x11d0, [0x82, 0x12, 0x00, 0xc0, 0x4f, 0xc3, 0x2c, 0x45]);
const IID_IAMMULTIMEDIASTREAM: Guid = guid(0xbebe595c, 0x9a6f, 0x11d0, [0x8f, 0xde, 0x00, 0xc0, 0x4f, 0xd9, 0x18, 0x9d]);
const IID_IDIRECTDRAWMEDIASTREAM: Guid = guid(0xf4104fce, 0x9a70, 0x11d0, [0x8f, 0xde, 0x00, 0xc0, 0x4f, 0xd9, 0x18, 0x9d]);
const MSPID_PRIMARYVIDEO: Guid = guid(0xa35ff56a, 0x9fda, 0x11d0, [0x8f, 0xdf, 0x00, 0xc0, 0x4f, 0xd9, 0x18, 0x9d]);
const MSPID_PRIMARYAUDIO: Guid = guid(0xa35ff56b, 0x9fda, 0x11d0, [0x8f, 0xdf, 0x00, 0xc0, 0x4f, 0xd9, 0x18, 0x9d]);

const S_OK: u32 = 0;
const E_NOINTERFACE: u32 = 0x8000_4002;
const E_POINTER: u32 = 0x8000_4003;
const E_FAIL: u32 = 0x8000_4005;
const REGDB_E_CLASSNOTREG: u32 = 0x8004_0154;
/// MS_E_NOSTREAM: no stream of that purpose.
const MS_E_NOSTREAM: u32 = 0x8004_0402;
/// STREAMSTATE_RUN.
const STREAMSTATE_RUN: u32 = 1;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Interface {
    MultiMediaStream,
    /// The video stream: IMediaStream, extended by IDirectDrawMediaStream (one object, one
    /// vtable: IMediaStream's methods come first).
    VideoStream,
    /// The audio stream: an IMediaStream; its sound plays through the mixer (`sound`).
    AudioStream,
    Sample,
}

const IAMMULTIMEDIASTREAM_METHODS: [&str; 19] = [
    "QueryInterface", "AddRef", "Release", "GetInformation", "GetMediaStream", "EnumMediaStreams", "GetState", "SetState",
    "GetTime", "GetDuration", "Seek", "GetEndOfStreamEventHandle", "Initialize", "GetFilterGraph", "GetFilter",
    "AddMediaStream", "OpenFile", "OpenMoniker", "Render",
];
const IDIRECTDRAWMEDIASTREAM_METHODS: [&str; 15] = [
    "QueryInterface", "AddRef", "Release", "GetMultiMediaStream", "GetInformation", "SetSameFormat", "AllocateSample",
    "CreateSharedSample", "SendEndOfStream", "GetFormat", "SetFormat", "GetDirectDraw", "SetDirectDraw", "CreateSample",
    "GetTimePerFrame",
];
const IDIRECTDRAWSTREAMSAMPLE_METHODS: [&str; 10] = [
    "QueryInterface", "AddRef", "Release", "GetMediaStream", "GetSampleTimes", "SetSampleTimes", "Update",
    "CompletionStatus", "GetSurface", "SetRect",
];

impl Interface {
    fn name(self) -> &'static str {
        match self {
            Interface::MultiMediaStream => "IAMMultiMediaStream",
            Interface::VideoStream => "IDirectDrawMediaStream",
            Interface::AudioStream => "IMediaStream",
            Interface::Sample => "IDirectDrawStreamSample",
        }
    }

    fn methods(self) -> &'static [&'static str] {
        match self {
            Interface::MultiMediaStream => &IAMMULTIMEDIASTREAM_METHODS,
            Interface::VideoStream => &IDIRECTDRAWMEDIASTREAM_METHODS,
            Interface::AudioStream => &IDIRECTDRAWMEDIASTREAM_METHODS[..9], // IMediaStream's own
            Interface::Sample => &IDIRECTDRAWSTREAMSAMPLE_METHODS,
        }
    }
}

struct Object {
    addr: u32,
    interface: Interface,
    refs: u32,
    /// The multimedia stream this object belongs to (itself for the stream).
    owner: u32,
}

/// One multimedia stream: its streams, its video, its clock.
struct Stream {
    addr: u32,
    video_stream: u32,
    audio_stream: u32,
    video: Option<crate::ffmpeg::Video>,
    /// The sample's surface (ddraw.rs), once created.
    surface: u32,
    /// The runtime clock's counter (microseconds) when the stream started running.
    started: Option<u64>,
    /// The video's sound (the file's sound stream, in the mixer's format), if the game added an
    /// audio stream and the file has one. It plays through miles.rs's mixer while the stream runs.
    sound: Option<std::sync::Arc<Vec<i16>>>,
}

/// The mixer's voice for a stream's sound: apart from Miles' handles (miles.rs, 0x9000 + 4n).
fn sound_voice(stream: u32) -> u32 {
    0x8000_0000 | stream
}

#[derive(Default)]
pub struct AmStream {
    vtables: Vec<(Interface, u32)>,
    objects: Vec<Object>,
    streams: Vec<Stream>,
}

impl AmStream {
    /// When the newest playing video started (a stream set to run; the runtime clock's
    /// counter), or None: for scripted input (`video`).
    pub fn playing_since(&self) -> Option<u64> {
        self.streams.iter().filter_map(|s| s.started).max()
    }

    /// The newest playing video, if any: its sample surface (ddraw.rs; the decoded picture in
    /// RGB 565 that the game copies to the screen) and the same picture at full precision
    /// (`ffmpeg::Video::full`) with its size, for the window's video layer (display.rs).
    pub fn playing_picture(&self) -> Option<(u32, &[u32], usize, usize, &[u32])> {
        let s = self.streams.iter().filter(|s| s.started.is_some() && s.surface != 0).max_by_key(|s| s.started)?;
        let video = s.video.as_ref()?;
        Some((s.surface, &video.full, video.full_width as usize, video.full_height as usize, &video.source))
    }

    fn create(&mut self, heap: &mut Heap, interface: Interface, owner: u32) -> u32 {
        let vtable = match self.vtables.iter().find(|(i, _)| *i == interface) {
            Some(&(_, v)) => v,
            None => {
                let methods = interface.methods();
                let v = heap.alloc(0, 4 * methods.len() as u32, true).expect("guest heap full");
                for (n, m) in methods.iter().enumerate() {
                    wr32(v + 4 * n as u32, crate::kernel32::placeholder(&format!("AMSTREAM.DLL!{}::{m}", interface.name())));
                }
                self.vtables.push((interface, v));
                v
            }
        };
        let addr = heap.alloc(0, 8, true).expect("guest heap full");
        wr32(addr, vtable);
        let owner = if owner == 0 { addr } else { owner };
        self.objects.push(Object { addr, interface, refs: 1, owner });
        if crate::state().trace {
            eprintln!("  new {} object at {addr:#x}", interface.name());
        }
        addr
    }

    fn stream(&mut self, addr: u32) -> Option<&mut Stream> {
        self.streams.iter_mut().find(|s| s.addr == addr)
    }
}

/// CoCreateInstance for DirectShow's multimedia stream (ole32.rs): the new object, or the COM
/// error for any other class or interface.
pub fn create_instance(clsid: &Guid, iid: &Guid) -> Result<u32, u32> {
    if *clsid != CLSID_AMMULTIMEDIASTREAM {
        eprintln!("gorky17: warning: CoCreateInstance: class {} not known", guid_text(clsid));
        return Err(REGDB_E_CLASSNOTREG);
    }
    if *iid != IID_IAMMULTIMEDIASTREAM {
        eprintln!("gorky17: warning: CoCreateInstance: interface {} not known", guid_text(iid));
        return Err(E_NOINTERFACE);
    }
    let s = crate::state();
    let addr = s.amstream.create(&mut s.k32.heap, Interface::MultiMediaStream, 0);
    s.amstream.streams.push(Stream { addr, video_stream: 0, audio_stream: 0, video: None, surface: 0, started: None, sound: None });
    Ok(addr)
}

/// A NUL-terminated UTF-16 string in guest memory.
fn read_wstr(mut p: u32) -> String {
    let mut units = Vec::new();
    loop {
        let u = rd16(p);
        if u == 0 {
            break;
        }
        units.push(u);
        p += 2;
    }
    String::from_utf16_lossy(&units)
}

/// Seconds since the stream started running (0 before), on the runtime's clock.
fn stream_time(started: Option<u64>) -> f64 {
    match started {
        Some(t0) => crate::state().clock.counter().saturating_sub(t0) as f64 / 1e6,
        None => 0.0,
    }
}

/// Runs the AMSTREAM.DLL method `name`. False if it isn't one of these.
pub fn call(c: &mut Cpu, name: &str) -> bool {
    let Some(function) = name.strip_prefix("AMSTREAM.DLL!") else { return false };
    let Some((interface, method)) = function.split_once("::") else { return false };
    let s = crate::state();
    let trace = s.trace;
    let (am, heap) = (&mut s.amstream, &mut s.k32.heap);
    let this = arg(c, 0);
    let Some(i) = am.objects.iter().position(|o| o.addr == this) else {
        eprintln!("gorky17: warning: {interface}::{method} on {this:#x}, not one of our objects");
        stdcall_return(c, 1, E_POINTER);
        return true;
    };
    let (kind, owner) = (am.objects[i].interface, am.objects[i].owner);
    match method {
        "AddRef" => {
            am.objects[i].refs += 1;
            let refs = am.objects[i].refs;
            stdcall_return(c, 1, refs);
        }
        "Release" => {
            // At 0 references the object stays in memory (a late call is still caught); the
            // multimedia stream drops its video then.
            let o = &mut am.objects[i];
            o.refs = o.refs.saturating_sub(1);
            let refs = o.refs;
            if refs == 0 && kind == Interface::MultiMediaStream {
                am.streams.retain(|st| st.addr != this);
                let now = s.clock.now();
                crate::miles::audio().stop(now, sound_voice(this));
                if trace {
                    eprintln!("  multimedia stream {this:#x} released, its video closed");
                }
            }
            stdcall_return(c, 1, refs);
        }
        "QueryInterface" => {
            // (this, interface, out): the video stream answers IDirectDrawMediaStream itself.
            let (iid, out) = (read_guid(arg(c, 1)), arg(c, 2));
            if kind == Interface::VideoStream && iid == IID_IDIRECTDRAWMEDIASTREAM {
                am.objects[i].refs += 1;
                wr32(out, this);
                stdcall_return(c, 3, S_OK);
            } else {
                eprintln!("gorky17: warning: {interface}::QueryInterface: interface {} not known yet", guid_text(&iid));
                wr32(out, 0);
                stdcall_return(c, 3, E_NOINTERFACE);
            }
        }
        "Initialize" if kind == Interface::MultiMediaStream => {
            // (this, stream type, flags, filter graph): for reading; nothing to set up.
            stdcall_return(c, 4, S_OK);
        }
        "AddMediaStream" if kind == Interface::MultiMediaStream => {
            // (this, source object, purpose, flags, out stream or null).
            let (purpose, out) = (read_guid(arg(c, 2)), arg(c, 4));
            let (interface, which) = match purpose {
                MSPID_PRIMARYVIDEO => (Interface::VideoStream, "video"),
                MSPID_PRIMARYAUDIO => (Interface::AudioStream, "audio"),
                _ => {
                    eprintln!("gorky17: warning: AddMediaStream: purpose {} not known", guid_text(&purpose));
                    stdcall_return(c, 5, E_FAIL);
                    return true;
                }
            };
            let stream = am.create(heap, interface, this);
            let st = am.stream(this).expect("stream");
            if interface == Interface::VideoStream {
                st.video_stream = stream;
            } else {
                st.audio_stream = stream;
            }
            if out != 0 {
                am.objects.iter_mut().find(|o| o.addr == stream).expect("new").refs += 1;
                wr32(out, stream);
            }
            if trace {
                eprintln!("  {which} stream {stream:#x}");
            }
            stdcall_return(c, 5, S_OK);
        }
        "OpenFile" if kind == Interface::MultiMediaStream => {
            // (this, path (UTF-16), flags): the file found like the game's other files.
            let path = read_wstr(arg(c, 1));
            let found = s.files.host_path(&path);
            let result = match found.as_ref().map(|p| crate::ffmpeg::Video::open(p)) {
                Some(Ok(video)) => {
                    // Its sound, if the game asked for it (an audio stream added before).
                    let wants_sound = s.amstream.stream(this).expect("stream").audio_stream != 0;
                    let sound = match found.as_ref().filter(|_| wants_sound).map(|p| crate::ffmpeg::decode_video_sound(p)) {
                        Some(Ok(Some((samples, late)))) => Some((std::sync::Arc::new(samples), late)),
                        Some(Ok(None)) | None => None,
                        Some(Err(e)) => {
                            eprintln!("gorky17: warning: video \"{path}\": no sound: {e}");
                            None
                        }
                    };
                    let sound_text = match &sound {
                        Some((samples, late)) => format!(", sound {:.1} s from {:.3} s", samples.len() as f64 / 2.0 / crate::ffmpeg::MIX_RATE as f64, late),
                        None => String::new(),
                    };
                    let sound = sound.map(|(samples, _)| samples);
                    eprintln!(
                        "gorky17: video \"{path}\": {}x{}, {:.1} s{sound_text}",
                        video.width, video.height, video.duration
                    );
                    let st = s.amstream.stream(this).expect("stream");
                    st.video = Some(video);
                    st.sound = sound;
                    S_OK
                }
                Some(Err(e)) => {
                    eprintln!("gorky17: warning: video \"{path}\": {e}");
                    E_FAIL
                }
                None => {
                    eprintln!("gorky17: warning: video \"{path}\" not found");
                    E_FAIL
                }
            };
            stdcall_return(c, 3, result);
        }
        "GetMediaStream" if kind == Interface::MultiMediaStream => {
            // (this, purpose, out).
            let (purpose, out) = (read_guid(arg(c, 1)), arg(c, 2));
            let st = am.stream(this).expect("stream");
            let stream = match purpose {
                MSPID_PRIMARYVIDEO => st.video_stream,
                MSPID_PRIMARYAUDIO => st.audio_stream,
                _ => 0,
            };
            if stream == 0 {
                wr32(out, 0);
                stdcall_return(c, 3, MS_E_NOSTREAM);
            } else {
                am.objects.iter_mut().find(|o| o.addr == stream).expect("stream object").refs += 1;
                wr32(out, stream);
                stdcall_return(c, 3, S_OK);
            }
        }
        "SetState" if kind == Interface::MultiMediaStream => {
            // (this, state): running starts the stream's clock.
            let state = arg(c, 1);
            let now = s.clock.counter();
            let st = s.amstream.stream(this).expect("stream");
            st.started = if state == STREAMSTATE_RUN { Some(now) } else { None };
            // The sound starts with the pictures' clock (the same moment) and stops with it.
            let sound = st.sound.clone().filter(|_| state == STREAMSTATE_RUN);
            let at = std::time::Duration::from_micros(now);
            let audio = crate::miles::audio();
            match sound {
                Some(samples) => {
                    // The game's master volume for effects (`set_master_volume`, a double at
                    // 0x523ee0, 0.0-1.0, set from `mvolume`): the videos follow it too.
                    let master = if s.video_master_volume { f64::from_bits(rd32(0x523ee0) as u64 | (rd32(0x523ee4) as u64) << 32).clamp(0.0, 1.0) as f32 } else { 1.0 };
                    audio.play(at, sound_voice(this), samples, 1, master, master)
                }
                None => audio.stop(at, sound_voice(this)),
            }
            stdcall_return(c, 2, S_OK);
        }
        "GetDuration" | "GetTime" if kind == Interface::MultiMediaStream => {
            // (this, out STREAM_TIME): 100 ns units, 64 bits.
            let out = arg(c, 1);
            let st = am.stream(this).expect("stream");
            let (mut duration, started) = (st.video.as_ref().map_or(0.0, |v| v.duration), st.started);
            // --skip-videos-after: a shorter duration. The game's player (play_video,
            // f_00436ae0) ends a video when GetTime reaches GetDuration, as at its real end.
            if let Some(after) = s.skip_videos_after.map(|d| d.as_secs_f64()).filter(|&a| a < duration) {
                if method == "GetDuration" && trace {
                    eprintln!("  video ends after {after:.1} s of {duration:.1} s (--skip-videos-after)");
                }
                duration = after;
            }
            let seconds = if method == "GetDuration" { duration } else { stream_time(started) };
            let t = (seconds * 1e7) as u64;
            wr32(out, t as u32);
            wr32(out + 4, (t >> 32) as u32);
            stdcall_return(c, 2, S_OK);
        }
        "CreateSample" if kind == Interface::VideoStream => {
            // (this, surface or null, rect or null, flags, out sample): with no surface given,
            // one of the video's size in RGB 565 (the display's format).
            let (given, out) = (arg(c, 1), arg(c, 4));
            if given != 0 {
                eprintln!("gorky17: warning: CreateSample with the game's own surface: not supported yet");
                stdcall_return(c, 5, E_FAIL);
                return true;
            }
            let Some((w, h)) = am.stream(owner).and_then(|st| st.video.as_ref()).map(|v| (v.width, v.height)) else {
                stdcall_return(c, 5, E_FAIL);
                return true;
            };
            let surface = s.ddraw.create_video_surface(heap, w, h);
            let sample = s.amstream.create(heap, Interface::Sample, owner);
            s.amstream.stream(owner).expect("stream").surface = surface;
            wr32(out, sample);
            stdcall_return(c, 5, S_OK);
        }
        "GetSurface" if kind == Interface::Sample => {
            // (this, out surface, out rect): the surface (with a reference) and its whole size.
            let (out, rect) = (arg(c, 1), arg(c, 2));
            let surface = am.stream(owner).map_or(0, |st| st.surface);
            let size = s.ddraw.surface(surface).map(|sf| (sf.width, sf.height));
            let Some((w, h)) = size else {
                stdcall_return(c, 3, E_FAIL);
                return true;
            };
            s.ddraw.add_ref(surface);
            if out != 0 {
                wr32(out, surface);
            }
            if rect != 0 {
                for (k, v) in [0, 0, w, h].into_iter().enumerate() {
                    wr32(rect + 4 * k as u32, v);
                }
            }
            stdcall_return(c, 3, S_OK);
        }
        "Update" if kind == Interface::Sample => {
            // (this, flags, event, APC, APC data): the picture at the stream's time into the
            // sample's surface.
            let Some(st) = am.stream(owner) else {
                stdcall_return(c, 5, E_FAIL);
                return true;
            };
            let (started, surface) = (st.started, st.surface);
            let time = stream_time(started);
            let target = s.ddraw.surface(surface).map(|sf| (sf.pixels, sf.pitch));
            let st = s.amstream.stream(owner).expect("stream");
            let mut pause = None;
            if let (Some(video), Some((pixels, pitch))) = (st.video.as_mut(), target) {
                // SAFETY: the surface's pixels are `pitch * height` bytes of guest memory, made
                // for this video's size (CreateSample).
                let shown = unsafe { video.show(time, bridge::raw::base().add(pixels as usize), pitch as usize) };
                if shown && trace {
                    eprintln!("  video picture at {time:.2} s");
                }
                // Nothing new: the game's player (play_video, f_00436ae0) would copy the same
                // picture onto the screen again at once, thousands of times a second (a core
                // kept busy). In real time it waits here for the next picture instead, at most
                // one refresh, so keys and the video's end are seen as soon as before.
                if !shown {
                    let left = video.next_time().map_or(f64::INFINITY, |next| next - time);
                    pause = Some((left * 1000.0).ceil().clamp(1.0, (1000 / crate::clock::REFRESH_HZ) as f64) as u32);
                }
            }
            if let Some(ms) = pause.filter(|_| !s.clock.is_deterministic()) {
                crate::threads::sleep(ms);
            }
            stdcall_return(c, 5, S_OK);
        }
        _ => return false,
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn method_slots() {
        // The offsets play_video and create_video_stream call (VideoStream.c, Video.c).
        let slot = |i: Interface, offset: usize| i.methods()[offset / 4];
        let mms = Interface::MultiMediaStream;
        assert_eq!(
            [slot(mms, 0x10), slot(mms, 0x1c), slot(mms, 0x20), slot(mms, 0x24), slot(mms, 0x30), slot(mms, 0x3c), slot(mms, 0x40)],
            ["GetMediaStream", "SetState", "GetTime", "GetDuration", "Initialize", "AddMediaStream", "OpenFile"]
        );
        assert_eq!(slot(Interface::VideoStream, 0x34), "CreateSample");
        assert_eq!([slot(Interface::Sample, 0x18), slot(Interface::Sample, 0x20)], ["Update", "GetSurface"]);
        // The GUIDs as the game's own copies (ShowGuids.py, RunReports "the five GUIDs").
        assert_eq!(guid_text(&CLSID_AMMULTIMEDIASTREAM), "49c47ce5-9ba4-11d0-8212-00c04fc32c45");
        assert_eq!(guid_text(&MSPID_PRIMARYVIDEO), "a35ff56a-9fda-11d0-8fdf-00c04fd9189d");
    }

    /// The first start-up video, decoded with FFmpeg: its size and length as the ASF header
    /// states them (AsfInfo.py: 480x256, 6.7 s), pictures up to the end.
    #[test]
    fn decodes_logo_asf() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Game/avi/logo.asf");
        let mut video = crate::ffmpeg::Video::open(&path).expect("logo.asf");
        assert_eq!((video.width, video.height), (480, 256));
        assert!((video.duration - 6.7).abs() < 0.1, "duration {}", video.duration);
        let pitch = 480 * 2;
        let mut pixels = vec![0u8; pitch * 256];
        let mut pictures = 0;
        let mut t = 0.0;
        while !video.ended() && t < 20.0 {
            // SAFETY: the buffer is pitch * height bytes.
            if unsafe { video.show(t, pixels.as_mut_ptr(), pitch) } {
                pictures += 1;
            }
            t += 0.01;
        }
        assert!(video.ended(), "reached the end");
        assert!(pictures > 50, "{pictures} pictures");
        assert!(pixels.iter().any(|&b| b != 0), "the last picture isn't all black");
    }

    /// The look-ahead queue (ffmpeg.rs, `Video::ahead`) loses no picture and keeps their order:
    /// the processed pictures come in the same number and at the same times as the decoder's.
    #[test]
    fn lookahead_queue_keeps_every_picture() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Game/avi/logo.asf");
        let mut plain = crate::ffmpeg::Decoder::open(&path).expect("logo.asf");
        let mut times = Vec::new();
        while let Some((t, _)) = plain.next_luma() {
            times.push(t);
        }
        let mut processed = crate::ffmpeg::Decoder::open(&path).expect("logo.asf");
        let mut seen = Vec::new();
        while let Some((t, p)) = processed.next_processed() {
            assert_eq!(p.len(), 480 * 256);
            seen.push(t);
        }
        assert!(times.len() > 50, "{} pictures", times.len());
        assert_eq!(seen, times);
    }
}

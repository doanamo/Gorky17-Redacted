//! Generates the runtime's Rust declarations of the C libraries it calls, with bindgen, from
//! those libraries' own headers. The output is committed (PROJECT.md, conventions),
//! so building the game never needs bindgen or libclang; this tool runs again only when a
//! library's version changes.
//!
//! Each binding set lists exactly what the runtime uses (functions, types, constants); bindgen
//! adds the types those need. No comments are copied from the headers: the files hold only
//! declarations (struct layouts, function signatures, constants).
//!
//! Binding sets:
//!   ffmpeg   Build/FFmpeg/include (BuildGame.sh) -> Source/Runtime/src/platform/mac/ffmpeg_bindings.rs
//!
//! Usage (from the project folder): cargo run --offline --release \
//!     --manifest-path Tools/Bindings/Cargo.toml -- ffmpeg [BuildDir [Output]]
//! BuildDir defaults to Build, Output to the file named above (TestRuntime.sh writes elsewhere and
//! compares, to prove the committed file is up to date).
//! Needs libclang (part of the command line tools) and the macOS SDK (`xcrun --show-sdk-path`).

use bindgen::{EnumVariation, Formatter, RustEdition, RustTarget};
use std::path::{Path, PathBuf};
use std::process::Command;

/// What the runtime uses from FFmpeg: open an ASF file, read its packets, cut MP3 sounds into
/// frames, decode pictures and sound, convert pictures (libswscale) and sound (libswresample), and check versions.
const FFMPEG_HEADERS: &[&str] = &[
    "libavformat/avformat.h",
    "libavcodec/avcodec.h",
    "libavutil/avutil.h",
    "libavutil/error.h",
    "libavutil/frame.h",
    "libavutil/channel_layout.h",
    "libswscale/swscale.h",
    "libswresample/swresample.h",
];
const FFMPEG_FUNCTIONS: &[&str] = &[
    // versions (the runtime checks them against the constants below at start-up)
    "avformat_version", "avcodec_version", "avutil_version", "swscale_version", "swresample_version",
    "avutil_license",
    // logging and errors
    "av_log_set_level", "av_strerror",
    // the file and its streams
    "avformat_open_input", "avformat_find_stream_info", "av_find_best_stream", "av_read_frame",
    "av_seek_frame", "avformat_close_input",
    // decoding
    "avcodec_find_decoder", "avcodec_alloc_context3", "avcodec_parameters_to_context",
    "avcodec_open2", "avcodec_send_packet", "avcodec_receive_frame", "avcodec_flush_buffers",
    "avcodec_free_context",
    // the game's MP3 sounds, in memory: cut into frames for the decoder (Miles, miles.rs)
    "av_parser_init", "av_parser_parse2", "av_parser_close",
    "av_packet_alloc", "av_packet_unref", "av_packet_free",
    "av_frame_alloc", "av_frame_unref", "av_frame_move_ref", "av_frame_free",
    // pictures into the game's pixels
    "sws_getContext", "sws_scale", "sws_freeContext",
    // sound into the mixer's format
    "swr_alloc_set_opts2", "swr_init", "swr_convert", "swr_get_delay", "swr_free",
    "av_channel_layout_default", "av_channel_layout_uninit",
];
const FFMPEG_TYPES: &[&str] = &[
    "AVFormatContext", "AVStream", "AVCodecParameters", "AVCodecContext", "AVFrame", "AVPacket",
    "AVRational", "AVMediaType", "AVPixelFormat", "AVSampleFormat", "AVCodecID", "AVChannelLayout",
    "SwsFlags",
];
const FFMPEG_CONSTANTS: &[&str] = &[
    "LIBAV(FORMAT|CODEC|UTIL)_VERSION_(MAJOR|MINOR|MICRO)",
    "LIBSW(SCALE|RESAMPLE)_VERSION_(MAJOR|MINOR|MICRO)",
    "AV_LOG_(QUIET|ERROR|WARNING|INFO)",
    "AVSEEK_FLAG_BACKWARD",
    "SWS_(BILINEAR|POINT|FAST_BILINEAR)",
    "AV_TIME_BASE",
    "AV_INPUT_BUFFER_PADDING_SIZE",
];
/// Structs FFmpeg allocates (av_frame_alloc, av_packet_alloc, avcodec_alloc_context3,
/// avformat_open_input...): never made in Rust.
const FFMPEG_ALLOCATED: &[&str] = &[
    "AVFrame", "AVPacket", "AVCodecContext", "AVFormatContext", "AVStream", "AVCodecParameters",
];
/// Types used only through pointers: their fields stay hidden, so their layout can't be misread.
const FFMPEG_OPAQUE: &[&str] = &[
    "AVClass", "AVIOContext", "AVCodec", "AVCodecInternal", "AVInputFormat", "AVOutputFormat",
    "AVDictionary", "AVBufferRef", "AVFrameSideData", "AVPacketSideData", "AVProgram",
    "AVChapter", "AVStreamGroup", "AVCodecDescriptor", "AVHWAccel", "AVFilmGrainParams",
    "SwsContext", "SwrContext", "AVIOInterruptCB", "AVCodecParserContext", "AVCodecParser",
];

fn project_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().expect("project folder")
}

fn sdk_path() -> String {
    let out = Command::new("xcrun").arg("--show-sdk-path").output().expect("xcrun");
    String::from_utf8(out.stdout).expect("SDK path").trim().to_string()
}

/// The FFmpeg version the headers come from: BuildGame.sh's FFMPEG_VERSION.
fn ffmpeg_version(root: &Path) -> String {
    let script = std::fs::read_to_string(root.join("Source/BuildGame.sh")).expect("Source/BuildGame.sh");
    script.lines().find_map(|l| l.strip_prefix("FFMPEG_VERSION=")).expect("FFMPEG_VERSION= in BuildGame.sh").to_string()
}

fn ffmpeg(root: &Path, build: &Path, out: Option<PathBuf>) {
    let include = build.join("FFmpeg/include");
    if !include.join("libavcodec/avcodec.h").exists() {
        panic!("{} has no FFmpeg headers: run Source/BuildGame.sh first", include.display());
    }
    let version = ffmpeg_version(root);
    let out = out.unwrap_or_else(|| root.join("Source/Runtime/src/platform/mac/ffmpeg_bindings.rs"));
    let wrapper: String = FFMPEG_HEADERS.iter().map(|h| format!("#include <{h}>\n")).collect();

    let mut b = bindgen::Builder::default()
        .header_contents("ffmpeg_wrapper.h", &wrapper)
        .clang_arg(format!("-I{}", include.display()))
        .clang_arg(format!("-isysroot{}", sdk_path()))
        .clang_arg("--target=arm64-apple-macos")
        .rust_target(RustTarget::stable(85, 0).expect("Rust target"))
        .rust_edition(RustEdition::Edition2024)
        .generate_comments(false)
        .layout_tests(true)
        .derive_default(true)
        // Enums as newtypes with constants: a value the headers didn't list stays harmless.
        .default_enum_style(EnumVariation::NewType { is_bitfield: false, is_global: false })
        .formatter(Formatter::Rustfmt)
        .raw_line(format!(
            "// Generated by Tools/Bindings (bindgen {}) from the headers of FFmpeg {version}\n\
             // (BuildGame.sh). Don't edit: change Tools/Bindings/src/main.rs and run it again.\n\
             // Declarations only (no FFmpeg code); FFmpeg is LGPL 2.1 or later.",
            "0.73.2"
        ))
        .raw_line(format!("pub const FFMPEG_VERSION: &str = \"{version}\";"));
    for f in FFMPEG_FUNCTIONS {
        b = b.allowlist_function(f);
    }
    for t in FFMPEG_TYPES {
        b = b.allowlist_type(t);
    }
    for c in FFMPEG_CONSTANTS {
        b = b.allowlist_var(c);
    }
    // Opaque types must be listed too: marking a type opaque doesn't make bindgen write it.
    // No Default for structs only FFmpeg may allocate: their size isn't part of FFmpeg's ABI,
    // so a later compatible release may have grown them (ffmpeg.rs, "Rules").
    for t in FFMPEG_ALLOCATED {
        b = b.no_default(*t);
    }
    for t in FFMPEG_OPAQUE {
        b = b.allowlist_type(t).opaque_type(t);
    }
    let bindings = b.generate().expect("bindgen failed");
    bindings.write_to_file(&out).expect("write the bindings");
    let text = std::fs::read_to_string(&out).expect("read the bindings");
    println!("ffmpeg: {} ({} lines) from FFmpeg {version}", out.strip_prefix(root).unwrap_or(&out).display(), text.lines().count());
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let root = project_root();
    let build = root.join(args.get(1).map(String::as_str).unwrap_or("Build"));
    match args.first().map(String::as_str) {
        Some("ffmpeg") => ffmpeg(&root, &build, args.get(2).map(PathBuf::from)),
        _ => {
            eprintln!("usage: bindings ffmpeg [BuildDir [Output]]");
            std::process::exit(2);
        }
    }
}

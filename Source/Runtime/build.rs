//! Links the recompiled game and our C into the executable. Both are made by BuildGame.sh:
//! <Build>/Objects/game.o (the game, never committed) and <Build>/Objects/native.o.
//! The folder is GORKY_OBJECTS, or Build/Objects at the project root.
//! FFmpeg's libraries (BuildFFmpeg.sh) are next to it, in <Build>/FFmpeg/lib, and are linked
//! dynamically (the LGPL: they stay separate, replaceable files). The program finds them through
//! two search paths: @executable_path/FFmpeg/lib (<Build>/gorky17) and, for the unit tests run
//! from Cargo's target folder, the folder's full path. The release (Phase 6) will carry them in
//! the app bundle instead.

use std::path::PathBuf;

fn main() {
    let objects = std::env::var("GORKY_OBJECTS").map(PathBuf::from).unwrap_or_else(|_| {
        PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("../../Build/Objects")
    });
    for object in ["game.o", "native.o"] {
        let path = objects.join(object);
        if !path.exists() {
            panic!("{} is missing: run BuildGame.sh first", path.display());
        }
        println!("cargo:rustc-link-arg={}", path.display());
        println!("cargo:rerun-if-changed={}", path.display());
    }
    let ffmpeg = objects.join("../FFmpeg/lib");
    if !ffmpeg.join("libavcodec.dylib").exists() {
        panic!("{} has no FFmpeg libraries: run BuildFFmpeg.sh (or BuildGame.sh) first", ffmpeg.display());
    }
    let ffmpeg = ffmpeg.canonicalize().unwrap();
    println!("cargo:rustc-link-search=native={}", ffmpeg.display());
    for lib in ["avformat", "avcodec", "avutil", "swscale", "swresample"] {
        println!("cargo:rustc-link-lib=dylib={lib}");
    }
    println!("cargo:rustc-link-arg=-Wl,-rpath,@executable_path/FFmpeg/lib");
    println!("cargo:rustc-link-arg=-Wl,-rpath,{}", ffmpeg.display());
    println!("cargo:rerun-if-changed={}", ffmpeg.display());
    // Apple's MetalFX (part of macOS): the spatial upscaler of `--filter metalfx` (direct3d.rs),
    // called through the Objective-C runtime, so no binding crate.
    println!("cargo:rustc-link-lib=framework=MetalFX");
    println!("cargo:rerun-if-env-changed=GORKY_OBJECTS");
    println!("cargo:rerun-if-changed=../Native/hooks.txt");
}

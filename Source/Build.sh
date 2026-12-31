#!/bin/bash
# Builds the game from the user's own gorky17.exe, and the launcher:
#   1. the recompiler translates every function into C   -> <BuildDir>/Generated/
#   2. clang compiles each C file (all CPU cores)           -> <BuildDir>/Objects/*.o
#      (code_NNN.c: the functions; dispatch.c: guest address -> function, for indirect calls)
#   3. the objects are combined into one                    -> <BuildDir>/Objects/game.o
#   4. our own C (Source/Native/src: exceptions...) is compiled    -> <BuildDir>/Objects/native.o
#   5. FFmpeg, for the videos (below: downloads and builds it once)  -> <BuildDir>/FFmpeg/
#   6. the upscaling models (below: downloads them once)    -> Data/Upscalers/
#   7. the Rust runtime (Source/Runtime) links them all into the program  -> <BuildDir>/Game
#      (FFmpeg's libraries stay separate files, found next to the program: <BuildDir>/FFmpeg/lib)
#   8. the launcher (Source/Launcher), which edits the settings and starts the program  -> <BuildDir>/Launcher
# Run it from the project folder: <BuildDir>/Game [--trace] [--stop-at-winmain]
# Each step skips what is up to date (by contents, see "Compile"): with nothing changed, a run
# takes a second or two. To build everything again from nothing, delete <BuildDir>/Objects.
# Nothing in <BuildDir> is ever committed: it is the game's code in another form.
#
# Usage (from anywhere): Source/Build.sh [--final] [--launcher-only] [BuildDir]      default: Build,
#                                                                       with --final Build/Final
#   --final: the build for players: the runtime and the launcher optimized as one piece each, which
#            compiles them whole at every change. Without it both are compiled incrementally, only
#            what changed (cargo's profiles `final` and `release`, in their Cargo.toml). It has a
#            folder of its own, so it never replaces the program everyday work uses.
#   --launcher-only: only step 8 (RunLauncher.sh, while no game folder is chosen yet)
# Needs the game folder chosen in the launcher (the setting game-folder, Tools/GameFolder.sh).
# Needs Tools/Analysis/Data (committed: Functions.json and Exceptions.json, made by Ghidra from GOG's
# gorky17.exe, which the chosen game must be; Tools/Analysis/Scripts/AnalysisData.sh) and clang; for the downloads and FFmpeg's first build curl, shasum, tar and make (all part of macOS
# and its command line tools).
#
# FFmpeg: the minimal, LGPL-only FFmpeg the game's videos need (Decisions.md, "Runtime"):
#   1. downloads the official release tarball from ffmpeg.org   -> Build/Downloads/ (shared by
#      every build folder, so a test build doesn't download it again)
#   2. checks its SHA-256 against the one recorded below
#   3. unpacks it                                                 -> <BuildDir>/FFmpegSource/
#   4. configures and builds only what the videos use, as shared libraries
#                                                                 -> <BuildDir>/FFmpeg/{include,lib}
# FFmpeg's source is never tracked: this script is the record of which release and which settings.
# FFmpeg is used unmodified. Nothing here is GPL or nonfree: configure is run without --enable-gpl,
# --enable-version3 or --enable-nonfree, and the check at the end proves the result is
# "LGPL version 2.1 or later".
#
# What the videos need (Tools/Analysis/Scripts/AsfInfo.py):
#   container  ASF                       demuxer asf
#   video      MS-MPEG-4 v3 (MP43)       decoder msmpeg4v3   (14 files)
#              MS-MPEG-4 v1 (MPG4)       decoder msmpeg4v1   (incubus.asf)
#   sound      WMA v1                    decoder wmav1       (14 files)
#              MP3                       decoder mp3float, parser mpegaudio (incubus.asf)
#   libswscale     converts the decoded pictures (YUV) into the game's 16-bit pixels
#   libswresample  converts the decoded sound into the mixer's format (R4)
#   protocol file  so FFmpeg can open a file by name (read-only)
#
# The libraries' install name is @rpath/<name>, so the program finds them wherever it ships them
# (they stay separate files the user can replace with their own FFmpeg build, as the LGPL asks).
#
# The upscaling models (`--neural-upscaler-model`; Source/Runtime/src/render/upscale_model/network.rs) are files of weights
# by Philip Hofmann, from his pages on huggingface.co, each from one revision and checked against the SHA-256 recorded
# below. They are safetensors files, which hold only names and numbers and no code; his .pth files can run code when
# loaded and are never used. The game runs without them, so a failed download only leaves the model out.
set -euo pipefail

FFMPEG_VERSION=9.0.2
FFMPEG_URL="https://ffmpeg.org/releases/ffmpeg-$FFMPEG_VERSION.tar.xz"
# Recorded at the first download. A different file is refused.
FFMPEG_SHA256=8c3850283eb25fa026482078a04051e0be17347b09ef81a0849bec15a96e002e

FFMPEG_CONFIGURE=(
    --disable-everything --disable-autodetect
    --disable-programs --disable-doc --disable-network
    --disable-avdevice --disable-avfilter
    --enable-shared --disable-static
    --enable-demuxer=asf
    --enable-decoder=msmpeg4v3,msmpeg4v1,wmav1,mp3float
    --enable-parser=mpegaudio
    --enable-protocol=file
    --enable-swscale --enable-swresample
    --cc=clang --arch=aarch64
    --install-name-dir=@rpath
)

# File, its page and revision, its path there, SHA-256.
UPSCALE_MODELS=(
    # CC-BY-4.0
    "4xNomosWebPhoto_RealPLKSR.safetensors 4xNomosWebPhoto_RealPLKSR 49d5da19489e645e870eb076ea84815471f27ef4 4xNomosWebPhoto_RealPLKSR.safetensors 9be0228f98156a100d6636d99b373ed2785b999723f9adc4cca504329ab157f2"
    # Apache-2.0
    "4x_NERVE_OTF_gan.safetensors NERVE f61758b67f7fd14b778f4ce93fc2694d2295b3a9 models/4x_NERVE_OTF_gan.safetensors b1c0c041293ec0d327ee3b59253cd27177190c403760fe1f0e8f88084e6a2faf"
    # CC-BY-4.0
    "4xNomosUni_span_multijpg.safetensors 4xNomosUni_span_multijpg eb7c9845fb088203dcc9b5d94735c2a5f6b6213a 4xNomosUni_span_multijpg.safetensors 3bedff643a1ba51b12e0174ebca62649a930ae3e7b0868be9706d8659d4d32a2"
)

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"
launcher_only=false
profile=release  # cargo's profile, and the folder under target/ its programs are in
build=""
while [ $# -gt 0 ]; do
    case "$1" in
        --launcher-only) launcher_only=true ;;
        --final) profile=final ;;
        -*) echo "Build: unknown option $1" >&2; exit 1 ;;
        *) build="$1" ;;
    esac
    shift
done
[ -n "$build" ] || { build=Build; [ $profile = release ] || build=Build/Final; }

build_launcher() {  # step 8, alone with --launcher-only (the launcher needs no game folder)
    mkdir -p "$build"
    echo "== The launcher (Source/Launcher)"
    cargo build --profile "$profile" --offline --manifest-path Source/Launcher/Cargo.toml
    if cmp -s "Source/Launcher/target/$profile/launcher" "$build/Launcher"; then
        echo "launcher: $build/Launcher (unchanged)"
    else
        cp "Source/Launcher/target/$profile/launcher" "$build/Launcher.new"
        mv -f "$build/Launcher.new" "$build/Launcher"
        echo "launcher: $build/Launcher (updated)"
    fi
}
if $launcher_only; then
    build_launcher
    exit 0
fi

EXE="$(Tools/GameFolder.sh)/gorky17.exe"  # the game the player chose (the setting game-folder)
FUNCS=Tools/Analysis/Data/Functions.json
EXCEPTIONS=Tools/Analysis/Data/Exceptions.json
Tools/Analysis/Scripts/AnalysisData.sh check "$EXE"  # the exe the data was made from, or stop
RC=Tools/Recompiler/target/release/recompiler
CC="clang -std=c11 -O2 -Wall -Wextra -Werror -ISource/Native/include -I$build/Generated"

echo "== Build the recompiler"
# Cargo is not --quiet: a step that compiles and links shows "Compiling <crate>" while it works and
# "Finished ... in <time>" after (the same line, in a fraction of a second, when nothing changed).
cargo build --release --offline --manifest-path Tools/Recompiler/Cargo.toml

echo "== Translate gorky17.exe into C"
# Always regenerated (under a second); what changed is found below by each file's contents.
rm -rf "$build/Generated"
mkdir -p "$build/Objects/Native"
$RC generate "$EXE" "$FUNCS" "$EXCEPTIONS" "$build/Generated" Source/Native/hooks.txt Source/Bridge/src | tee "$build/Objects/generate.txt"

# Only what changed is compiled again. Each object <name>.o has a key file <name>.key: a
# fingerprint (MD5) of the compiler options, every header and its own C file. An object whose key
# is missing or different is compiled again; the others are kept. Contents, not file dates, so a
# regenerated but identical file costs nothing. game.o and native.o are made again only when one
# of their objects changed; unchanged, their file date stays and cargo has nothing to relink.
headers_key="$( (echo "$CC"; cat Source/Native/include/*.h Source/Native/src/*.h "$build/Generated"/*.h) | md5 -q)"
stale_list() {  # stale_list <object folder> <C files...>: prints "<C file> <object> <key>" to compile
    local dir="$1"; shift
    for src in "$@"; do
        local o="$dir/$(basename "$src" .c)" key
        key="$( (echo "$headers_key"; cat "$src") | md5 -q)"
        if [ ! -f "$o.o" ] || [ "$(cat "$o.key" 2>/dev/null)" != "$key" ]; then echo "$src $o $key"; fi
    done
}
remove_orphans() {  # remove_orphans <object folder> <source folder>: objects whose C file is gone
    for k in "$1"/*.key; do
        [ -e "$k" ] || continue
        local name="$(basename "$k" .key)"
        [ -f "$2/$name.c" ] || rm -f "$1/$name.o" "$1/$name.key" "$1/$name.log"
    done
}
compile() {  # compile <list file>: one clang per line, all CPU cores at once; FAILED lines on errors
    # On success the key is written last, so a stopped build never leaves a key without its object.
    xargs -P "$(sysctl -n hw.ncpu)" -n 3 sh -c \
        "rm -f \"\$2.key\"; if $CC -c \"\$1\" -o \"\$2.o\" 2> \"\$2.log\"; then echo \"\$3\" > \"\$2.key\"; else rm -f \"\$2.o\"; echo \"compile FAILED: \$1 (see \$2.log)\"; fi" _ < "$1"
}
# game.o and native.o keep the combined key of their objects in game.sum and native.sum (not .key:
# remove_orphans would take them for objects whose C file is gone).
combined_key() { cat "$@" | md5 -q; }  # combined_key <key files...>

echo "== Compile"
remove_orphans "$build/Objects" "$build/Generated"
stale_list "$build/Objects" "$build/Generated"/*.c > "$build/Objects/stale.txt"
compile "$build/Objects/stale.txt" | tee "$build/Objects/compile.txt"
echo "compiled $(wc -l < "$build/Objects/stale.txt" | tr -d ' ') of $(ls "$build/Generated"/*.c | wc -l | tr -d ' ') files" | tee -a "$build/Objects/compile.txt"
if grep -q FAILED "$build/Objects/compile.txt"; then
    exit 1
fi

echo "== Combine"
key="$(combined_key "$build/Objects"/code_*.key "$build/Objects/dispatch.key")"
if [ ! -f "$build/Objects/game.o" ] || [ "$(cat "$build/Objects/game.sum" 2>/dev/null)" != "$key" ]; then
    ld -r -o "$build/Objects/game.o" "$build/Objects"/code_*.o "$build/Objects/dispatch.o"
    echo "$key" > "$build/Objects/game.sum"
else
    echo "game.o: up to date"
fi
echo "game.o: $(nm "$build/Objects/game.o" | grep -c ' T _f_' | tr -d ' ') functions; needs from the runtime: $(nm -u "$build/Objects/game.o" | sed 's/^_//' | paste -sd, -)"

echo "== Native C (our own code, kept apart from the game's)"
remove_orphans "$build/Objects/Native" Source/Native/src
stale_list "$build/Objects/Native" Source/Native/src/*.c > "$build/Objects/Native/stale.txt"
compile "$build/Objects/Native/stale.txt" | tee "$build/Objects/Native/compile.txt"
if grep -q FAILED "$build/Objects/Native/compile.txt"; then
    exit 1
fi
key="$(combined_key "$build/Objects/Native"/*.key)"
if [ ! -f "$build/Objects/native.o" ] || [ "$(cat "$build/Objects/native.sum" 2>/dev/null)" != "$key" ]; then
    ld -r -o "$build/Objects/native.o" "$build/Objects/Native"/*.o
    echo "$key" > "$build/Objects/native.sum"
    echo "native.o: compiled $(wc -l < "$build/Objects/Native/stale.txt" | tr -d ' ') of $(ls Source/Native/src/*.c | wc -l | tr -d ' ') files"
else
    echo "native.o: up to date"
fi
echo "native.o: provides $(nm "$build/Objects/native.o" | grep ' T ' | sed 's/.* _//' | paste -sd, -)"

# FFmpeg's steps. Runs in a subshell (its own folder and variables); returns at once when the
# version and settings are those of the last build (the stamp BuildSettings.txt).
build_ffmpeg() (
    build="$(mkdir -p "$1" && cd "$1" && pwd)"
    downloads="$root/Build/Downloads"
    tarball="$downloads/ffmpeg-$FFMPEG_VERSION.tar.xz"
    source="$build/FFmpegSource/ffmpeg-$FFMPEG_VERSION"
    prefix="$build/FFmpeg"
    stamp="$prefix/BuildSettings.txt"
    settings="$FFMPEG_VERSION ${FFMPEG_CONFIGURE[*]}"

    if [ -f "$stamp" ] && [ "$(cat "$stamp")" = "$settings" ]; then
        echo "FFmpeg $FFMPEG_VERSION: already built in $prefix"
        exit 0
    fi

    echo "== Download FFmpeg $FFMPEG_VERSION"
    mkdir -p "$downloads"
    if [ ! -f "$tarball" ]; then
        curl --fail --location --proto '=https' --output "$tarball.part" "$FFMPEG_URL"
        mv "$tarball.part" "$tarball"
    fi
    actual="$(shasum -a 256 "$tarball" | cut -d' ' -f1)"
    if [ -z "$FFMPEG_SHA256" ]; then
        echo "first download: SHA-256 $actual"
        echo "Record it as FFMPEG_SHA256= in Source/Build.sh, then run again."
        exit 1
    fi
    if [ "$actual" != "$FFMPEG_SHA256" ]; then
        echo "SHA-256 mismatch for $tarball: $actual, expected $FFMPEG_SHA256" >&2
        exit 1
    fi
    echo "SHA-256 ok: $actual"

    echo "== Unpack"
    rm -rf "$build/FFmpegSource" "$prefix"
    mkdir -p "$build/FFmpegSource"
    tar -xf "$tarball" -C "$build/FFmpegSource"

    echo "== Configure"
    cd "$source"
    ./configure --prefix="$prefix" "${FFMPEG_CONFIGURE[@]}" > "$build/FFmpegSource/configure.txt"

    echo "== Build ($(sysctl -n hw.ncpu) jobs)"
    make -j "$(sysctl -n hw.ncpu)" > "$build/FFmpegSource/make.txt" 2>&1 || {
        tail -30 "$build/FFmpegSource/make.txt" >&2
        exit 1
    }
    make install > "$build/FFmpegSource/install.txt" 2>&1
    cd "$root"

    echo "== Check"
    # Each line is compared with what this build must be; any difference stops the script.
    failed=0
    expect() {  # expect <what> <expected> <actual>
        if [ "$3" = "$2" ]; then echo "ok   $1: $3"; else echo "DIFF $1: $3 (expected $2)"; failed=1; fi
    }
    list() { sed -n "s/.*&ff_\(.*\)_$2,/\1/p" "$source/$1" | paste -sd, -; }
    expect license "LGPL version 2.1 or later" "$(sed -n 's/^#define FFMPEG_LICENSE "\(.*\)"$/\1/p' "$source/config.h")"
    expect demuxers asf "$(list libavformat/demuxer_list.c demuxer)"
    # h263: FFmpeg's MS-MPEG-4 decoders are built on its H.263 decoder (configure: msmpeg4dec_select).
    expect decoders h263,msmpeg4v1,msmpeg4v3,mp3float,wmav1 "$(list libavcodec/codec_list.c decoder)"
    expect parsers mpegaudio "$(list libavcodec/parser_list.c parser)"
    expect protocols file "$(list libavformat/protocol_list.c protocol)"
    libs=(); total=0
    for lib in "$prefix"/lib/lib*.dylib; do
        [ -L "$lib" ] && continue
        name="$(otool -D "$lib" | tail -1)"; libs+=("${name#@rpath/}")
        total=$(( total + $(stat -f %z "$lib") ))
        # Besides each other, only parts of macOS. configure links these three frameworks into
        # libavutil on every Mac, even with --disable-autodetect; the features that use them
        # (VideoToolbox, AudioToolbox, AVFoundation) are off.
        expect "$(basename "$lib") needs" libSystem.B.dylib,CoreFoundation,CoreVideo,CoreMedia \
            "$(otool -L "$lib" | tail -n +2 | awk '{print $1}' | grep -v '^@rpath/' | xargs -n1 basename | paste -sd, -)"
    done
    expect libraries "libavcodec.63.dylib libavformat.63.dylib libavutil.61.dylib libswresample.7.dylib libswscale.10.dylib" "${libs[*]}"
    expect "size under 4 MB" yes "$([ "$total" -lt 4194304 ] && echo yes || echo "no, $(( total / 1024 )) KB")"
    echo "size: $(( total / 1024 )) KB"
    if [ "$failed" != 0 ]; then
        echo "FFmpeg build is not what it should be" >&2
        exit 1
    fi
    echo "$settings" > "$stamp"
    echo "FFmpeg $FFMPEG_VERSION built in $prefix"
)

echo "== FFmpeg (for the videos)"
build_ffmpeg "$build"

echo "== The upscaling models"
sha() { shasum -a 256 "$1" | cut -d' ' -f1; }
mkdir -p Data/Upscalers
for model in "${UPSCALE_MODELS[@]}"; do
    read -r file page revision path expected <<< "$model"
    file="Data/Upscalers/$file"
    if [ -f "$file" ] && [ "$(sha "$file")" = "$expected" ]; then
        echo "$file: up to date"
        continue
    fi
    if ! curl --fail --location --proto '=https' --silent --show-error --output "$file.part" "https://huggingface.co/Phips/$page/resolve/$revision/$path"; then
        rm -f "$file.part"
        echo "warning: $file: not downloaded; the game runs without this model" >&2
        continue
    fi
    actual="$(sha "$file.part")"
    if [ "$actual" != "$expected" ]; then
        rm -f "$file.part"
        echo "SHA-256 mismatch for $file: $actual, expected $expected" >&2
        exit 1
    fi
    mv -f "$file.part" "$file"
    echo "$file: downloaded, SHA-256 ok"
done

echo "== The program: the Rust runtime linked with game.o, native.o and FFmpeg"
# "Compiling runtime" covers both compiling the changed Rust code and linking the program.
GORKY_OBJECTS="$(cd "$build/Objects" && pwd)" cargo build --profile "$profile" --offline --manifest-path Source/Runtime/Cargo.toml
# Never overwrite the file of a running program in place: macOS kills it. Copy to a new file and
# rename it over the old one: the rename is atomic (a relaunch at any moment finds a whole program),
# the old file stays with the running game until it quits, and the next start gets the new one.
# An unchanged program is left alone. Beside it, Build.txt says when it was built, from which
# commit and the port's version (Source/Version.txt) ("+changes": the checkout had uncommitted changes to tracked files), which battle replays
# record and the launcher shows; kept in a file so a new commit doesn't recompile the runtime. An
# unchanged program keeps its date and commit, unless the commit was "+changes" (the changes now
# committed: the same program from that commit).
commit="$(git rev-parse --short=10 HEAD 2>/dev/null || echo unknown)"
git diff --quiet HEAD 2>/dev/null || commit="$commit+changes"
version="$(tr -d '[:space:]' < Source/Version.txt)"  # compiled into the program too (settings::VERSION)
info="$build/Build.txt"
if cmp -s "Source/Runtime/target/$profile/gorky17" "$build/Game"; then
    echo "program: $build/Game (unchanged)"
    old_commit="$(sed -n 's/^commit //p' "$info" 2>/dev/null)"
    old_built="$(sed -n 's/^built //p' "$info" 2>/dev/null)"
    case "$old_commit" in
        ""|*+changes) printf 'built %s\ncommit %s\nport-version %s\n' "${old_built:-$(date '+%Y-%m-%d %H-%M-%S')}" "$commit" "$version" > "$info" ;;
    esac
else
    cp "Source/Runtime/target/$profile/gorky17" "$build/Game.new"
    printf 'built %s\ncommit %s\nport-version %s\n' "$(date '+%Y-%m-%d %H-%M-%S')" "$commit" "$version" > "$info"
    mv -f "$build/Game.new" "$build/Game"
    echo "program: $build/Game (updated, commit $commit)"
fi
rm -f "$build/Commit.txt"

build_launcher

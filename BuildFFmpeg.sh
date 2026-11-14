#!/bin/bash
# Builds the minimal, LGPL-only FFmpeg the game's videos need (PROJECT.md, decision log 2026-11-14):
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
# (they stay separate files the user can replace, as the LGPL asks).
#
# Usage (from anywhere): ./BuildFFmpeg.sh [BuildDir]      default: Build
# Needs: curl, shasum, tar, clang, make (all part of macOS and its command line tools).
# Runs again only when the version or the settings change.
set -euo pipefail

VERSION=9.0.2
URL="https://ffmpeg.org/releases/ffmpeg-$VERSION.tar.xz"
# Recorded at the first download (2026-11-14). A different file is refused.
SHA256=8c3850283eb25fa026482078a04051e0be17347b09ef81a0849bec15a96e002e

CONFIGURE=(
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

root="$(cd "$(dirname "$0")" && pwd)"
cd "$root"
build="$(mkdir -p "${1:-Build}" && cd "${1:-Build}" && pwd)"
downloads="$root/Build/Downloads"
tarball="$downloads/ffmpeg-$VERSION.tar.xz"
source="$build/FFmpegSource/ffmpeg-$VERSION"
prefix="$build/FFmpeg"
stamp="$prefix/BuildSettings.txt"
settings="$VERSION ${CONFIGURE[*]}"

if [ -f "$stamp" ] && [ "$(cat "$stamp")" = "$settings" ]; then
    echo "FFmpeg $VERSION: already built in $prefix"
    exit 0
fi

echo "== Download FFmpeg $VERSION"
mkdir -p "$downloads"
if [ ! -f "$tarball" ]; then
    curl --fail --location --proto '=https' --output "$tarball.part" "$URL"
    mv "$tarball.part" "$tarball"
fi
actual="$(shasum -a 256 "$tarball" | cut -d' ' -f1)"
if [ -z "$SHA256" ]; then
    echo "first download: SHA-256 $actual"
    echo "Record it as SHA256= in BuildFFmpeg.sh, then run again."
    exit 1
fi
if [ "$actual" != "$SHA256" ]; then
    echo "SHA-256 mismatch for $tarball: $actual, expected $SHA256" >&2
    exit 1
fi
echo "SHA-256 ok: $actual"

echo "== Unpack"
rm -rf "$build/FFmpegSource" "$prefix"
mkdir -p "$build/FFmpegSource"
tar -xf "$tarball" -C "$build/FFmpegSource"

echo "== Configure"
cd "$source"
./configure --prefix="$prefix" "${CONFIGURE[@]}" > "$build/FFmpegSource/configure.txt"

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
echo "FFmpeg $VERSION built in $prefix"

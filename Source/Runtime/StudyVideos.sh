#!/bin/bash
# The cinematics study (Source/Runtime/RESULTS.md, "Cinematics: the video layer"): checks every
# number it documents. Decodes four videos with the built game (`--dump-video`: luma planes, in
# Build/Video, read-only on Game/), measures them with VideoFields.py (picture rate, detail down
# vs across, field shifts, grain), then plays the opening cutscene (ReproVideo.sh) and measures
# what the game draws outside the video's rows with VideoBands.py. Then the grain the video
# layer's denoise works on (VideoPattern.py, VideoNoiseByLevel.py) and what the denoise does
# (`--dump-video --processed` of the opening with each part off and on: VideoFlicker.py,
# VideoSmear.py). Logs in Build/Logs/Videos/. Needs Build/gorky17 (BuildGame.sh). About ten
# minutes.
# Usage: Source/Runtime/StudyVideos.sh
set -euo pipefail
root="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$root"
source Tools/Analysis/Scripts/Expect.sh
P="python3 -I Tools/Analysis/Scripts"
logs=Build/Logs/Videos
mkdir -p Build/Video "$logs"
for v in intro guard2 topware introkon; do
    Build/gorky17 --dump-video "Game/avi/$v.asf" "Build/Video/$v.luma" 2>> "$logs/Dump.txt"
    $P/VideoFields.py "Build/Video/$v.luma" > "$logs/VideoFields_$v.txt"
done
r() { grep "^RESULT $1.luma: $2" "$logs/VideoFields_$1.txt" | sed "s/^RESULT $1.luma: //"; }
expect "intro: size, pictures, rate"       "$(r intro '640')"   "640x180, 647 pictures, 15.00 a second"
expect "guard2: size, pictures, rate"      "$(r guard2 '640')"  "640x180, 553 pictures, 15.00 a second"
expect "topware: size, pictures, rate"     "$(r topware '640')" "640x320, 187 pictures, 15.00 a second"
expect "introkon: size, pictures, rate"    "$(r introkon '640')" "640x180, 1659 pictures, 15.00 a second"
expect "intro: detail down/across"         "$(r intro detail | grep -oE 'ratio.*')"   "ratio down/across 1.51"
expect "guard2: detail down/across"        "$(r guard2 detail | grep -oE 'ratio.*')"  "ratio down/across 1.46"
expect "topware: detail down/across"       "$(r topware detail | grep -oE 'ratio.*')" "ratio down/across 1.11"
expect "intro: field shifts, gain"         "$(r intro still)"   "still pairs 40, best shifts -0.50: 0, -0.25: 0, +0.00: 36, +0.25: 0, +0.50: 4; mean gain over no shift 0.001"
expect "guard2: field shifts, gain"        "$(r guard2 still)"  "still pairs 40, best shifts -0.50: 0, -0.25: 0, +0.00: 40, +0.25: 0, +0.50: 0; mean gain over no shift 0.000"
expect "topware: field shifts, gain"       "$(r topware still)" "still pairs 40, best shifts -0.50: 0, -0.25: 0, +0.00: 39, +0.25: 1, +0.50: 0; mean gain over no shift 0.000"
expect "intro: the +0.5 pairs are its first" "$(grep -E '^  pair .*best shift \+0\.50' "$logs/VideoFields_intro.txt" | awk '{print $2}' | tr -d : | paste -sd, -)" "0/1,1/2,2/3,3/4"
expect "grain: introkon"                   "$(r introkon grain)" "grain (checkerboard part) mean 0.34; alike in still pairs: correlation 0.73"
expect "grain: intro"                      "$(r intro grain)"    "grain (checkerboard part) mean 0.41; alike in still pairs: correlation 0.89"
expect "grain: guard2"                     "$(r guard2 grain)"   "grain (checkerboard part) mean 0.42; alike in still pairs: correlation 0.99"
expect "grain: topware"                    "$(r topware grain)"  "grain (checkerboard part) mean 0.41; alike in still pairs: correlation 0.83"

# The opening cutscene as the game draws it: nothing above the video, the caption below it in
# 5 of 95 screens, the lines between the video's rows always black.
# Unfiltered (the video layer's denoise and grain off), so its pictures (video_N.bmp, MetalFX's
# input) show the grain as decoded for VideoNoiseByLevel.py below.
Source/Runtime/ReproVideo.sh --video-lookahead 0 --video-nlmeans 0 --video-grain 0 > "$logs/ReproVideo.txt"
$P/VideoBands.py Build/Repro/VideoScreens/screen_*.bmp > "$logs/VideoBands.txt"
expect "opening: bands"                    "$(grep '^RESULT' "$logs/VideoBands.txt")" "RESULT 95 screens: with something above 0, in the video rows 92, below 5, with lit odd rows 0"
expect "opening: video layer on and off"   "$(grep 'video layer' Build/Repro/Video.txt | sed 's/^  video layer //' | paste -sd, -)" "on at screen 1,off at screen 36823"
expect "opening: window pictures"          "$(ls Build/Repro/VideoScreens | grep -c '^window_' | tr -d ' ')" 92

# The grain: not a fixed pattern (averaged over a video it mostly cancels, and its stretches
# don't look alike), about 3 times as strong in the dark (screen 8000: the opening's dark
# start; 16000: a bright shot), and mostly carried over from picture to picture in still shots
# ("alike in still pairs" above: the compression copies unchanged blocks).
for v in introkon guard2; do
    $P/VideoPattern.py "Build/Video/$v.luma" > "$logs/VideoPattern_$v.txt"
done
pt() { grep "^RESULT $1.luma: $2" "$logs/VideoPattern_$1.txt" | sed "s/^RESULT $1.luma: //"; }
expect "pattern: introkon kept"            "$(pt introkon '128' | grep -oE 'kept.*')" "kept 0.35"
expect "pattern: guard2 kept"              "$(pt guard2 '139' | grep -oE 'kept.*')"   "kept 0.17"
expect "pattern: introkon stretches"       "$(pt introkon stretches)" "stretches alike: correlation min 0.00, mean 0.11"
# The colour planes carry little grain of their own: no colour-specific filter needed.
Build/gorky17 --dump-video Game/avi/introkon.asf Build/Video/introkon.chroma --chroma 2>> "$logs/Dump.txt"
$P/VideoChroma.py Build/Video/introkon.luma Build/Video/introkon.chroma > "$logs/Chroma.txt"
expect "colour: grain and flicker by plane" "$(grep -oE 'luma grain.*' "$logs/Chroma.txt")" "luma grain 1.37, flicker 0.89; U grain 0.24, flicker 0.17; V grain 0.26, flicker 0.18"
$P/VideoNoiseByLevel.py Build/Repro/VideoScreens/video_008000.bmp Build/Repro/VideoScreens/video_016000.bmp > "$logs/NoiseByLevel.txt"
nl() { grep "video_$1.bmp" "$logs/NoiseByLevel.txt" | grep -oE "$2: [0-9]+ px, high-pass [0-9.]+" | sed 's/.*high-pass //'; }
expect "noise: dark scene, levels 0-23"    "$(nl 008000 0-23)" "2.82"
expect "noise: bright scene, levels 0-23"  "$(nl 016000 0-23)" "0.57"
expect "noise: bright scene, levels 96-255" "$(nl 016000 96-255)" "1.09"

# The denoise on the opening (introkon), each part off and on: the look-ahead alone, non-local
# means alone, both (the default). Dark still areas: grain, flicker, splats (coarse flicker);
# moving areas: how far the look-ahead moves the picture from the same without it (smear).
D=Build/Video/Denoise
mkdir -p $D
dump() { local n=$1; shift; Build/gorky17 "$@" --dump-video Game/avi/introkon.asf "$D/$n.luma" --processed 2>> "$logs/Dump.txt"; }
dump off --video-lookahead 0 --video-nlmeans 0
dump lookahead --video-nlmeans 0
dump nlmeans --video-lookahead 0
dump default
$P/VideoFlicker.py $D/off.luma $D/lookahead.luma $D/nlmeans.luma $D/default.luma > "$logs/Flicker.txt"
fl() { grep "^RESULT Denoise/$1.luma" "$logs/Flicker.txt" | grep -oE 'grain.*'; }
expect "denoise: off"                      "$(fl off)"       "grain 2.20, flicker 0.95, coarse flicker 1.00"
expect "denoise: look-ahead alone"         "$(fl lookahead)" "grain 2.10, flicker 0.49, coarse flicker 0.44"
expect "denoise: non-local means alone"    "$(fl nlmeans)"   "grain 0.74, flicker 0.52, coarse flicker 0.78"
expect "denoise: both (the default)"       "$(fl default)"   "grain 0.58, flicker 0.35, coarse flicker 0.33"
$P/VideoSmear.py $D/off.luma $D/lookahead.luma > "$logs/Smear.txt"
$P/VideoSmear.py $D/nlmeans.luma $D/default.luma >> "$logs/Smear.txt"
sm() { grep "^RESULT Denoise/$1.luma" "$logs/Smear.txt" | grep -oE 'coarse smear [0-9.]+, dark [0-9.]+'; }
expect "smear: look-ahead alone"           "$(sm lookahead)" "coarse smear 0.25, dark 0.37"
expect "smear: the default"                "$(sm default)"   "coarse smear 0.21, dark 0.28"
expect_summary "StudyVideos"

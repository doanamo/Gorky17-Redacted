#!/bin/bash
# The cinematics study (Runtime/SoundVideo.md, "Video layer"): checks every
# number it documents. Decodes four videos with the built game (`--dump-video`: luma planes, in
# Build/Video, read-only on the game folder), measures them with VideoFields.py (picture rate, detail down
# vs across, field shifts, grain), then plays the opening cutscene (ReproVideo.sh) and measures
# what the game draws outside the video's rows with VideoBands.py. Then the grain the video
# layer's denoise works on (VideoPattern.py, VideoNoiseByLevel.py) and what the denoise does
# (`--dump-video --processed` of the opening with each part off and on: VideoFlicker.py,
# VideoSmear.py), the dither weave (VideoSpectrum.py), the detail kept (VideoDetail.py,
# VideoLines.py), and the compression's block edges before and after deblocking
# (VideoBlocks.py). Logs in Build/Logs/Videos/. Needs Build/Game (Build.sh). Independent parts
# run side by side: about two minutes.
# Usage: Source/Verify/Measure/StudyVideos.sh
set -euo pipefail
root="$(cd "$(dirname "$0")/../../.." && pwd)"
cd "$root"
game="$(Tools/GameFolder.sh)" || exit 1  # the game the player chose (the setting game-folder)
source Tools/Analysis/Scripts/Expect.sh
P="python3 -I Tools/Analysis/Scripts"
logs=Build/Logs/Videos
mkdir -p Build/Video "$logs"
for v in intro guard2 topware introkon; do
    { Build/Game --dump-video "$game/avi/$v.asf" "Build/Video/$v.luma" 2>> "$logs/Dump.txt"
      $P/VideoFields.py "Build/Video/$v.luma" > "$logs/VideoFields_$v.txt"; } &
done
wait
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
Source/Verify/Repro/ReproVideo.sh --no-video-remove-dither --video-deblock 0 --video-lookahead 0 --video-nlmeans 0 --video-grain 0 > "$logs/ReproVideo.txt"
$P/VideoBands.py Build/Repro/VideoScreens/screen_*.bmp > "$logs/VideoBands.txt"
expect "opening: bands"                    "$(grep '^RESULT' "$logs/VideoBands.txt")" "RESULT 95 screens: with something above 0, in the video rows 92, below 5, with lit odd rows 0"
expect "opening: video layer on and off"   "$(grep 'video layer' Build/Repro/Video.txt | sed 's/^  video layer //' | paste -sd, -)" "on at screen 1,off at screen 36822"
expect "opening: window pictures"          "$(ls Build/Repro/VideoScreens | grep -c '^window_' | tr -d ' ')" 92

# The grain: not a fixed pattern (averaged over a video it mostly cancels, and its stretches
# don't look alike), about 3 times as strong in the dark (screen 8000: the opening's dark
# start; 16000: a bright shot), and mostly carried over from picture to picture in still shots
# ("alike in still pairs" above: the compression copies unchanged blocks).
for v in introkon guard2; do
    $P/VideoPattern.py "Build/Video/$v.luma" > "$logs/VideoPattern_$v.txt" &
done
wait
pt() { grep "^RESULT $1.luma: $2" "$logs/VideoPattern_$1.txt" | sed "s/^RESULT $1.luma: //"; }
expect "pattern: introkon kept"            "$(pt introkon '128' | grep -oE 'kept.*')" "kept 0.35"
expect "pattern: guard2 kept"              "$(pt guard2 '139' | grep -oE 'kept.*')"   "kept 0.17"
expect "pattern: introkon stretches"       "$(pt introkon stretches)" "stretches alike: correlation min 0.00, mean 0.11"
# The colour planes carry little grain of their own: no colour-specific filter needed.
Build/Game --dump-video "$game/avi/introkon.asf" Build/Video/introkon.chroma --chroma 2>> "$logs/Dump.txt"
$P/VideoChroma.py Build/Video/introkon.luma Build/Video/introkon.chroma > "$logs/Chroma.txt"
expect "colour: grain and flicker by plane" "$(grep -oE 'luma grain.*' "$logs/Chroma.txt")" "luma grain 1.37, flicker 0.89; U grain 0.24, flicker 0.17; V grain 0.26, flicker 0.18"
$P/VideoNoiseByLevel.py Build/Repro/VideoScreens/video_008000.bmp Build/Repro/VideoScreens/video_016000.bmp > "$logs/NoiseByLevel.txt"
nl() { grep "video_$1.bmp" "$logs/NoiseByLevel.txt" | grep -oE "$2: [0-9]+ px, high-pass [0-9.]+" | sed 's/.*high-pass //'; }
expect "noise: dark scene, levels 0-23"    "$(nl 008000 0-23)" "2.70"
expect "noise: bright scene, levels 0-23"  "$(nl 016000 0-23)" "0.50"
expect "noise: bright scene, levels 96-255" "$(nl 016000 96-255)" "0.97"

# The denoise on the opening (introkon), each part off and on (without deblocking, as when it
# was measured): the look-ahead alone, non-local means alone, both. Then the default (deblocking
# too) below. Dark still areas: grain, flicker, splats (coarse flicker);
# moving areas: how far the look-ahead moves the picture from the same without it (smear).
D=Build/Video/Denoise
mkdir -p $D
dump() { local n=$1; shift; Build/Game "$@" --dump-video "$game/avi/introkon.asf" "$D/$n.luma" --processed 2>> "$logs/Dump.txt"; }
dump off --no-video-remove-dither --video-deblock 0 --video-lookahead 0 --video-nlmeans 0 &
dump undithered --video-deblock 0 --video-lookahead 0 --video-nlmeans 0 &
dump lookahead --video-deblock 0 --video-nlmeans 0 &
dump nlmeans --video-deblock 0 --video-lookahead 0 &
dump default --video-deblock 0 &
dump deblock &
wait
$P/VideoFlicker.py $D/off.luma $D/undithered.luma $D/lookahead.luma $D/nlmeans.luma $D/default.luma > "$logs/Flicker.txt"
fl() { grep "^RESULT Denoise/$1.luma" "$logs/Flicker.txt" | grep -oE 'grain.*'; }
expect "denoise: off"                      "$(fl off)"       "grain 2.17, flicker 0.94, coarse flicker 1.00"
expect "denoise: dither removal alone"     "$(fl undithered)" "grain 1.52, flicker 0.90, coarse flicker 1.00"
expect "denoise: look-ahead alone"         "$(fl lookahead)" "grain 1.41, flicker 0.62, coarse flicker 0.78"
expect "denoise: non-local means alone"    "$(fl nlmeans)"   "grain 1.37, flicker 0.87, coarse flicker 1.00"
expect "denoise: both (the default)"       "$(fl default)"   "grain 1.26, flicker 0.62, coarse flicker 0.78"
$P/VideoSmear.py $D/undithered.luma $D/lookahead.luma > "$logs/Smear.txt"
$P/VideoSmear.py $D/nlmeans.luma $D/default.luma >> "$logs/Smear.txt"
sm() { grep "^RESULT Denoise/$1.luma" "$logs/Smear.txt" | grep -oE 'coarse smear [0-9.]+, dark [0-9.]+'; }
expect "smear: look-ahead alone"           "$(sm lookahead)" "coarse smear 0.05, dark 0.09"
expect "smear: the default"                "$(sm default)"   "coarse smear 0.06, dark 0.10"

# The dither the opening's dark scenes were rendered with (VideoSpectrum.py): sharp peaks at the
# 4x4 pattern's waves, gone with the video layer's dither removal; the bright scenes have none.
# Then how much of the detail the denoise leaves (VideoDetail.py), dark scenes and bright ones,
# and how much of the game's own lines the window shows (VideoLines.py: screen 004800 dark, 012800 bright).
$P/VideoSpectrum.py Build/Video/introkon.luma 100 200 > "$logs/SpectrumDark.txt" &
$P/VideoSpectrum.py $D/undithered.luma 100 200 > "$logs/SpectrumUndithered.txt" &
$P/VideoSpectrum.py Build/Video/introkon.luma 1100 1500 > "$logs/SpectrumBright.txt" &
$P/VideoDetail.py 60 330 $D/undithered.luma $D/deblock.luma > "$logs/DetailDark.txt" &
$P/VideoDetail.py 700 1600 $D/undithered.luma $D/deblock.luma > "$logs/DetailBright.txt" &
wait
result() { grep -oE "$2.*" "$logs/$1.txt"; }
expect "dither: dark scenes as decoded"    "$(result SpectrumDark weave)" "weave 90.5, around it 16.6"
expect "dither: removed"                   "$(result SpectrumUndithered weave)" "weave 9.1, around it 14.9"
expect "dither: bright scenes as decoded"  "$(result SpectrumBright weave)" "weave 3.6, around it 4.1"
expect "detail kept: dark scenes"          "$(result DetailDark 'fine detail')" "fine detail kept 0.87, medium 0.91"
expect "detail kept: bright scenes"        "$(result DetailBright 'fine detail')" "fine detail kept 0.97, medium 0.99"
Source/Verify/Repro/ReproVideo.sh --skip-videos-after 45 > "$logs/ReproVideoDefault.txt"
$P/VideoLines.py Build/Repro/VideoScreens 004800 012800 > "$logs/Lines.txt"
expect "lines kept: dark scene"            "$(result Lines '004800.*')" "004800: detail kept along the lines 0.48, across them 0.72"
expect "lines kept: bright scene"          "$(result Lines '012800.*')" "012800: detail kept along the lines 0.62, across them 0.71"

# The compression's 8x8 blocks: the step at block edges against inside blocks in flat areas
# (VideoBlocks.py; 1 = no grid), as decoded, after the denoise, and with deblocking (the default).
for f in Build/Video/introkon.luma $D/default.luma $D/deblock.luma; do
    $P/VideoBlocks.py "$f" > "$logs/Blocks_$(basename "$(dirname "$f")")_$(basename "$f" .luma).txt" &
done
wait
$P/VideoFlicker.py $D/deblock.luma > "$logs/FlickerDeblock.txt"
bl() { grep -oE 'across bright [^;]*ratio [0-9.]+|down dark [^;]*ratio [0-9.]+|down bright [^;]*ratio [0-9.]+' "$logs/Blocks_$1.txt" | grep -oE '[0-9.]+$' | paste -sd' ' -; }
expect "blocks: as decoded (across bright, down dark, down bright)" "$(bl Video_introkon)"   "1.31 1.32 1.44"
expect "blocks: after the denoise"         "$(bl Denoise_default)" "1.63 1.34 1.46"
expect "blocks: with deblocking (the default)" "$(bl Denoise_deblock)" "1.27 1.18 1.26"
expect "denoise: with deblocking (the default)" "$(grep -oE 'grain.*' "$logs/FlickerDeblock.txt")" "grain 1.24, flicker 0.62, coarse flicker 0.67"
expect_summary "StudyVideos"

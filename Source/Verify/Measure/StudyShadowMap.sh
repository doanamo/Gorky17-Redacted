#!/bin/bash
# The shadow map study (Runtime/Light.md, "Shadow maps"): plays the battle
# repro deterministically in the background with --log-shadow and fits, with
# Tools/Analysis/Scripts/FitShadowDepth.py, how the screen depth of the characters' vertices and
# of the scenery (the Z-buffer the game fills from the location's depth picture) relate to the
# camera space of the game's shadow code. Also counts the characters' vertices that, taken back
# from the screen with screen z = -camera z (h1) or the first fit (h2), land inside their caster's
# bounding box. About 30 s; log in Build/Logs/ShadowMap/study.txt.
#
# Usage (from anywhere): Source/Verify/Measure/StudyShadowMap.sh
set -euo pipefail
root="$(cd "$(dirname "$0")/../../.." && pwd)"
cd "$root"
mkdir -p Build/Logs/ShadowMap
LOG=Build/Logs/ShadowMap/study.txt
Source/Verify/Repro/ReproBattle.sh --background --full-picture --deterministic --skip-intro-videos --metal --metal-scale 2 --quit-after-frames 1200 --log-shadow > "$LOG" 2>&1 || true
python3 -I Tools/Analysis/Scripts/FitShadowDepth.py "$LOG"
grep "shadow: inside" "$LOG" | awk '$9 > 8 {v += $9; a += $11; b += $13; n++} END {printf "meshes (more than 8 vertices): %d draws, %d vertices; inside with h1 %d (%.3f%%), with h2 %d (%.3f%%)\n", n, v, a, 100 * a / v, b, 100 * b / v}'
grep "shadow: inside-ortho" "$LOG" | awk '$9 > 8 {v += $9; a += $11; b += $13; n++} END {printf "orthographic meshes: %d draws, %d vertices; inside with -z %d (%.3f%%), with the feet fit %d (%.3f%%)\n", n, v, a, 100 * a / v, b, 100 * b / v}'
grep "shadow: depth table" "$LOG" | sed 's/^gorky17: shadow: //'

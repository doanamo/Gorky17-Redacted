#!/bin/bash
# The camera's way back to the hero after a cutscene (camera_return.rs): starts a new game in
# LOCATION, plays its scriptlet SCRIPTLET (dialogues on by themselves) and prints the camera's
# last 40 moves: the drawing, the tick, the position, the step in x and y, the zoom, what it
# followed; then how far the last picture lies from the game's camera, which clicks go by (at
# most a pixel each way). A glide starts with short steps; `--no-smooth-camera-return` jumps in one tick.
# Endings: 02s_toksyny (02_serwers) glides far, to the map's edge; museum-slavsky (03_museum)
# while a DOLLY still moves the camera; sewers-macfadden_found (02_serwers) with its last DOLLY
# and zoom dropped on the way; museum-fakenato (03_museum) zoomed; city-macfadden_death_B
# (04_city) cuts, on a dark screen.
# Background, deterministic; output in Build/Repro/CameraReturn-SCRIPTLET.txt.
# Usage: Source/Verify/Repro/ReproCameraReturn.sh LOCATION SCRIPTLET [frames (default 9000)] [more game options]
set -euo pipefail
root="$(cd "$(dirname "$0")/../../.." && pwd)"
cd "$root"
game="$(Tools/GameFolder.sh)" || exit 1  # the game the player chose (the setting game-folder)
location="$1"; scriptlet="$2"; frames="${3:-9000}"; shift 2; shift || true
out="Build/Repro/CameraReturn-$scriptlet"
rm -rf "$out-saves"
mkdir -p "$out-saves"
code=0
Build/Game --background --deterministic --skip-videos --skip-dialogues --widescreen-width 854 --log-camera \
    --level "$location" --repair-items "600;scriptlet $scriptlet" --quit-after-frames "$frames" \
    --saves "$out-saves" --game-folder "$game" "$@" > "$out.txt" 2>&1 || code=$?
echo "exit code $code"
grep -E "fatal|panic|repair:" "$out.txt" | cut -c1-220 | head || true
grep '^gorky17: camera: draw' "$out.txt" | awk '
    { split($14, c, ","); if ($10 != tick) { dx = c[1] - x; dy = c[2] - y
        if (dx || dy || $18 != zoom) print "draw", $4, "tick", $10, "at", $14, "step", dx, dy, "zoom", $18, $(NF - 2)
        x = c[1]; y = c[2]; zoom = $18; tick = $10 } }' | tail -40
grep '^gorky17: camera: draw' "$out.txt" | tail -1 | awk '
    { split($14, c, ","); split($16, s, ","); print "picture off the camera by", s[1] - c[1], s[2] - c[2] }'

#!/bin/bash
# The zoom of the first cutscene (the arrival at the port: a DOLLY onto Sullivan at 150% and back,
# 15 ticks each way, the animated water in view), in a deterministic background run of a new game
# (OpeningClicks.txt). Prints how many drawings were zoomed, the largest zoom shown and the largest
# change of the zoom's step from one tick to the next (an eased zoom has no jump at its ends),
# and saves a picture every 5 drawings of it.
# Output in Build/Repro/CutsceneZoom-<name>.txt, the pictures in Build/Repro/CutsceneZoom-<name>/.
# Usage: Source/Verify/Repro/ReproCutsceneZoom.sh <name> [more game options, e.g. --no-eased-zoom]
# GAME_BINARY: another build to run (to compare with).
set -euo pipefail
root="$(cd "$(dirname "$0")/../../.." && pwd)"
cd "$root"
game="$(Tools/GameFolder.sh)" || exit 1  # the game the player chose (the setting game-folder)
name="$1"; shift
out="Build/Repro/CutsceneZoom-$name"
rm -rf "$out" "$out-saves"
mkdir -p "$out" "$out-saves"
code=0
"${GAME_BINARY:-Build/Game}" --background --deterministic --skip-intro-videos --metal-scale 2 --widescreen-width 854 --log-camera --log-bridge \
    --input Source/Verify/Inputs/OpeningClicks.txt --quit-after-frames 1500 --save-screens "$out" --screens-from 1230 --screens-every 5 \
    --saves "$out-saves" "$@" --game-folder "$game" > "$out.txt" 2>&1 || code=$?
echo "exit code $code"
grep -E "fatal|panic|warning" "$out.txt" | cut -c1-220 | head || true
grep -E '^gorky17: camera: ' "$out.txt" | awk '
    { for (i = 1; i <= NF; i++) { if ($i == "tick") tick = $(i + 1); if ($i == "view") zoom = $(i - 1) } }
    zoom > 1 { drawn++ }
    zoom > most { most = zoom }
    NR > 1 && tick - last == 1 { step = zoom - before; change = step - was; if (change < 0) change = -change; if (change > largest) largest = change; was = step }
    { last = tick; before = zoom }
    END { printf "zoomed drawings: %d\nlargest zoom: %.4f\nlargest change of the step: %.4f\n", drawn, most, largest }'

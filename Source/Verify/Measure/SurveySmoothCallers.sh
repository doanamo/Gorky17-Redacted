#!/bin/bash
# Runs the build over every location and battle with --log-smooth and lists, per call site (return
# address of the mesh routine), how many logged objects the smoothing would take (character true) and
# how many it would not. Shows that every smoothed actor and prop is drawn by mesh_part_draw
# (0x4c669e, 0x4c66ad) and which other callers exist.
# Usage: Source/Verify/Measure/SurveySmoothCallers.sh [BINARY] [FRAMES]   Output: Build/Logs/SmoothCallers/
set -uo pipefail
cd "$(dirname "$0")/../../.."
game="$(Tools/GameFolder.sh)" || exit 1  # the game the player chose (the setting game-folder)
BIN=${1:-Build/Game}
FRAMES=${2:-400}
OUT=Build/Logs/SmoothCallers
mkdir -p "$OUT/Saves"
for d in "$game"/dat/*/; do
    n=$(basename "$d")
    "$BIN" --background --deterministic --skip-intro-videos --saves "$OUT/Saves" --level "$n" --log-smooth \
        --quit-after-frames "$FRAMES" --game-folder "$game" > "$OUT/$n.txt" 2>&1 || true
done
cat "$OUT"/*.txt | grep "smooth: object .* character " | sed -E 's/.*character (true|false).* from (0x[0-9a-f]+).*/\2 \1/' | sort | uniq -c | sort -rn > "$OUT/Summary.txt"
cat "$OUT/Summary.txt"

#!/bin/bash
# Compares the pictures of two programs across location changes and loaded saves
# (Inputs/LocationChange.txt), drawn by Direct3D on Metal at 2x, deterministic and in the
# background: the location's background must be the new one's after each. A picture every 100 frames,
# the 640x480 one and the full-size one. Prints ok/DIFF a picture, exit code 1 if any differs.
# Usage: Source/Verify/Measure/CompareLocationChange.sh PROGRAM [game options]
#   PROGRAM: the program to compare Build/Game with (e.g. a copy of it built without a change).
#   Options go to both. Output in Build/Logs/CompareLocationChange/.
set -euo pipefail
root="$(cd "$(dirname "$0")/../../.." && pwd)"
cd "$root"
other="${1:?PROGRAM to compare with}"; shift
game="$(Tools/GameFolder.sh)" || exit 1  # the game the player chose (the setting game-folder)
D=Build/Logs/CompareLocationChange
rm -rf "$D"
run() { # name program options...
    local name=$1 program=$2; shift 2
    mkdir -p "$D/$name" "$D/$name-saves"
    "$program" --background --full-picture --deterministic --skip-videos --skip-dialogues --saves "$D/$name-saves" --level 03_museum \
        --input Source/Verify/Inputs/LocationChange.txt --metal-scale 2 --quit-after-frames 6000 --quit-after-script 600 \
        --save-screens "$D/$name" --screens-every 100 --game-folder "$game" "$@" > "$D/$name.txt" 2>&1 || true
}
run other "$other" "$@" &
run this Build/Game "$@"
wait
failed=0; count=0
for f in $(cd "$D/other" && ls | grep '\.png$'); do
    count=$((count + 1))
    if cmp -s "$D/other/$f" "$D/this/$f"; then echo "  ok    $f"; else echo "  DIFF  $f"; failed=1; fi
done
[ "$count" -gt 0 ] || { echo "  DIFF  no pictures (see $D/other.txt)"; failed=1; }
exit $failed

#!/bin/bash
# Compares the pictures with and without skipping pixels the twin already shows (render/renderer.rs,
# `Target::painted`; --no-paint-changes-only paints them all, as before): the direct3d test's battle at 2x,
# deterministic, its frame 1200 saved both ways, the 640x480 picture and the full-size twin.
# Usage: Source/Verify/Measure/ComparePaint.sh [game options]
set -euo pipefail
root="$(cd "$(dirname "$0")/../../.." && pwd)"
cd "$root"
D=Build/Logs/ComparePaint
rm -rf "$D"; mkdir -p "$D/skip" "$D/all"
for way in skip all; do
    extra=(); [ $way = all ] && extra=(--no-paint-changes-only)
    Source/Verify/Repro/ReproBattle.sh --background --full-picture --deterministic --metal-scale 2 --quit-after-frames 1200 \
        --save-screens "$D/$way" --screens-every 1200 ${extra[@]+"${extra[@]}"} "$@" > "$D/$way.txt" 2>&1 || true
done
for f in $(cd "$D/all" && ls *.png); do
    printf '%-28s ' "$f"; python3 -I Tools/Analysis/Scripts/CompareBmp.py "$D/skip/$f" "$D/all/$f"
done

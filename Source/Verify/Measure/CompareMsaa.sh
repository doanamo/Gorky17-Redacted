#!/bin/bash
# The same battle frame with each multisampling level (--msaa 1, 2, 4, 8) at the full-size
# twin's resolution, and spots where the 3D drawing's edges show cut out and joined side by side
# (1x, 2x, 4x, 8x from left to right). Deterministic battle repro (ReproBattle.sh), frame 1200.
# Close-ups (*_close) are 4 times larger, with whole pixels.
# Usage: Source/Verify/Measure/CompareMsaa.sh [scale, default 3.5]
# Output: Build/Logs/CompareMsaa/<spot>.png and msaa<N>_frame.png
set -euo pipefail
root="$(cd "$(dirname "$0")/../../.." && pwd)"
cd "$root"
scale=${1:-3.5}
D=Build/Logs/CompareMsaa
rm -rf "$D"; mkdir -p "$D"
S=Tools/Analysis/Scripts
for n in 1 2 4 8; do
    mkdir -p "$D/$n"
    Source/Verify/Repro/ReproBattle.sh --background --deterministic --metal-scale "$scale" --msaa "$n" \
        --quit-after-frames 1200 --save-screens "$D/$n" --screens-every 1200 > "$D/$n.txt" 2>&1 || true
    test -f "$D/$n/frame_001200_full.bmp" || { echo "CompareMsaa: no frame for --msaa $n (log $D/$n.txt)" >&2; exit 1; }
    sips -s format png "$D/$n/frame_001200_full.bmp" --out "$D/msaa${n}_frame.png" > /dev/null
done
# Spots in game pixels (x, y, width, height), scaled to the twin: Cole, the soldier behind him,
# the creature, a corner of the grid's tiles.
spot() {
    local zoom=()
    if [ "$1" = --zoom ]; then zoom=(--zoom "$2"); shift 2; fi
    local name=$1 x=$2 y=$3 w=$4 h=$5 parts=()
    for n in 1 2 4 8; do
        python3 -I $S/CropBmp.py "$D/$n/frame_001200_full.bmp" "$D/$name-$n.bmp" \
            "$(python3 -I -c "print(round($x*$scale))")" "$(python3 -I -c "print(round($y*$scale))")" \
            "$(python3 -I -c "print(round($w*$scale))")" "$(python3 -I -c "print(round($h*$scale))")"
        parts+=("$D/$name-$n.bmp")
    done
    python3 -I $S/JoinBmp.py ${zoom[@]+"${zoom[@]}"} "$D/$name.bmp" "${parts[@]}"
    sips -s format png "$D/$name.bmp" --out "$D/$name.png" > /dev/null
    rm "$D/$name.bmp" "${parts[@]}"
}
spot cole 222 248 80 94
spot soldier 318 40 64 92
spot creature 12 192 136 80
spot grid 162 322 90 70
# Close-ups, 4 times larger with whole pixels: Cole's shoulder and arm against the ground, the
# creature's leg, a grid tile's edge.
spot --zoom 4 cole_close 268 268 20 24
spot --zoom 4 creature_close 60 220 24 20
spot --zoom 4 grid_close 170 300 24 20
ls "$D"/*.png

#!/bin/bash
# The same battle frame with each filter for the game's 2D picture, at the full-size twin's
# resolution: the whole frame and the battle panel cut out, as PNG, to compare how the UI looks.
# sharp: all sharp; metalfx: MetalFX for the background, the interface sharp
# (--no-upscale-interface); interface: MetalFX for both (the defaults). Deterministic battle repro (ReproBattle.sh), frame FRAME (default 1200).
# Usage: Source/Verify/Measure/CompareFilters.sh [scale, default 3.5]
# Output: Build/Logs/CompareFilters/<variant>_frame.png, <filter>_panel.png, <filter>_panel_zoom.png
set -euo pipefail
root="$(cd "$(dirname "$0")/../../.." && pwd)"
cd "$root"
scale=${1:-3.5}
frame=${FRAME:-1200}
D=Build/Logs/CompareFilters
rm -rf "$D"; mkdir -p "$D"
f6=$(printf '%06d' "$frame")
for filter in sharp metalfx interface; do
    case $filter in
        sharp) options=(--filter sharp --no-upscale-interface) ;;
        metalfx) options=(--filter metalfx --no-upscale-interface) ;;
        interface) options=(--filter metalfx --upscale-interface) ;;
    esac
    mkdir -p "$D/$filter"
    Source/Verify/Repro/ReproBattle.sh --background --deterministic --metal-scale "$scale" "${options[@]}" \
        --quit-after-frames "$frame" --save-screens "$D/$filter" --screens-every "$frame" > "$D/$filter.txt" 2>&1 || true
    full="$D/$filter/frame_${f6}_full.bmp"
    test -f "$full" || { echo "CompareFilters: no $full (log $D/$filter.txt)" >&2; exit 1; }
    w=$(sips -g pixelWidth "$full" | awk '/pixelWidth/{print $2}')
    h=$(sips -g pixelHeight "$full" | awk '/pixelHeight/{print $2}')
    sips -s format png "$full" --out "$D/${filter}_frame.png" > /dev/null
    # The panel: the bottom 96 of 480 game rows, the whole width; and its left third, and the
    # name tag over the hero, at full resolution (CropBmp.py: sips ignores its crop offset).
    ph=$((h * 96 / 480))
    crop() { python3 -I Tools/Analysis/Scripts/CropBmp.py "$full" "$D/$1.bmp" "$2" "$3" "$4" "$5" && sips -s format png "$D/$1.bmp" --out "$D/$1.png" > /dev/null && rm "$D/$1.bmp"; }
    crop "${filter}_panel" 0 $((h - ph)) "$w" "$ph"
    crop "${filter}_panel_zoom" 0 $((h - ph)) $((w / 3)) "$ph"
    crop "${filter}_tag" $((w * 280 / 640)) $((h * 280 / 480)) $((w * 140 / 640)) $((h * 60 / 480))
done
ls "$D"/*.png

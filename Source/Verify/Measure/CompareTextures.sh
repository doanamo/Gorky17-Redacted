#!/bin/bash
# The same battle frame with the 3D textures in several ways, at the full-size twin's resolution,
# as PNG, to compare (render/textures/upscale.rs): as the game made them (--no-upscale-textures) and
# upscaled by MetalFX (2x, and 4x: the default). Deterministic battle repro (ReproBattle.sh),
# frame FRAME (default 1200).
# Usage: Source/Verify/Measure/CompareTextures.sh [scale, default 3.5]
#   VARIANTS="name:options;..." for other runs, e.g. VARIANTS="s2:--texture-scale 2"
# Output: Build/Logs/CompareTextures/<variant>_frame.png, <crop>_<variant>.png (Cole, the
# monster, a soldier, in game pixels below), <variant>.txt, <variant>_upscaled.txt
set -euo pipefail
root="$(cd "$(dirname "$0")/../../.." && pwd)"
cd "$root"
scale=${1:-3.5}
frame=${FRAME:-1200}
VARIANTS=${VARIANTS:-"original:--no-upscale-textures;scale2:--texture-scale 2;scale4:"}
CROPS=("cole 220 255 80 80" "monster 10 190 150 95" "soldier 425 165 70 80")
D=Build/Logs/CompareTextures
rm -rf "$D"; mkdir -p "$D"
f6=$(printf '%06d' "$frame")
IFS=';' read -ra runs <<< "$VARIANTS"
for run in "${runs[@]}"; do
    name=${run%%:*}; options=${run#*:}
    mkdir -p "$D/$name"
    # shellcheck disable=SC2086
    Source/Verify/Repro/ReproBattle.sh --background --deterministic --metal-scale "$scale" $options --log-bridge \
        --quit-after-frames "$frame" --save-screens "$D/$name" --screens-every "$frame" > "$D/$name.txt" 2>&1 || true
    full="$D/$name/frame_${f6}_full.bmp"
    test -f "$full" || { echo "CompareTextures: no $full (log $D/$name.txt)" >&2; exit 1; }
    w=$(sips -g pixelWidth "$full" | awk '/pixelWidth/{print $2}')
    sips -s format png "$full" --out "$D/${name}_frame.png" > /dev/null
    k=$(python3 -I -c "print($w / 640)")
    for spec in "${CROPS[@]}"; do
        set -- $spec
        python3 -I Tools/Analysis/Scripts/CropBmp.py "$full" "$D/crop.bmp" $(python3 -I -c "k=$k; print(*[round(v*k) for v in ($2,$3,$4,$5)])")
        sips -s format png "$D/crop.bmp" --out "$D/${1}_$name.png" > /dev/null && rm "$D/crop.bmp"
    done
    echo "$name: $(grep -c 'upscaled' "$D/$name.txt") textures upscaled"
    grep 'upscaled' "$D/$name.txt" > "$D/${name}_upscaled.txt" || true
    sed -i '' '/^bridge: /d' "$D/$name.txt"
done
ls "$D"/*.png

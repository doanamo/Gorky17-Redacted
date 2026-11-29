#!/bin/bash
# The battle repro with the original and the upscaled textures (render/textures/upscale.rs), a frame
# saved every STEP (default 50) up to FRAMES (default 1200), at 2x; each pair compared with
# DiffBmp.py (threshold 24), to find where the upscaled textures look different (e.g. lost
# transparency). Prints one line per frame: darker and brighter pixel counts.
# INPUT=Source/Verify/Inputs/BattleTurnText.txt FRAMES=1300 for the "Enemy Turn" text (an alpha
# texture: frame 1200).
# Usage: Source/Verify/Measure/CompareTextureFrames.sh [options for the upscaled run]
# Output: Build/Logs/CompareTextureFrames/{original,upscaled}/frame_*_full.bmp, diff_NNNNNN.bmp
set -euo pipefail
root="$(cd "$(dirname "$0")/../../.." && pwd)"
cd "$root"
step=${STEP:-50}
frames=${FRAMES:-1200}
D=Build/Logs/CompareTextureFrames
rm -rf "$D"; mkdir -p "$D/original" "$D/upscaled"
Source/Verify/Repro/ReproBattle.sh --background --deterministic --metal-scale 2 --no-upscale-textures \
    --quit-after-frames "$frames" --save-screens "$D/original" --screens-every "$step" > "$D/original.txt" 2>&1 || true
Source/Verify/Repro/ReproBattle.sh --background --deterministic --metal-scale 2 "$@" \
    --quit-after-frames "$frames" --save-screens "$D/upscaled" --screens-every "$step" > "$D/upscaled.txt" 2>&1 || true
for a in "$D"/original/frame_*_full.bmp; do
    f=$(basename "$a"); b="$D/upscaled/$f"; n=${f#frame_}; n=${n%_full.bmp}
    test -f "$b" || continue
    echo "frame $n: $(python3 -I Tools/Analysis/Scripts/DiffBmp.py "$a" "$b" "$D/diff_$n.bmp" | grep RESULT)"
done

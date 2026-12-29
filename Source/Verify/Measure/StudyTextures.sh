#!/bin/bash
# The Direct3D path's textures in the first battle (deterministic battle repro, ReproBattle.sh),
# each upscaled 4 times: nearest, bilinear, MetalFX 2x, MetalFX 4x side by side, the alpha
# below for textures with alpha (--dump-textures, texture_study.rs). A study for running the
# models' textures through MetalFX.
# Twins at 3.5 times 640×480 (the texture-cover lines scale with it).
# Usage: Source/Verify/Measure/StudyTextures.sh [frames, default 1200]
# Output: Build/Logs/TextureStudy/tex_NNN_sheet.png (and _orig.png), Log.txt, Summary.txt
set -euo pipefail
root="$(cd "$(dirname "$0")/../../.." && pwd)"
cd "$root"
frames=${1:-1200}
D=Build/Logs/TextureStudy
rm -rf "$D"; mkdir -p "$D"
Source/Verify/Repro/ReproBattle.sh --background --full-picture --deterministic --metal-scale 3.5 --dump-textures "$D" --quit-after-frames "$frames" > "$D/Log.txt" 2>&1 || true
for f in "$D"/*.bmp; do
    sips -s format png "$f" --out "${f%.bmp}.png" > /dev/null && rm "$f"
done
python3 -I Tools/Analysis/Scripts/SummariseTextures.py "$D/Log.txt" > "$D/Summary.txt"
tail -4 "$D/Summary.txt"

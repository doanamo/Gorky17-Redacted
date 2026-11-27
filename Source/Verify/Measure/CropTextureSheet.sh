#!/bin/bash
# A close look at one texture of the texture study (StudyTextures.sh): the same texel rectangle
# from its nearest, bilinear, MetalFX 2x and MetalFX 4x panels, side by side, as PNG.
# Usage: Source/Verify/Measure/CropTextureSheet.sh NNN X Y W H [name]   (texels of tex_NNN)
# Output: Build/Logs/TextureStudy/Crops/tex_NNN_<name or X_Y>.png
set -euo pipefail
root="$(cd "$(dirname "$0")/../../.." && pwd)"
cd "$root"
D=Build/Logs/TextureStudy
n=$1; x=$2; y=$3; w=$4; h=$5; name=${6:-${x}_${y}}
mkdir -p "$D/Crops"
tw=$(sips -g pixelWidth "$D/tex_${n}_orig.png" | awk '/pixelWidth/{print $2}')
sips -s format bmp "$D/tex_${n}_sheet.png" --out "$D/Crops/sheet.bmp" > /dev/null
python3 -I Tools/Analysis/Scripts/TextureSheetCrop.py "$D/Crops/sheet.bmp" "$D/Crops/crop.bmp" "$tw" "$x" "$y" "$w" "$h"
sips -s format png "$D/Crops/crop.bmp" --out "$D/Crops/tex_${n}_${name}.png" > /dev/null
rm "$D/Crops/sheet.bmp" "$D/Crops/crop.bmp"
echo "$D/Crops/tex_${n}_${name}.png"

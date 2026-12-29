#!/bin/bash
# The location's zoom (zoom.rs) in the battle repro: the `direct3d` group's run (new game save,
# Battle.txt, 1200 frames, Metal at 2x) with the camera study (--log-camera), so every drawing's
# zoom shows. Prints how many drawings were zoomed, the range of the zoom shown, the first and
# last zoomed drawing, and the picture hash at frame 1200. Background, deterministic; output in
# Build/Repro/Zoom-<name>.txt, the picture at frame 1200 in Build/Repro/Zoom-<name>/.
# Usage: Source/Verify/Repro/ReproZoom.sh <name> [more game options, e.g. --no-sharp-zoom or --no-smooth-camera]
set -euo pipefail
root="$(cd "$(dirname "$0")/../../.." && pwd)"
cd "$root"
game="$(Tools/GameFolder.sh)" || exit 1  # the game the player chose (the setting game-folder)
name="$1"; shift
rm -rf "Build/Repro/ZoomSaves-$name" "Build/Repro/Zoom-$name"
mkdir -p "Build/Repro/ZoomSaves-$name" "Build/Repro/Zoom-$name"
Tools/CopySave.sh Build/Repro/NewGameSave 1 "Build/Repro/ZoomSaves-$name"
set +e
Build/Game --background --trace --deterministic --skip-intro-videos --metal --metal-scale 2 --log-camera \
    --input Source/Verify/Inputs/Battle.txt --quit-after-frames 1200 --save-screens "Build/Repro/Zoom-$name" --screens-every 1200 \
    --saves "Build/Repro/ZoomSaves-$name" "$@" --no-walk-camera --no-select-camera --game-folder "$game" > "Build/Repro/Zoom-$name.txt" 2>&1
echo "exit code $?"
set -e
log="Build/Repro/Zoom-$name.txt"
grep -E "fatal|panic" "$log" | cut -c1-220 | head || true
zoomed=$(grep -E '^gorky17: camera: ' "$log" | grep -vE 'shown 1\.0000$' || true)
echo "zoomed drawings: $(printf '%s' "$zoomed" | grep -c . || true)"
if [ -n "$zoomed" ]; then
    echo "zoom shown: $(printf '%s\n' "$zoomed" | awk '{print $NF}' | sort -n | sed -n '1p;$p' | paste -sd' ' - | sed 's/ / to /')"
    printf '%s\n' "$zoomed" | sed -n '1p;$p' | cut -c1-200
fi
echo "picture at 1200: $(grep -oE '^  frame 1200: .*picture [0-9a-f]+' "$log" | grep -oE '[0-9a-f]{16}' || echo none)"

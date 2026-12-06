#!/bin/bash
# Repro for widescreen.rs: loads a copy of one of the saves in Saves (the original is
# never touched) through "continue" (Continue.txt), with --widescreen, the camera log and saved
# pictures. Background, deterministic; log in Build/Repro/Widescreen.txt, pictures in
# Build/Repro/WidescreenScreens (every 100th frame, or every $SCREENS_EVERY).
# RENDERER=--metal (or any renderer option; default --no-metal) picks the renderer; INPUT=file
# another input script (default Continue.txt; WideEdge.txt: the mouse right of 640).
# Usage: Source/Verify/Repro/ReproWidescreen.sh SAVE [frames (default 800)] [width (default 854)] [more game options]
#   SAVE: a save's name in Saves without .sav (1, 31, battle)
set -euo pipefail
root="$(cd "$(dirname "$0")/../../.." && pwd)"
cd "$root"
game="$(Tools/GameFolder.sh)" || exit 1  # the game the player chose (the setting game-folder)
save="$1"; shift
frames="${1:-800}"; shift || true
width="${1:-854}"; shift || true
test -f "Saves/$save.sav" || { echo "ReproWidescreen: no Saves/$save.sav" >&2; exit 1; }
rm -rf Build/Repro/WidescreenSaves Build/Repro/WidescreenScreens
mkdir -p Build/Repro/WidescreenSaves Build/Repro/WidescreenScreens
cp "Saves/$save.sav" Build/Repro/WidescreenSaves/1.sav
cp "Saves/$save.sav.dat" Build/Repro/WidescreenSaves/1.sav.dat
if [ -f "Saves/$save.bmp" ]; then cp "Saves/$save.bmp" Build/Repro/WidescreenSaves/1.bmp; else cp Saves/1.bmp Build/Repro/WidescreenSaves/1.bmp; fi
set +e
Build/Game --background ${RENDERER:---no-metal} --deterministic --skip-intro-videos --saves Build/Repro/WidescreenSaves \
    --input "${INPUT:-Source/Verify/Inputs/Continue.txt}" --quit-after-frames "$frames" --widescreen-width "$width" --log-camera \
    --save-screens Build/Repro/WidescreenScreens --screens-every "${SCREENS_EVERY:-100}" "$@" --game-folder "$game" > Build/Repro/Widescreen.txt 2>&1
echo "exit code $?"
grep -E "fatal|panic" Build/Repro/Widescreen.txt | cut -c1-220 | head
grep "camera: draw" Build/Repro/Widescreen.txt | grep -oE "screen [0-9]+|view [0-9x]+|map [0-9x]+" | paste - - - | uniq -c

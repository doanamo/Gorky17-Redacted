#!/bin/bash
# Repro for widescreen.rs: loads a copy of one of the saves in Saves/SaveGame (the original is
# never touched) through "continue" (Continue.txt), with --widescreen, the camera log and saved
# pictures. Background, deterministic; log in Build/Repro/Widescreen.txt, pictures in
# Build/Repro/WidescreenScreens (every 100th frame, or every $SCREENS_EVERY).
# RENDERER=--metal (or any renderer option; default --software) picks the renderer; INPUT=file
# another input script (default Continue.txt; WideEdge.txt: the mouse right of 640).
# Usage: Source/Verify/Repro/ReproWidescreen.sh SAVE [frames (default 800)] [width (default 854)] [more game options]
#   SAVE: a save's name in Saves/SaveGame without .sav (1, 31, battle)
set -euo pipefail
root="$(cd "$(dirname "$0")/../../.." && pwd)"
cd "$root"
save="$1"; shift
frames="${1:-800}"; shift || true
width="${1:-854}"; shift || true
test -f "Saves/SaveGame/$save.sav" || { echo "ReproWidescreen: no Saves/SaveGame/$save.sav" >&2; exit 1; }
rm -rf Build/Repro/WidescreenSaves Build/Repro/WidescreenScreens
mkdir -p Build/Repro/WidescreenSaves/SaveGame Build/Repro/WidescreenScreens
cp "Saves/SaveGame/$save.sav" Build/Repro/WidescreenSaves/SaveGame/1.sav
cp "Saves/SaveGame/$save.sav.dat" Build/Repro/WidescreenSaves/SaveGame/1.sav.dat
if [ -f "Saves/SaveGame/$save.bmp" ]; then cp "Saves/SaveGame/$save.bmp" Build/Repro/WidescreenSaves/SaveGame/1.bmp; else cp Saves/SaveGame/1.bmp Build/Repro/WidescreenSaves/SaveGame/1.bmp; fi
set +e
Build/gorky17 --background ${RENDERER:---software} --deterministic --skip-intro-videos --saves Build/Repro/WidescreenSaves \
    --input "${INPUT:-Source/Verify/Inputs/Continue.txt}" --quit-after-frames "$frames" --widescreen "$width" --log-camera \
    --save-screens Build/Repro/WidescreenScreens --screens-every "${SCREENS_EVERY:-100}" "$@" Game/gorky17.exe > Build/Repro/Widescreen.txt 2>&1
echo "exit code $?"
grep -E "fatal|panic" Build/Repro/Widescreen.txt | cut -c1-220 | head
grep "camera: draw" Build/Repro/Widescreen.txt | grep -oE "screen [0-9]+|view [0-9x]+|map [0-9x]+" | paste - - - | uniq -c

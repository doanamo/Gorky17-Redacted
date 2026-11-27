#!/bin/bash
# Repro for quick_save.rs. Copies the playthrough save in Saves/SaveGame (slot 1) to a folder of
# its own (the original is never touched) and runs a script on it. Background, deterministic;
# output in Build/Repro/QuickSave.txt, pictures in Build/Repro/QuickSaveScreens.
# Usage: Source/Verify/Repro/ReproQuickSave.sh <script name: QuickMenu|QuickSave> [frames (default 800)] [more game options]
set -euo pipefail
root="$(cd "$(dirname "$0")/../../.." && pwd)"
cd "$root"
script="${1:-QuickSave}"; frames="${2:-800}"; shift || true; shift || true
rm -rf Build/Repro/QuickSaves Build/Repro/QuickSaveScreens
mkdir -p Build/Repro/QuickSaves/SaveGame Build/Repro/QuickSaveScreens
cp Saves/SaveGame/1.sav Saves/SaveGame/1.sav.dat Saves/SaveGame/1.bmp Build/Repro/QuickSaves/SaveGame/
set +e
Build/gorky17 --background --software --deterministic --skip-intro-videos --saves Build/Repro/QuickSaves \
    --input "Source/Verify/Inputs/$script.txt" --quit-after-frames "$frames" \
    --save-screens Build/Repro/QuickSaveScreens --screens-every "${QUICK_EVERY:-100}" Game/gorky17.exe "$@" > Build/Repro/QuickSave.txt 2>&1
echo "exit code $?"
grep -E "fatal|quick|loading slot|continue|game says" Build/Repro/QuickSave.txt | cut -c1-220 | head -20
ls Build/Repro/QuickSaves/SaveGame

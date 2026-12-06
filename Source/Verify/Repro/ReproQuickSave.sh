#!/bin/bash
# Repro for quick_save.rs. Copies the playthrough save in Saves (slot 1) to a folder of
# its own (the original is never touched) and runs a script on it. Background, deterministic;
# output in Build/Repro/QuickSave.txt, pictures in Build/Repro/QuickSaveScreens.
# Usage: Source/Verify/Repro/ReproQuickSave.sh <script name: QuickMenu|QuickSave> [frames (default 800)] [more game options]
set -euo pipefail
root="$(cd "$(dirname "$0")/../../.." && pwd)"
cd "$root"
game="$(Tools/GameFolder.sh)" || exit 1  # the game the player chose (the setting game-folder)
script="${1:-QuickSave}"; frames="${2:-800}"; shift || true; shift || true
rm -rf Build/Repro/QuickSaves Build/Repro/QuickSaveScreens
mkdir -p Build/Repro/QuickSaves Build/Repro/QuickSaveScreens
cp Saves/1.sav Saves/1.sav.dat Saves/1.bmp Build/Repro/QuickSaves/
set +e
Build/Game --background --no-metal --deterministic --skip-intro-videos --saves Build/Repro/QuickSaves \
    --input "Source/Verify/Inputs/$script.txt" --quit-after-frames "$frames" \
    --save-screens Build/Repro/QuickSaveScreens --screens-every "${QUICK_EVERY:-100}" --game-folder "$game" "$@" > Build/Repro/QuickSave.txt 2>&1
echo "exit code $?"
grep -E "fatal|quick|loading save|continue|game says" Build/Repro/QuickSave.txt | cut -c1-220 | head -20
ls Build/Repro/QuickSaves

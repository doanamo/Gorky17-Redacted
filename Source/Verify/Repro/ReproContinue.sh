#!/bin/bash
# Repro for continue_game.rs: copies the playthrough save in Saves/SaveGame (slot 1) to a folder
# of its own (the original is never touched), clicks "continue" in the main menu (Continue.txt)
# and looks at the game afterwards. Background, deterministic; output in Build/Repro/Continue.txt,
# pictures in Build/Repro/ContinueScreens.
# Usage: Source/Verify/Repro/ReproContinue.sh [frames (default 800)] [more game options]
set -euo pipefail
root="$(cd "$(dirname "$0")/../../.." && pwd)"
cd "$root"
frames="${1:-800}"; shift || true
rm -rf Build/Repro/ContinueSaves Build/Repro/ContinueScreens
mkdir -p Build/Repro/ContinueSaves/SaveGame Build/Repro/ContinueScreens
cp Saves/SaveGame/1.sav Saves/SaveGame/1.sav.dat Saves/SaveGame/1.bmp Build/Repro/ContinueSaves/SaveGame/
set +e
Build/gorky17 --background --software --deterministic --skip-intro-videos --saves Build/Repro/ContinueSaves \
    --input Source/Verify/Inputs/Continue.txt --quit-after-frames "$frames" \
    --save-screens Build/Repro/ContinueScreens --screens-every 100 Game/gorky17.exe "$@" > Build/Repro/Continue.txt 2>&1
echo "exit code $?"
grep -E "fatal|continue|LoadGame|game says" Build/Repro/Continue.txt | cut -c1-220 | head

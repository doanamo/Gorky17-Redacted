#!/bin/bash
# Runs the item list script and saves a picture every 50 frames into Build/Repro/Items (a helper
# for looking at the item list panel; the test is in TestRuntime.sh).
set -euo pipefail
cd "$(dirname "$0")/../../.."
game="$(Tools/GameFolder.sh)" || exit 1  # the game the player chose (the setting game-folder)
rm -rf Build/Repro/Saves Build/Repro/Items; mkdir -p Build/Repro/Saves Build/Repro/Items
for f in 1.sav 1.sav.dat 1.bmp; do cp Build/Repro/Battle/SaveGame/$f Build/Repro/Saves/; done
Build/Game --background --no-metal --deterministic --skip-intro-videos --trace --input ${SCRIPT:-Source/Verify/Inputs/BattleItemList.txt} --quit-after-frames ${FRAMES:-1150} \
    --save-screens Build/Repro/Items --screens-every 50 --saves Build/Repro/Saves "$@" --game-folder "$game" > Build/Logs/ItemList.txt 2>&1 || true
for f in Build/Repro/Items/frame_*.bmp; do sips -s format png "$f" --out "${f%.bmp}.png" > /dev/null; done

#!/bin/bash
# Runs InventoryBadges.txt and saves a picture every 50 frames into Build/Repro/Badges (a helper
# for looking at the weapon badges of item_badges.rs: the inventory screen at frames 250 and 300, the
# battle panel and the item list at frames 1200 and 1400). Extra options go to the game (e.g.
# --no-item-badges).
set -euo pipefail
cd "$(dirname "$0")/../../.."
game="$(Tools/GameFolder.sh)" || exit 1  # the game the player chose (the setting game-folder)
rm -rf Build/Repro/BadgeSaves Build/Repro/Badges; mkdir -p Build/Repro/BadgeSaves Build/Repro/Badges
for f in 1.sav 1.sav.dat 1.bmp; do cp Build/Repro/Battle/SaveGame/$f Build/Repro/BadgeSaves/; done
Build/Game --background --no-metal --deterministic --skip-intro-videos --input Source/Verify/Inputs/InventoryBadges.txt --quit-after-frames ${FRAMES:-1400} \
    --save-screens Build/Repro/Badges --screens-every 50 --saves Build/Repro/BadgeSaves "$@" --game-folder "$game" > Build/Logs/ItemBadges.txt 2>&1 || true
for f in Build/Repro/Badges/frame_*.bmp; do sips -s format png "$f" --out "${f%.bmp}.png" > /dev/null; done

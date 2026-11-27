#!/bin/bash
# Repro for chest_take.rs (ammo taken from a chest vanishing). Loads quick save slot 31 from
# Saves/SaveGame (copied; the original is never touched), walks Cole to the "Box", opens it and
# presses Take All (DartsChest.txt), once with the fix and once with --original-chests. The fix
# gives the 5 darts the hero has no stack for to the hero ("gorky17: chest: ..." in the log); the
# original loses them. Background, deterministic; logs in Build/Repro/Chest-fixed.txt and
# Build/Repro/Chest-original.txt (copies of ReproSave.sh's Save-31-software.txt).
# Usage: Source/Verify/Repro/ReproChest.sh
set -euo pipefail
root="$(cd "$(dirname "$0")/../../.." && pwd)"
cd "$root"
[ -f Saves/SaveGame/31.sav ] || { echo "ReproChest: needs the quick save in Saves/SaveGame (slot 31)" >&2; exit 1; }
for mode in fixed original; do
    opt=""; [ $mode = original ] && opt="--original-chests"
    SAVE_INPUT=Source/Verify/Inputs/DartsChest.txt SAVE_EVERY=500 Source/Verify/Repro/ReproSave.sh 31 1200 --software $opt > /dev/null
    cp Build/Repro/Save-31-software.txt "Build/Repro/Chest-$mode.txt"
    printf '%-9s chest lines: %s, fatal: %s\n' "$mode" "$(grep -c 'gorky17: chest:' "Build/Repro/Chest-$mode.txt")" "$(grep -c 'fatal' "Build/Repro/Chest-$mode.txt")"
done

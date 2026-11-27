#!/bin/bash
# An enemy's death in the first battle, for looking at how a dying enemy is drawn (its fall and
# fade-out): the battle repro (ReproBattle.sh) with BattleKill.txt, which leaves the spider at 1
# health point with the console's `weaken` (weaken.rs) and kills it with a rocket that
# --repair-items puts into Sullivan's hands at frame 1000. The rocket hits at frame ~1480; the
# body fades out in frames 1662-1829.
#
# Usage (from anywhere): Source/Verify/Repro/ReproDeath.sh [game options]
#   e.g. Source/Verify/Repro/ReproDeath.sh --background --deterministic --quit-after-frames 2600 --save-screens Build/Repro/Death --screens-every 20 --screens-from 1450
# Needs the built program and the battle repro save (ReproBattle.sh makes it).
set -euo pipefail
cd "$(dirname "$0")/../../.."
INPUT=Source/Verify/Inputs/BattleKill.txt exec Source/Verify/Repro/ReproBattle.sh \
    --repair-items "1000;equip cw_rocket_launcher.s Sullivan;ammo ca_rockets.s Sullivan 5" "$@"

#!/bin/bash
# A shotgun hit on the spider in the first battle, for looking at the blood (blood.rs): the
# battle repro (ReproBattle.sh) with BattleRocket.txt (Sullivan steps beside Cole and fires at
# the spider) and a shotgun with ten shells put into his hands at frame 1000 (--repair-items).
# The hit lands at frame ~1425 (deterministic run); the blood flies and lands by ~1470.
#
# Usage (from anywhere): Source/Verify/Repro/ReproBlood.sh [game options]
#   e.g. Source/Verify/Repro/ReproBlood.sh --background --deterministic --quit-after-frames 1500 \
#        --save-screens Build/Repro/Blood --screens-every 2 --screens-from 1420
#   (the folder must exist; add --original-blood for the original's drops)
# Needs the built program and the battle repro save (ReproBattle.sh makes it).
set -euo pipefail
cd "$(dirname "$0")/../../.."
INPUT=Source/Verify/Inputs/BattleRocket.txt exec Source/Verify/Repro/ReproBattle.sh \
    --repair-items "1000;equip cw_shotgun.s Sullivan;ammo ca_shotgun_ammo.s Sullivan 10" "$@"

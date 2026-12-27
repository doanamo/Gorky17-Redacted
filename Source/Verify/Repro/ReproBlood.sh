#!/bin/bash
# A shotgun hit on the spider in the first battle, for looking at the blood (blood.rs): the
# battle repro (ReproBattle.sh) with BattleRocket.txt (Sullivan steps beside Cole and fires at
# the spider) and a shotgun with ten shells put into his hands as the turn starts (--repair-items).
# The hit lands at frame ~1125 (deterministic run, English speech); the blood flies and lands by ~1170.
#
# Usage (from anywhere): Source/Verify/Repro/ReproBlood.sh [game options]
#   e.g. Source/Verify/Repro/ReproBlood.sh --background --deterministic --quit-after-frames 1200 \
#        --save-screens Build/Repro/Blood --screens-every 2 --screens-from 1100
#   (the folder must exist; add --no-fluid-blood for the original's drops)
# Needs the built program and the new game save (ReproBattle.sh makes it).
set -euo pipefail
cd "$(dirname "$0")/../../.."
INPUT=Source/Verify/Inputs/BattleRocket.txt exec Source/Verify/Repro/ReproBattle.sh \
    --repair-items "turn;equip cw_shotgun.s Sullivan;ammo ca_shotgun_ammo.s Sullivan 10" "$@"

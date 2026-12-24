#!/bin/bash
# An electrified enemy in the first battle, for its look (an effect pass over the model,
# current.3df moving over it; Runtime/Models.md, "Effect passes over a model"): the battle repro
# (ReproBattle.sh) with BattleShock.txt, in which Sullivan, given a stun gun at frame 1000 by
# --repair-items, walks next to the spider and shocks it (frame 1560).
#
# Usage (from anywhere): Source/Verify/Repro/ReproShock.sh [game options]
#   e.g. Source/Verify/Repro/ReproShock.sh --background --deterministic --quit-after-frames 1800 --save-screens Build/Repro/Shock --screens-every 20 --screens-from 1600
# Needs the built program and the battle repro save (ReproBattle.sh makes it).
set -euo pipefail
cd "$(dirname "$0")/../../.."
INPUT=Source/Verify/Inputs/BattleShock.txt exec Source/Verify/Repro/ReproBattle.sh \
    --repair-items "1000;equip cw_shocker.s Sullivan" "$@"

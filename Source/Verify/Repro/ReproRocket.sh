#!/bin/bash
# A rocket fired in the first battle, for looking at projectiles and effects (effects.rs): the
# battle repro (ReproBattle.sh) with BattleRocket.txt, and a rocket launcher with five rockets
# put into Sullivan's hands at frame 1000 (save_repair.rs, --repair-items "equip", "ammo").
# The rocket flies at frames ~1460-1480 and explodes after.
#
# Usage (from anywhere): Source/Verify/Repro/ReproRocket.sh [game options]
#   e.g. Source/Verify/Repro/ReproRocket.sh --background --deterministic --quit-after-frames 1600 --log-camera
# Needs the built program and the battle repro save (ReproBattle.sh makes it).
set -euo pipefail
cd "$(dirname "$0")/../../.."
INPUT=Source/Verify/Inputs/BattleRocket.txt exec Source/Verify/Repro/ReproBattle.sh \
    --repair-items "1000;equip cw_rocket_launcher.s Sullivan;ammo ca_rockets.s Sullivan 5" "$@"

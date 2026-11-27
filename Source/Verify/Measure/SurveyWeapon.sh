#!/bin/bash
# Fires one weapon at the spider in the first battle and logs the objects that appear and move
# (--log-objects), for finding the effect classes of a weapon (effects.rs, EffectSurvey.py).
#
# Usage (from anywhere): Source/Verify/Measure/SurveyWeapon.sh WEAPON [AMMO COUNT]
#   e.g. Source/Verify/Measure/SurveyWeapon.sh rocket_launcher ca_rockets.s 5
# WEAPON is the item script without cw_ and .s. The log is Build/Logs/Survey/WEAPON.txt (only the
# object lines). Sullivan walks next to the spider, aims and fires (BattleFire.txt).
set -euo pipefail
cd "$(dirname "$0")/../../.."
w="$1"; ammo="${2:-}"; count="${3:-5}"
actions="1000;equip cw_$w.s Sullivan"
[ -n "$ammo" ] && actions+=";ammo $ammo Sullivan $count"
mkdir -p Build/Logs/Survey
INPUT=Source/Verify/Inputs/BattleFire.txt Source/Verify/Repro/ReproBattle.sh --background --deterministic --quit-after-frames 1750 \
    --repair-items "$actions" --log-objects "${FROM:-1250}-${TO:-1650}" 2>&1 | grep -a "objects:\|repair:" > "Build/Logs/Survey/$w.txt" || true
echo "SurveyWeapon: $w: $(grep -ac 'objects: draw .* new' Build/Logs/Survey/$w.txt) new objects"

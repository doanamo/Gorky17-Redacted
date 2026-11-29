#!/bin/bash
# Fires one weapon at the spider (BattleFire.txt, as SurveyWeapon.sh) twice, with the effects
# drawn between ticks and with --no-smooth-projectiles, and prints EffectsLog.py's counts for each kind of
# place: how often a moving effect stood still on screen (effects.rs).
#
# Usage (from anywhere): Source/Verify/Measure/MeasureWeapon.sh WEAPON [AMMO COUNT]
#   e.g. Source/Verify/Measure/MeasureWeapon.sh grenade
# Logs: Build/Logs/Measure/WEAPON-blend.txt and -tick.txt (the "effects:" lines).
set -euo pipefail
cd "$(dirname "$0")/../../.."
w="$1"; ammo="${2:-}"; count="${3:-5}"
actions="1000;equip cw_$w.s Sullivan"
[ -n "$ammo" ] && actions+=";ammo $ammo Sullivan $count"
mkdir -p Build/Logs/Measure
for mode in blend tick; do
    extra=()
    [ $mode = tick ] && extra=(--no-smooth-projectiles)
    INPUT=Source/Verify/Inputs/BattleFire.txt Source/Verify/Repro/ReproBattle.sh --background --deterministic --quit-after-frames "${FRAMES:-1800}" \
        --repair-items "$actions" --log-camera ${extra[@]+"${extra[@]}"} 2>&1 | grep -a "effects:" > "Build/Logs/Measure/$w-$mode.txt" || true
    for kind in projectile particles sparks sprite model transform; do
        r=$(python3 -I Tools/Analysis/Scripts/EffectsLog.py "Build/Logs/Measure/$w-$mode.txt" $kind | grep '^ALL' || true)
        case "$r" in *"places=0 "*|"") ;; *) echo "$w $mode $kind: $r" ;; esac
    done
done

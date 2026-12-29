#!/bin/bash
# Fires each given weapon at the spider (BattleFire.txt) and lists, per weapon, the frames after the
# battle is up (1000 on) that took over 30 ms and the textures made into fonts (text_edges.rs):
# the first-attack hitch. Frames are deterministic-run frames; the logs are Build/Logs/Hitch/WEAPON.txt.
# START=frame: where the list begins (default 1000).
# Usage: Source/Verify/Measure/SurveyHitch.sh WEAPON[:AMMO] ...   (e.g. pistol:ca_pistolammo.s shotgun:ca_shotgun_ammo.s)
set -euo pipefail
cd "$(dirname "$0")/../../.."
mkdir -p Build/Logs/Hitch
for spec in "$@"; do
    w="${spec%%:*}"; ammo=""; [ "$w" != "$spec" ] && ammo="${spec#*:}"
    actions="1000;equip cw_$w.s Sullivan"
    [ -n "$ammo" ] && actions+=";ammo $ammo Sullivan 5"
    INPUT=Source/Verify/Inputs/BattleFire.txt Source/Verify/Repro/ReproBattle.sh --background --full-picture --deterministic --quit-after-frames 2000 \
        --repair-items "$actions" --log-frame-timing > "Build/Logs/Hitch/$w.txt" 2>&1 || true
    echo "== $w"
    awk -v start="${START:-1000}" '/bridge: timing/{n++; if (n>=start && $4>30) print "  slow frame", n, $4, "ms"} /a font, distance/{print "  font made at frame", n+1, $3, $4, $5}' "Build/Logs/Hitch/$w.txt"
done

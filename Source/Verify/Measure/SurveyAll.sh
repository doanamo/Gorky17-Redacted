#!/bin/bash
# SurveyWeapon.sh for every weapon (one run of about 20 s each), then EffectSurvey.py on each log:
# the effect classes every weapon creates and the float triples that move. Output:
# Build/Logs/Survey/<weapon>.txt and Build/Logs/Survey/Summary.txt.
set -uo pipefail
cd "$(dirname "$0")/../../.."
list="pistol:ca_pistolammo.s revolver:ca_revolverammo.s riffle:ca_riffleammo.s shotgun:ca_shotgun_ammo.s chaingun:ca_chaingun_ammo.s \
 dartgun:ca_darts.s flaregun:ca_flares.s napalm_launcher:ca_napalm.s flame_thrower:ca_napalm.s rocket_launcher:ca_rockets.s missile: \
 nitrogen_thrower: ion_rifle: blaster: energy_beam: shocker: grenade: gas_grenade: molotov: bomb_stun: time_bomb: explosives: \
 knife_throwing: lighting_strike: distractor: actracting_device: axe: crowbar: baseball: hammer: truncheon: stilleto: kduster: bayonet: rock: matches: vodka: gasoline:"
: > Build/Logs/Survey/Summary.txt
for e in $list; do
    w="${e%%:*}"; a="${e#*:}"
    if [ -n "$a" ]; then Source/Verify/Measure/SurveyWeapon.sh "$w" "$a" 10; else Source/Verify/Measure/SurveyWeapon.sh "$w"; fi
    { echo "=== $w"; python3 -I Tools/Analysis/Scripts/EffectSurvey.py "Build/Logs/Survey/$w.txt"; } >> Build/Logs/Survey/Summary.txt
done
echo "SurveyAll: done"

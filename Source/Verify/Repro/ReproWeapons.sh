#!/bin/bash
# The first battle with every weapon and ammo in Sullivan's bag, for trying the projectiles and
# effects (effects.rs). Real time, in the window (add --background for none). Sullivan holds the
# rocket launcher; the rest is in his bag (item list button, then click an item and drop it on
# the attack box). Weapons and ammo are made as the heroes' first turn starts (GIVE=turn; not
# before the battle: items made in the first location lose their ammo in it) with --repair-items
# (save_repair.rs). The new game save is loaded directly (--load 1) and BattleWeapons.txt walks
# into the battle, waiting for the game at each step, not for frames.
#
# Usage (from anywhere): Source/Verify/Repro/ReproWeapons.sh [game options]
#   GIVE=frame  when the items are made instead (a frame of the run)
#   INPUT=file  another input script, one that clicks through the main menu itself
set -euo pipefail
cd "$(dirname "$0")/../../.."
give="${GIVE:-turn}"
args=("$@")
actions="$give;equip cw_rocket_launcher.s Sullivan"
for w in pistol revolver riffle shotgun chaingun dartgun flaregun flame_thrower napalm_launcher nitrogen_thrower ion_rifle blaster energy_beam shocker \
         grenade gas_grenade molotov bomb_stun time_bomb explosives knife_throwing lighting_strike distractor actracting_device missile \
         axe crowbar baseball hammer truncheon stilleto kduster bayonet rock matches vodka gasoline; do
    actions+=";weapon cw_$w.s Sullivan"
done
for a in "rockets 20" "pistolammo 40" "revolverammo 40" "riffleammo 40" "shotgun_ammo 40" "chaingun_ammo 60" "darts 20" "flares 20" "napalm 20"; do
    read -r name count <<< "$a"
    actions+=";ammo ca_$name.s Sullivan $count"
done
# Another script (INPUT=file) starts at the main menu, as ReproBattle.sh's do.
if [ -n "${INPUT:-}" ]; then
    exec Source/Verify/Repro/ReproBattle.sh --repair-items "$actions" ${args[@]+"${args[@]}"}
fi
INPUT=Source/Verify/Inputs/BattleWeapons.txt exec Source/Verify/Repro/ReproBattle.sh --load 1 --repair-items "$actions" ${args[@]+"${args[@]}"}

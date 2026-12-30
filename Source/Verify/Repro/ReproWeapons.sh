#!/bin/bash
# The first battle with every weapon and ammo in Sullivan's bag, for trying the projectiles and
# effects (effects.rs). Real time, in the window (add --background for none). Sullivan holds the
# rocket launcher; the rest is in his bag (item list button, then click an item and drop it on
# the attack box). The game starts in the battle itself (--level 01__port_bulldozer: a new game's
# party, no menu, no save and no walk there), and the weapons and ammo are made as the heroes'
# first turn starts (GIVE=turn; not before the battle: items made earlier lose their ammo in it)
# with --repair-items (save_repair.rs).
#
# Usage (from anywhere): Source/Verify/Repro/ReproWeapons.sh [game options]
#   GIVE=frame  when the items are made instead (a frame of the run)
#   INPUT=file  an input script that loads the new game save and walks into the battle itself,
#               as ReproBattle.sh's do: the run then starts at the main menu through that script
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
if [ -n "${INPUT:-}" ]; then
    exec Source/Verify/Repro/ReproBattle.sh --repair-items "$actions" ${args[@]+"${args[@]}"}
fi
game="$(Tools/GameFolder.sh)" || exit 1  # the game the player chose (the setting game-folder)
test -x Build/Game || { echo "ReproWeapons: Build/Game missing: run Source/Build.sh first" >&2; exit 1; }
rm -rf Build/Repro/Saves  # this run's own saves, never the player's
Tools/ShareUpscalerCache.sh Build/Repro/Saves "$@"
exec Build/Game --skip-videos --saves Build/Repro/Saves --level 01__port_bulldozer --repair-items "$actions" ${args[@]+"${args[@]}"} --game-folder "$game"

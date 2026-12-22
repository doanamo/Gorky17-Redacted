#!/bin/bash
# Repro for chest_take.rs (ammo taken from a chest vanishing when the hero has no stack of it).
# Starts in 01_port_store (--level: a new game, Sullivan alone), deletes Sullivan's rifle and Uzi
# ammo stacks (--repair-items `delete`, as a stack lost to a bug), then opens the store's chest
# and takes all (StoreChest.txt): four rifle ammo items of 6 and one Uzi ammo of 6. Once with the
# fix and once with --no-keep-chest-ammo; the items are listed before (2900) and after (3250). The
# fix gives Sullivan a rifle stack of 24 and an Uzi stack of 6 ("gorky17: chest: 2 ammo item(s)
# ..."); the original loses them. Background, deterministic; logs in Build/Repro/Chest-fixed.txt
# and Build/Repro/Chest-original.txt.
# The chest holds the original amounts here (--no-dynamic-loot; ReproLoot.sh checks the others).
# Usage: Source/Verify/Repro/ReproChest.sh
set -euo pipefail
root="$(cd "$(dirname "$0")/../../.." && pwd)"
cd "$root"
game="$(Tools/GameFolder.sh)" || exit 1  # the game the player chose (the setting game-folder)
mkdir -p Build/Repro/ChestSaves
for mode in fixed original; do
    opt=(); [ $mode = original ] && opt=(--no-keep-chest-ammo)
    log="Build/Repro/Chest-$mode.txt"
    set +e
    Build/Game --background --no-metal --deterministic --skip-intro-videos --saves Build/Repro/ChestSaves \
        --no-dynamic-loot --level 01_port_store --input Source/Verify/Inputs/StoreChest.txt --quit-after-frames 3300 \
        --repair-items "1900;delete su_am_rifle;delete su_am_chaingun" --dump-items 2900,3250 ${opt[@]+"${opt[@]}"} \
        --game-folder "$game" > "$log" 2>&1
    code=$?
    set -e
    # Sullivan's ammo from the chest after Take All.
    taken=$(awk '/items frame 3250:$/{f=1;next} /items frame 3250: /{f=0} f' "$log" | grep -E ' 01st_(rifle|uzi)_ammo[0-9]+ .*owner=sullivan' \
        | sed -E 's/^ *item [^ ]+ ([^ ]+) .* count=([0-9]+) .*/\1 \2/' | paste -sd, - || true)
    printf '%-9s exit %s, chest lines: %s, Sullivan has from the chest: %s, fatal: %s\n' "$mode" "$code" \
        "$(grep -c 'gorky17: chest:' "$log")" "${taken:-nothing}" "$(grep -c 'fatal' "$log")"
done

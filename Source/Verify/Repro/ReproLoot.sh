#!/bin/bash
# Repro for dynamic_loot.rs. Checks, in two chests and a safe, that their amounts follow the difficulty, once:
#   store   01_port_store's chest on easy, looked into, left full and quick-saved; then loaded on
#           hard: the amounts stay easy's, nothing is printed again, and Sullivan can take them.
#   shop    04_city_shop's chest on easy, whose party lacks everything there: more grenades than
#           the original's 6, made as weapons, all taken by Sullivan.
#   safe    01_port_chief's safe opened with its code on hard, left full and quick-saved; then
#           loaded on easy: nothing is printed again, and Sullivan takes hard's amounts.
#   off     the store's chest with --no-dynamic-loot: the original's amounts.
# Prints ok/DIFF lines, exit code 1 on a difference. Background, deterministic (a few seconds);
# logs in Build/Repro/Loot.
# Usage: Source/Verify/Repro/ReproLoot.sh
set -euo pipefail
root="$(cd "$(dirname "$0")/../../.." && pwd)"
cd "$root"
game="$(Tools/GameFolder.sh)" || exit 1  # the game the player chose (the setting game-folder)
out=Build/Repro/Loot
rm -rf "$out"; mkdir -p "$out"
differ=0
run() {  # name, saves folder, input, frames, frame to list the items at, options...
    local name="$1" saves="$2" input="$3" frames="$4" dump="$5"; shift 5
    Build/Game --background --no-metal --deterministic --skip-intro-videos --saves "$out/$saves" \
        --input "Source/Verify/Inputs/$input.txt" --quit-after-frames "$frames" --dump-items "$dump" \
        --game-folder "$game" "$@" > "$out/$name.txt" 2>&1 || true   # exit code 4: --quit-after-frames
}
expect() {  # label, got, expected
    if [ "$2" = "$3" ]; then echo "  ok    $1: $2"; else echo "  DIFF  $1: got \"$2\", expected \"$3\""; differ=1; fi
}
count() { grep -cE "^  item .* $2" "$out/$1.txt" || true; }   # item lines matching a pattern
rounds() { grep -E "^  item [^ ]+ 01st_rifle_ammo01 " "$out/$1.txt" | grep -oE ' count=[0-9]+' | tr -d ' ' | paste -sd, -; }

run store store LootSave 3400 3100 --level 01_port_store --loot-difficulty easy &
run shop shop LootShop 3300 3250 --level 04_city_shop --loot-difficulty easy &
wait
run reload store LootReload 1500 1150 --load 31 --loot-difficulty hard &
run taken store LootReload 1500 1450 --load 31 --loot-difficulty hard &
wait
run safe safe LootSafe 3950 3500 --level 01_port_chief --loot-difficulty hard &
run off off LootSave 3000 2940 --level 01_port_store --no-dynamic-loot &
wait
run safe_taken safe LootSafeReload 1500 1450 --load 31 --loot-difficulty easy

expect "store: changed once" "$(grep -c 'loot: box01_store_itm on easy' "$out/store.txt" || true)" 1
expect "store: rifle rounds, tapes" "$(rounds store), $(count store '01st_atape.*owner= ')" "count=16, 7"
expect "loaded on hard: not changed again" "$(grep -c 'gorky17: loot' "$out/reload.txt" || true)" 0
expect "loaded on hard: rifle rounds, tapes" "$(rounds reload), $(count reload '01st_atape.*owner= ')" "count=16, 7"
expect "loaded, taken: tapes Sullivan has" "$(count taken '01st_atape.*owner=[Ss]ullivan')" 7
expect "shop: gas grenades Sullivan has" "$(count shop '04cs_gas_grenade.*owner=[Ss]ullivan')" 9
expect "safe: grenades, painkillers" "$(count safe '01pch_grenade.*owner= '), $(count safe '01pch_painkiller.*owner= ')" "1, 1"
expect "safe, loaded on easy: not changed again" "$(grep -c 'gorky17: loot' "$out/safe_taken.txt" || true)" 0
expect "safe, taken: stun gun, grenade, painkiller, and 8 shells in Sullivan's stack" \
    "$(count safe_taken '01pch_.*owner=[Ss]ullivan'), $(count safe_taken 'su_am_shotgun .*count=8 ')" "3, 1"
expect "off: rifle rounds, tapes" "$(rounds off), $(count off '01st_atape.*owner= ')" "count=6, 6"
expect "off: nothing printed" "$(grep -c 'gorky17: loot' "$out/off.txt" || true)" 0
expect "errors" "$(cat "$out"/*.txt | grep -ciE 'fatal|BOX ERROR|MessageBox' || true)" 0
exit $differ

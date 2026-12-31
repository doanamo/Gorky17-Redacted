#!/bin/bash
# Repro for dynamic_loot.rs and spare_ammo.rs. Checks, in four chests and a safe, that their amounts follow the difficulty, once:
#   store   01_port_store's chest on easy, looked into, left full and quick-saved; then loaded on
#           hard: the amounts stay easy's, nothing is printed again, and Sullivan can take them.
#   shop    04_city_shop's chest on easy, whose party lacks everything there: more grenades than
#           the original's 6, made as weapons, all taken by Sullivan.
#   full    the shop's chest on easy left full and quick-saved, its 9 grenades in a list that fits a
#           line of a save; then loaded, where Sullivan takes all 9.
#   citadel 01_port_citadel's chest, whose 8 knives are too long a list in the original. On easy with
#           3 grenades in the bag it keeps 8, a line of exactly the longest length: left full,
#           quick-saved and loaded, it is not changed again and all are taken. Quick-saved
#           unopened, which cuts the list, all 8 are there after loading, with --no-dynamic-loot too.
#   safe    01_port_chief's safe opened with its code on hard, left full and quick-saved; then
#           loaded on easy: nothing is printed again, and Sullivan takes hard's amounts.
#   spare   01_port_silos' chest with the party's guns dry and one Uzi without rounds: two rows added,
#           left full and quick-saved; then loaded, where Sullivan takes both. The luck comes from
#           the chest and the party, so it is the same in every run.
#   dry     the same party without spare ammo: nothing added.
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
    Build/Game --headless --deterministic --skip-intro-videos --saves "$out/$saves" \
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
run full full LootShopSave 3400 3100 --level 04_city_shop --loot-difficulty easy &
wait
run full_taken full LootShopReload 1500 1450 --load 31 --loot-difficulty hard &
grenade="weapon cw_grenade.s Sullivan"
run citadel citadel LootCitadelSave 3300 3100 --level 01_port_citadel --loot-difficulty easy --repair-items "1500;$grenade;$grenade;$grenade" &
wait
run citadel_taken citadel LootCitadelReload 1500 1450 --load 31 --loot-difficulty hard &
run unopened unopened LootUnopenedSave 2200 1900 --level 01_port_citadel &
wait
run unopened_taken unopened LootCitadelUnopened 1950 1900 --load 31 --no-dynamic-loot &
run off off LootSave 3000 2940 --level 01_port_store --no-dynamic-loot &
wait
run safe_taken safe LootSafeReload 1500 1450 --load 31 --loot-difficulty easy &
dry="1500;delete su_am_pistol;delete ov_am_pistol;delete tr_am_pistol;delete su_am_rifle;delete ov_am_rifle;delete tr_am_rifle;weapon cw_chaingun.s Sullivan"
run spare spare LootSpare 3400 3100 --level 01_port_silos --repair-items "$dry" &
wait
run dry dry LootSpare 3300 3100 --level 01_port_silos --no-spare-ammo --repair-items "$dry" &
run spare_taken spare LootSpareReload 1500 1450 --load 31 &
wait

# The chests' own items and those made with short names, by item id.
tapes="(01st_atape.|m.....) id58=0x48" grenades="(04cs_gas_grenade.|m.....) id58=0x403" knives="(01cit_knife_throw..|m.....) id58=0x28"
expect "store: changed once" "$(grep -c 'loot: box01_store_itm on easy' "$out/store.txt" || true)" 1
expect "store: rifle rounds, tapes" "$(rounds store), $(count store "$tapes owner= ")" "count=16, 7"
expect "loaded on hard: not changed again" "$(grep -c 'gorky17: loot' "$out/reload.txt" || true)" 0
expect "loaded on hard: rifle rounds, tapes" "$(rounds reload), $(count reload "$tapes owner= ")" "count=16, 7"
expect "loaded, taken: tapes Sullivan has" "$(count taken "$tapes owner=[Ss]ullivan")" 7
expect "shop: gas grenades Sullivan has" "$(count shop "$grenades owner=[Ss]ullivan")" 9
expect "shop, left full, loaded and taken: gas grenades Sullivan has" \
    "$(count full_taken "$grenades owner=[Ss]ullivan")" 9
expect "citadel: knives, too long a list" "$(count citadel "$knives owner= "), $(grep -c 'too long' "$out/citadel.txt" || true)" "8, 1"
expect "citadel, loaded: not changed or mended again" "$(grep -c 'gorky17: loot' "$out/citadel_taken.txt" || true)" 0
expect "citadel, loaded and taken: knives Sullivan has" "$(count citadel_taken "$knives owner=[Ss]ullivan")" 8
expect "citadel, saved unopened, off, taken: knives Sullivan has" "$(count unopened_taken "$knives owner=[Ss]ullivan")" 8
expect "safe: grenades, painkillers" "$(count safe '01pch_grenade.*owner= '), $(count safe '01pch_painkiller.*owner= ')" "1, 1"
expect "safe, loaded on easy: not changed again" "$(grep -c 'gorky17: loot' "$out/safe_taken.txt" || true)" 0
expect "safe, taken: stun gun, grenade, painkiller, and 8 shells in Sullivan's stack" \
    "$(count safe_taken '01pch_.*owner=[Ss]ullivan'), $(count safe_taken 'su_am_shotgun .*count=8 ')" "3, 1"
expect "spare: rows added" "$(count spare 'box01_psilos_itm_spare. .*owner= ')" 2
expect "spare, loaded and taken: rifle and pistol rounds Sullivan has" \
    "$(count spare_taken 'box01_psilos_itm_spare4 .*owner=[Ss]ullivan .*count=3 '), $(count spare_taken 'box01_psilos_itm_spare5 .*owner=[Ss]ullivan .*count=3 ')" "1, 1"
expect "dry: nothing added" "$(count dry 'box01_psilos_itm_spare')" 0
expect "off: rifle rounds, tapes" "$(rounds off), $(count off '01st_atape.*owner= ')" "count=6, 6"
expect "off: nothing printed" "$(grep -c 'gorky17: loot' "$out/off.txt" || true)" 0
expect "errors" "$(cat "$out"/*.txt | grep -ciE 'fatal|BOX ERROR|MessageBox' || true)" 0
exit $differ

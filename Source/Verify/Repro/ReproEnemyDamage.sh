#!/bin/bash
# Repro for enemy_damage.rs (enemy attacks dealing the damage of the balance table). Starts the
# port silos battle (--level 01__port_silos: Cutter Pill ×2, Hound ×3, RC28 ×2) and ends the
# heroes' turns (BattleSqueaker.txt's End turn clicks) so the monsters come and attack. Once with
# the table and once with --no-stronger-weak-enemies. Prints, for each: how many of the table's
# lines were applied ("gorky17: enemy damage: wp_rc28short.ss 10 -> 25", the two RC28), the
# enemy weapons' damage from --dump-items at 900 (RC28 25 with the table, 10 without; the others
# unchanged) and the heroes' health at 3500 and 5000: between them an RC28 hits Trantigne for 25
# with the table, 11 without. Background, deterministic; logs in Build/Repro/EnemyDamage-table.txt
# and Build/Repro/EnemyDamage-original.txt.
# Usage: Source/Verify/Repro/ReproEnemyDamage.sh
set -euo pipefail
root="$(cd "$(dirname "$0")/../../.." && pwd)"
cd "$root"
game="$(Tools/GameFolder.sh)" || exit 1  # the game the player chose (the setting game-folder)
mkdir -p Build/Repro/EnemyDamageSaves
for mode in table original; do
    opt=(); [ $mode = original ] && opt=(--no-stronger-weak-enemies)
    log="Build/Repro/EnemyDamage-$mode.txt"
    set +e
    Build/Game --background --no-metal --deterministic --skip-intro-videos --saves Build/Repro/EnemyDamageSaves \
        --level 01__port_silos --input Source/Verify/Inputs/BattleSqueaker.txt --quit-after-frames 5100 \
        --dump-items 900,3500,5000 ${opt[@]+"${opt[@]}"} --game-folder "$game" > "$log" 2>&1
    code=$?
    set -e
    # The enemies' weapons at 900: items with a damage whose owner is a battle object (01sl_...).
    weapons=$(awk '/items frame 900:$/{f=1;next} /items frame 900: /{f=0} f' "$log" | grep -E ' owner=01sl_' \
        | sed -E 's/.* owner=([^ ]*) .* damage=([0-9-]+) .*/\1 \2/' | paste -sd, - || true)
    printf '%-8s exit %s, applied: %s, fatal: %s\n' "$mode" "$code" "$(grep -c 'gorky17: enemy damage: wp_' "$log")" "$(grep -c 'fatal' "$log")"
    printf '         weapons at 900: %s\n' "${weapons:-none}"
    grep -E 'items frame (3500|5000): party' "$log" | sed -E 's/ at [0-9,-]+//g; s/^gorky17: items /         /'
done

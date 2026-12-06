#!/bin/bash
# Lists how far every enemy attack reaches: starts each battle of DATAMINE.md's battle table
# (`--level`, in the background, read-only saves) and dumps every weapon's reach pattern
# (`--dump-reach`, testing/studies.rs) once the battle is set up. Prints one line per attack and
# owner kind (the owner's name without its location prefix and number), the battles it is in,
# with its attack kind, damage, effective range (the farthest range distance, the larger of the x
# and y steps, at its best efficiency), full reach and efficiencies by distance; boss fights
# (DATAMINE.md's list) are marked. Then the starting party's weapons as a comparison.
# Logs in Build/Repro/EnemyReach/<battle>/Log.txt.
# Usage: Source/Verify/Measure/ListEnemyReach.sh
set -uo pipefail
root="$(cd "$(dirname "$0")/../../.." && pwd)"
cd "$root"
game="$(Tools/GameFolder.sh)" || exit 1  # the game the player chose (the setting game-folder)
S=Build/Repro/EnemyReach
rm -rf "$S"

# The battles: the rows after the table header "| Battle | Enemies | Count |".
battles=$(awk '/^\| Battle \| Enemies \| Count \|/ { on = 1; next } on && /^\|---/ { next } on && /^\| `/ { split($0, f, "`"); print f[2]; next } on { exit }' Docs/DATAMINE.md)
bosses=$(grep -E '^Boss fights' Docs/DATAMINE.md | grep -oE '`[0-9]{2}__[^`]+`' | tr -d '`')

run() { # battle
    local d="$S/$1"
    mkdir -p "$d/Saves" "$d/Replays"
    Build/Game --background --deterministic --skip-intro-videos --skip-dialogues --saves "$d/Saves" --replays "$d/Replays" \
        --level "$1" --dump-reach 900 --quit-after-frames 950 --game-folder "$game" > "$d/Log.txt" 2>&1
}

running=0
for battle in $battles; do
    run "$battle" &
    running=$((running + 1))
    if [ "$running" -ge 6 ]; then wait; running=0; fi
done
wait

for battle in $battles; do
    boss=no
    grep -qxF "$battle" <<< "$bosses" && boss=yes
    grep -h 'reach frame 900: ' "$S/$battle/Log.txt" | sed 's/^gorky17: reach frame 900: //' | awk -v battle="$battle" -v boss="$boss" '
        # An enemy: an owner that is no hero ("n/a" owns the fists everyone may use; loot has none).
        { owner = $2; sub(/^owner=/, "", owner) }
        $3 != "hero=no" || owner == "n/a" || owner == "" { next }
        {
            # The kind of enemy: without its location prefix ("04cc_specnaz7", "05g3_nato1") and number.
            sub(/^[0-9][0-9][a-z0-9]*_/, "", owner); sub(/[0-9]+$/, "", owner)
            rest = $4; for (i = 5; i <= NF; i++) rest = rest " " $i
            print owner "\t" rest "\t" battle (boss == "yes" ? " (boss)" : "")
        }'
done | sort | awk -F'\t' '
    { key = $1 "\t" $2; if (!(key in where)) { order[++n] = key; where[key] = $3 } else if (index(where[key], $3) == 0) where[key] = where[key] ", " $3 }
    END { for (i = 1; i <= n; i++) { split(order[i], k, "\t"); printf "%-16s %s\n    in %s\n", k[1], k[2], where[order[i]] } }'

echo "== the heroes' weapons (each battle starts a new game, so only the starting party's)"
for battle in $battles; do
    grep -h 'reach frame 900: ' "$S/$battle/Log.txt" | sed 's/^gorky17: reach frame 900: //' | awk '$3 == "hero=yes" { sub(/^[a-z]+_/, "", $1); $2 = ""; $3 = ""; print }'
done | sort -u | sed 's/  */ /g'

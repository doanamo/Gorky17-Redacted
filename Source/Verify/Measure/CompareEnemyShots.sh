#!/bin/bash
# Shows what the soldiers' gun falloff (gun_falloff.rs, `soldier-gun-falloff`) and the enemies'
# best shot (enemy_ai.rs, `soldier-best-shots`) do in the battles with soldiers: the crossing
# (Specnaz ×7, Kozov), the lab's group 3 (Nato ×5) and Lamare's (Lamare, Nato ×3). Each battle plays
# deterministically in the background, the heroes only ending their turns, with Build/Game as
# built: "new" (both on), "falloff" (--no-soldier-best-shots) and "original" (both off). Prints for
# each run the soldiers' attacking plans by the range distance (the larger of the x and y steps) to
# the attacked tile, from the square the shot is fired from and from the square the walk ends on
# (the planner may shoot on the way and walk on; enemy_moves.rs's plan lines), their hits on the
# heroes (the battle replay: count, damage in all, average), the enemies' turns played and how the
# battle ended.
# Logs and replays in Build/Repro/EnemyShots/<battle>/{new,falloff,original}/.
# Usage: Source/Verify/Measure/CompareEnemyShots.sh
set -uo pipefail
root="$(cd "$(dirname "$0")/../../.." && pwd)"
cd "$root"
game="$(Tools/GameFolder.sh)" || exit 1  # the game the player chose (the setting game-folder)
S=Build/Repro/EnemyShots
rm -rf "$S"

run() { # battle side level options...
    local d="$S/$1/$2" level="$3"; shift 3
    mkdir -p "$d/Saves" "$d/Replays"
    Build/Game --background --deterministic --skip-intro-videos --skip-dialogues --saves "$d/Saves" --replays "$d/Replays" \
        --level "$level" --input Source/Verify/Inputs/BattleSqueaker.txt --quit-after-frames 11500 "$@" \
        --game-folder "$game" > "$d/Log.txt" 2>&1
}

BATTLES=("crossing 04__city_crossing" "group3 05__lab_group3" "lamare 05__lab_lamare")
# One game at a time: nine at once keep every core busy for minutes.
for battle in "${BATTLES[@]}"; do
    read -r name level <<< "$battle"
    run "$name" new "$level"
    run "$name" falloff "$level" --no-soldier-best-shots
    run "$name" original "$level" --no-soldier-gun-falloff --no-soldier-best-shots
done

# The soldiers: the owners of the guns gun_falloff.rs changes (their names hold these words).
SOLDIERS='specnaz|nato|kozov|lamare'
for battle in "${BATTLES[@]}"; do
    read -r name level <<< "$battle"
    echo "== $name ($level)"
    for side in new falloff original; do
        d="$S/$name/$side"
        replay=$(ls "$d"/Replays/*/replay.txt 2>/dev/null | head -1)
        if [ -z "$replay" ]; then echo "   $side: no replay"; continue; fi
        # enemy_moves.rs: "plan N NAME: K steps to (X, Y) ..., attack at (TX, TY) over M squares
        # from (FX, FY)"; the replay: "hit HERO DAMAGE by NAME health A -> B".
        distances() { # which: from or end
            grep -E "enemy moves: plan [0-9]+ [^ ]*($SOLDIERS)[^ ]*: [0-9]+ steps to .*attack at .* from \(" "$d/Log.txt" \
                | sed -E 's/.* steps to \((-?[0-9]+), (-?[0-9]+)\).*attack at \((-?[0-9]+), (-?[0-9]+)\).* from \((-?[0-9]+), (-?[0-9]+)\).*/\1 \2 \3 \4 \5 \6/' \
                | awk -v which="$1" '
                    { x = which == "from" ? $5 : $1; y = which == "from" ? $6 : $2
                      dx = x - $3; dy = y - $4; if (dx < 0) dx = -dx; if (dy < 0) dy = -dy; n[dx > dy ? dx : dy]++ }
                    END { for (i = 0; i <= 12; i++) if (n[i]) printf " %d:%d", i, n[i] }'
        }
        from=$(distances from)
        end=$(distances end)
        hits=$(grep -E "^  hit [^ ]+ -?[0-9]+ by [^ ]*($SOLDIERS)" "$replay" | awk '
            { n++; sum += $3 } END { if (n) printf "%d hits, %d damage, %.1f a hit", n, sum, sum / n; else print "no hits" }')
        over=$(grep -oE 'replay: battle over \([a-z]+\)' "$d/Log.txt" | sed 's/replay: //')
        echo "   $side: shots fired from distance (distance:plans)${from:- none}; walks ending at distance${end:- none}"
        echo "   $side: $hits; $(grep -c 'the enemies. turn took' "$d/Log.txt") enemies' turns, ${over:-the battle still on}"
    done
done

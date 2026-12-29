#!/bin/bash
# Checks that the enemy planner's speed-ups (enemy_ai.rs: the plan cache, the units lifted off
# the grid for a way through them) change no plan, and measures the planner's time. Plays
# battles deterministically in the background with Build/Game and with a baseline: another
# build of the game (BASELINE, e.g. the main checkout's Build/Game before the change), or by
# default this build with --no-plan-cache. Each battle compares every plan line (`enemy moves:
# plan …`, `enemy ai: …`) and the battle replay's turn files, printing ok or DIFF, then each
# side's searches (`enemy ai: search took …`): their count, total and longest time, and the
# distances asked and measured.
# Logs and replays in Build/Repro/ComparePlans/<battle>/{new,baseline}/.
# Usage: Source/Verify/Measure/ComparePlans.sh [BASELINE]
set -uo pipefail
root="$(cd "$(dirname "$0")/../../.." && pwd)"
cd "$root"
game="$(Tools/GameFolder.sh)" || exit 1  # the game the player chose (the setting game-folder)
baseline="${1:-}"
S=Build/Repro/ComparePlans
I=Source/Verify/Inputs
DECOYS="1000;equip cw_actracting_device.s Sullivan;equip cw_actracting_device.s Trantigne;equip cw_actracting_device.s Ovitz"
rm -rf "$S"
status=0

run() { # battle side program options...
    local d="$S/$1/$2" program="$3"; shift 3
    mkdir -p "$d/Saves" "$d/Replays"
    "$program" --background --full-picture --deterministic --skip-intro-videos --skip-dialogues --saves "$d/Saves" --replays "$d/Replays" \
        "$@" --game-folder "$game" > "$d/Log.txt" 2>&1
}

plans() { # log
    grep -E '^gorky17: (enemy moves: plan|enemy ai: )' "$1" | grep -vE 'enemy ai: (search took|plan cache)'
}

searches() { # log
    grep -oE 'search took [0-9.]+ ms: [0-9]+ distances asked, [0-9]+ measured' "$1" | awk '
        { n++; ms += $3; if ($3 > top) top = $3; asked += $5; measured += $8 }
        END { if (n) printf "%d searches, %.1f ms in all, longest %.1f ms, %d distances asked, %d measured\n", n, ms, top, asked, measured; else print "no search logged" }'
}

battle() { # name options...
    local name="$1"; shift
    run "$name" new Build/Game "$@"
    if [ -n "$baseline" ]; then
        run "$name" baseline "$baseline" "$@"
    else
        run "$name" baseline Build/Game --no-plan-cache "$@"
    fi
    local d="$S/$name" count
    count=$(plans "$d/new/Log.txt" | wc -l | tr -d ' ')
    if [ "$count" -gt 0 ] && diff <(plans "$d/new/Log.txt") <(plans "$d/baseline/Log.txt") > "$d/Plans.diff" \
        && diff -r "$d"/new/Replays/*/turns "$d"/baseline/Replays/*/turns > "$d/Turns.diff"; then
        echo "ok   $name: $count plan lines and every turn file the same"
    else
        echo "DIFF $name: $count plan lines; see $d/Plans.diff and $d/Turns.diff"
        status=1
    fi
    echo "     new:      $(searches "$d/new/Log.txt")"
    echo "     baseline: $(searches "$d/baseline/Log.txt")"
}

battle hotel --level 04__city_hotelentrance --input $I/BattleSqueaker.txt --quit-after-frames 11000
battle crossing --level 04__city_crossing --input $I/BattleCrossing.txt --quit-after-frames 4000
battle decoys --level 01__port_park --input $I/BattleDecoyPull.txt --quit-after-frames 8000 --repair-items "$DECOYS"
battle incubus --level 05__lab_incubus --input $I/BattleSqueaker.txt --quit-after-frames 16000
battle monuments --level 03__museum_monuments --input $I/BattleSqueaker.txt --quit-after-frames 11000
exit $status

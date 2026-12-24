#!/bin/bash
# Starts Gorky 17 at a turn of this battle replay, in one of two ways:
#   play   the turn's recorded state is restored and the battle is handed over to you at once
#          (from an enemies' turn the enemies act first, by their own choices)
#   watch  the replay plays itself on from that turn, each recorded action carried out as it
#          was, to its end (the battle's end, or where the recording stopped); a battle still
#          going on is then yours
# Dialogues move on by themselves (--skip-dialogues) and videos are skipped (ReplayBattle.sh
# always skips them). Your play is recorded as a replay of its
# own; the player's saves and this folder are only read. The game wrote this script with the
# replay (Runtime/Testing.md, "Battle replays"); it runs Source/Verify/Repro/ReplayBattle.sh THIS-FOLDER
# --from TURN (play: also --to TURN) --then play --skip-dialogues, with the checkout whose
# program recorded the replay, else the one this folder is in (Replays/ in its root).
#
# Usage: RunReplay.sh [TURN [play|watch]] [game options]
#   TURN  `start`, `Nh` (turn N, the heroes'), `Ne` (turn N, the enemies'), `last h`, `last e`
#         or `last` (also written out: `2 heroes`, `1 enemies`); without it the turns this
#         replay holds are listed to pick from, then the way to go on is asked
#   play or watch: how to go on from TURN (default play)
# e.g. RunReplay.sh 2e        RunReplay.sh start watch
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
script=Source/Verify/Repro/ReplayBattle.sh
root=__RECORDED_BY__
[ -x "$root/$script" ] || root="$(cd "$here/../.." && pwd)"
[ -x "$root/$script" ] || { echo "RunReplay.sh: no $script in the checkout that recorded this replay or in $root" >&2; exit 1; }

if [ $# -gt 0 ] && [ "${1#-}" = "$1" ]; then
    turn="$1"
    shift
    mode=play
    if [ $# -gt 0 ] && { [ "$1" = play ] || [ "$1" = watch ]; }; then
        mode="$1"
        shift
    fi
else
    # The turns recorded, in the order they came: start, 1h, 1e, 2h, ...
    turns=()
    labels=()
    while read -r number side; do
        case "$side" in
            start) turns+=(start); labels+=("battle start") ;;
            heroes) turns+=("$((10#$number))h"); labels+=("$((10#$number)) hero turn") ;;
            enemies) turns+=("$((10#$number))e"); labels+=("$((10#$number)) enemy turn") ;;
        esac
    done < <(ls "$here/turns" | sed -nE 's/^([0-9]+)-(start|heroes|enemies)\.txt$/\1 \2/p' | sort -k1,1n -k2,2r)
    [ ${#turns[@]} -gt 0 ] || { echo "RunReplay.sh: no turns recorded in $here" >&2; exit 1; }
    level="$(sed -n 's/^level //p' "$here/replay.txt" | head -1 | tr -d '"')"
    echo "Battle $level: start the game at which turn?"
    for i in "${!turns[@]}"; do
        echo "${turns[$i]} - ${labels[$i]}"
    done
    turn=
    while [ -z "$turn" ]; do
        printf 'Turn (e.g. %s): ' "${turns[${#turns[@]}-1]}"
        read -r pick || { echo; exit 1; }
        # 2E, "2 e", "2 enemies", 02e: all 2e.
        pick="$(printf '%s' "$pick" | tr 'A-Z' 'a-z' | tr -d ' \t' | sed -E 's/(heroes|hero|player)$/h/; s/(enemies|enemy)$/e/; s/^0+([0-9])/\1/')"
        for t in "${turns[@]}"; do
            if [ "$t" = "$pick" ]; then turn="$t"; fi
        done
        [ -n "$turn" ] || echo "RunReplay.sh: no turn $pick in this replay"
    done
    echo "Then:"
    echo "p - play on from there yourself"
    echo "w - watch the replay play on to its end (then play on, if the battle goes on)"
    mode=
    while [ -z "$mode" ]; do
        printf 'Play or watch (Enter: p): '
        read -r pick || { echo; exit 1; }
        case "$(printf '%s' "$pick" | tr 'A-Z' 'a-z' | tr -d ' \t')" in
            ''|p|play) mode=play ;;
            w|watch) mode=watch ;;
            *) echo "RunReplay.sh: $pick: p or w" ;;
        esac
    done
fi
if [ "$mode" = watch ]; then
    exec "$root/$script" "$here" --from "$turn" --then play --skip-dialogues "$@"
fi
exec "$root/$script" "$here" --from "$turn" --to "$turn" --then play --skip-dialogues "$@"

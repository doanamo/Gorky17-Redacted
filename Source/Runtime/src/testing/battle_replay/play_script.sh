#!/bin/bash
# Starts Gorky 17 at a turn of this battle replay and hands the battle over to you: the turn's
# recorded state is restored, then you play on (from an enemies' turn the enemies act first, by
# their own choices). Your play is recorded as a replay of its own; the player's saves and this
# folder are only read. The game wrote this script with the replay (RUNTIME.md, "Battle
# replays"); it runs Source/Verify/Repro/ReplayBattle.sh THIS-FOLDER --from TURN --to TURN
# --then play, with the checkout whose program recorded the replay, else the one this folder is
# in (Replays/ beside Game/).
#
# Usage: Play.sh [TURN] [game options]
#   TURN  `start`, `N heroes`, `N enemies`, `last heroes`, `last enemies` or `last`; without it
#         the turns this replay holds are listed to pick from
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
script=Source/Verify/Repro/ReplayBattle.sh
root=__RECORDED_BY__
[ -x "$root/$script" ] || root="$(cd "$here/../.." && pwd)"
[ -x "$root/$script" ] || { echo "Play.sh: no $script in the checkout that recorded this replay or in $root" >&2; exit 1; }

if [ $# -gt 0 ] && [ "${1#-}" = "$1" ]; then
    turn="$1"
    shift
else
    # The turns recorded, in the order they came: start, 1 heroes, 1 enemies, 2 heroes, ...
    turns=()
    while read -r number side; do
        if [ "$side" = start ]; then turns+=(start); else turns+=("$((10#$number)) $side"); fi
    done < <(ls "$here/turns" | sed -nE 's/^([0-9]+)-(start|heroes|enemies)\.txt$/\1 \2/p' | sort -k1,1n -k2,2r)
    [ ${#turns[@]} -gt 0 ] || { echo "Play.sh: no turns recorded in $here" >&2; exit 1; }
    level="$(sed -n 's/^level //p' "$here/replay.txt" | head -1 | tr -d '"')"
    echo "Battle $level: start the game at which turn?"
    for i in "${!turns[@]}"; do
        printf '%3d) %s\n' $((i + 1)) "${turns[$i]}"
    done
    turn=
    while [ -z "$turn" ]; do
        printf 'Turn (its number, or e.g. "3 enemies"): '
        read -r pick || { echo; exit 1; }
        if [[ "$pick" =~ ^[0-9]+$ ]] && [ "$pick" -ge 1 ] && [ "$pick" -le ${#turns[@]} ]; then
            turn="${turns[$((pick - 1))]}"
        else
            for t in "${turns[@]}"; do [ "$t" = "$pick" ] && turn="$t"; done
        fi
    done
fi
exec "$root/$script" "$here" --from "$turn" --to "$turn" --then play "$@"

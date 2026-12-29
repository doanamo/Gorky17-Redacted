#!/bin/bash
# Saves and compares pictures of the shadow pass, to prove a change leaves them byte-identical.
# Usage: Source/Verify/Measure/CompareShadowFrames.sh save DIR [game options]
#          two deterministic background runs of Build/Game: the Trabant battle (as
#          ProfileTrabant.sh: 3.5x, every 100th frame to 2000, DIR/trabant) and the walk and the
#          first battle (ReproBattle.sh: 3x, every 20th frame to 1000, DIR/battle); logs DIR/*.txt.
#        Source/Verify/Measure/CompareShadowFrames.sh compare BASE DIR
#          every *.png of BASE/{trabant,battle} against the same name in DIR (cmp); prints
#          "identical N of M" and a DiffBmp.py RESULT line for each that differs. Exit 1 if any
#          differs or is missing.
set -euo pipefail
root="$(cd "$(dirname "$0")/../../.." && pwd)"
cd "$root"
game="$(Tools/GameFolder.sh)" || exit 1  # the game the player chose (the setting game-folder)
mode=${1:?mode: save or compare}; shift
case $mode in
save)
    D=${1:?DIR}; shift
    rm -rf "$D"; mkdir -p "$D/trabant" "$D/battle"
    rm -rf Build/Repro/TrabantSaves; mkdir -p Build/Repro/TrabantSaves
    Build/Game --background --full-picture --deterministic --skip-intro-videos --saves Build/Repro/TrabantSaves \
        --level 01__port_trabant --input Source/Verify/Inputs/TrabantFacing.txt --metal-scale 3.5 \
        --quit-after-frames 2000 --save-screens "$D/trabant" --screens-every 100 "$@" --game-folder "$game" > "$D/trabant.txt" 2>&1 || true
    Source/Verify/Repro/ReproBattle.sh --background --full-picture --deterministic --metal-scale 3 --quit-after-frames 1000 \
        --save-screens "$D/battle" --screens-every 20 "$@" > "$D/battle.txt" 2>&1 || true
    echo "saved $(ls "$D/trabant" | wc -l | tr -d ' ') trabant and $(ls "$D/battle" | wc -l | tr -d ' ') battle pictures in $D"
    ;;
compare)
    BASE=${1:?BASE}; D=${2:?DIR}
    total=0; same=0; bad=()
    for part in trabant battle; do
        for f in $(cd "$BASE/$part" && ls *.png); do
            total=$((total + 1))
            if [ -f "$D/$part/$f" ] && cmp -s "$BASE/$part/$f" "$D/$part/$f"; then same=$((same + 1)); else bad+=("$part/$f"); fi
        done
    done
    echo "identical $same of $total"
    for f in ${bad[@]+"${bad[@]}"}; do
        if [ -f "$D/$f" ]; then
            printf '%-28s ' "$f"; python3 -I Tools/Analysis/Scripts/DiffBmp.py "$BASE/$f" "$D/$f" "$D/diff_${f//\//_}" | grep RESULT || true
        else
            echo "$f missing"
        fi
    done
    [ "$same" = "$total" ]
    ;;
*) echo "CompareShadowFrames: unknown mode $mode" >&2; exit 2 ;;
esac

#!/bin/bash
# Checks the interface Lock without a read-back in widescreen (direct3d/renderer.rs `lock`, `overlay`): each
# input script is run on the battle repro save (ReproWidescreen.sh, Metal, deterministic,
# background) with and without --original-interface-lock, and the saved 640-wide-frame pictures
# (every 50th frame) are compared (DiffBmp.py, threshold 40). Prints, per script, the number of
# pictures, the largest "darker + brighter" pixel count and the frame it is at, and the
# widest box of change. Pictures in Build/Repro/WideLockCompare/<script>/{new,old}/.
# Usage: Source/Verify/Measure/CompareWideInterfaceLock.sh [width (default 854)] [scale (default 3)] [script ...]
#   scripts: file names in Source/Verify/Inputs/ (default: a list of the Wide*.txt and InventoryDrag.txt)
set -o pipefail
root="$(cd "$(dirname "$0")/../../.." && pwd)"
cd "$root"
width="${1:-854}"; scale="${2:-3}"; [ $# -gt 0 ] && shift; [ $# -gt 0 ] && shift
scripts=("$@")
[ ${#scripts[@]} = 0 ] && scripts=(WideTurn.txt WideTooltip.txt WideLevelUp.txt WideVictory.txt WideBattleStep.txt WideScaledPanel.txt WideScaledSkills.txt WideScaledStats.txt WideDialogueResize.txt InventoryDrag.txt WideWalkLeft.txt)
out=Build/Repro/WideLockCompare
rm -rf "$out"; mkdir -p "$out"
for s in "${scripts[@]}"; do
    n=${s%.txt}
    for v in new old; do
        extra=(); [ $v = old ] && extra=(--original-interface-lock)
        RENDERER="--metal --metal-scale $scale" INPUT="Source/Verify/Inputs/$s" SCREENS_EVERY=50 \
            Source/Verify/Repro/ReproWidescreen.sh battle 1400 "$width" "${extra[@]}" > "$out/$n-$v.log" 2>&1
        mkdir -p "$out/$n/$v"; cp Build/Repro/WidescreenScreens/frame_*[0-9].bmp "$out/$n/$v/" 2>/dev/null
    done
    count=0; worst=0; at=-; box=""
    for f in "$out/$n/new"/frame_*.bmp; do
        b=$(basename "$f"); [ -f "$out/$n/old/$b" ] || continue
        r=$(python3 -I Tools/Analysis/Scripts/DiffBmp.py "$f" "$out/$n/old/$b" "$out/$n/diff_$b" 40 | tail -1)
        t=$(echo "$r" | sed -E 's/RESULT darker=([0-9]+) brighter=([0-9]+)/\1 \2/' | awk '{print $1+$2}')
        count=$((count+1)); [ "$t" -gt "$worst" ] && { worst=$t; at=$b; }
    done
    echo "$n: $count pictures, most changed pixels $worst at $at"
done

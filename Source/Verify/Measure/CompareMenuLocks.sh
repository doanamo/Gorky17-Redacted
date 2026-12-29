#!/bin/bash
# Checks empty_locks.rs: the main menu (frame 200) and the load menu (frame 400) saved with and
# without --no-skip-empty-locks, at --metal-scale 2, 3.5 and 3.95 (640 frame) and widescreen 854,
# Metal, deterministic, in the background (ReproMenuWidths.sh's input: the mouse on "options",
# then "load" clicked). For each pair: where the full-size pictures differ by distance from the
# edge (DiffByEdge.py), and the brightness of the outermost lines (EdgeProfile.py's RESULT line).
# Pictures in Build/Repro/LockCompare/<setting>/{original,new}/; logs beside them.
# Usage: Source/Verify/Measure/CompareMenuLocks.sh
set -uo pipefail
root="$(cd "$(dirname "$0")/../../.." && pwd)"
cd "$root"
game="$(Tools/GameFolder.sh)" || exit 1  # the game the player chose (the setting game-folder)
S=Build/Repro/LockCompare
P=Tools/Analysis/Scripts
rm -rf "$S"
run() { # setting mode options...
    local d="$S/$1/$2"; shift 2
    mkdir -p "$d/Saves"
    printf '%s\n' "100 move 320 300" "250 move 320 250" "300 click left" "380 move 320 300" > "$d/Input.txt"
    Build/Game --background --full-picture --metal --deterministic --skip-intro-videos --saves "$d/Saves" \
        --input "$d/Input.txt" --quit-after-frames 401 --save-screens "$d" --screens-every 200 \
        "$@" --game-folder "$game" > "$d/Log.txt" 2>&1
}
for setting in 2 3.5 3.95 wide854; do
    if [ "$setting" = wide854 ]; then opts=(--widescreen-width 854); else opts=(--metal-scale "$setting"); fi
    run "$setting" original "${opts[@]}" --no-skip-empty-locks --no-skip-menu-border
    run "$setting" new "${opts[@]}"
    for f in 200 400; do
        a="$S/$setting/original/frame_000${f}_full.png"; b="$S/$setting/new/frame_000${f}_full.png"
        echo "== $setting frame $f"
        python3 -I $P/DiffByEdge.py "$a" "$b" | sed 's/^/  /'
        echo "  original: $(python3 -I $P/EdgeProfile.py "$a" | grep RESULT)"
        echo "  new:      $(python3 -I $P/EdgeProfile.py "$b" | grep RESULT)"
    done
done

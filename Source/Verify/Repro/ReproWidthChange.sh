#!/bin/bash
# Repro for widescreen.rs: the places set once that must follow a change of width mid-screen
# (full screen entered or left), with the input action `width W`. Three runs through
# ReproBattle.sh at --widescreen-width 854 (background, deterministic, Software Renderer):
#   turn     WideTurnResize.txt: "Enemy Turn" / "Player Turn" while the width changes
#   summary  WideVictoryResize.txt with --victory 1100: the battle summary while it changes,
#            then a click on Close at its 640 place
#   gameover WideGameOverResize.txt with --game-over 1100: the picture taken at 640, shown at
#            854, then 640 again
#   narrow   WideGameOverNarrow.txt with --game-over 1100: the picture taken at 854, shown at 640
# Pictures every 10 frames in Build/Repro/WidthChange-<case>[-LABEL]/, logs beside them (.txt).
# Usage: Source/Verify/Repro/ReproWidthChange.sh [LABEL [game options...]]
#   e.g. ReproWidthChange.sh original --no-centred-turn-text --no-centred-battle-summary
set -euo pipefail
root="$(cd "$(dirname "$0")/../../.." && pwd)"
cd "$root"
label="${1:-}"; shift || true
suffix="${label:+-$label}"
mkdir -p Build/Repro
run() {
    local case="$1" input="$2" frames="$3"; shift 3
    local dir="Build/Repro/WidthChange-$case$suffix"
    rm -rf "$dir"; mkdir -p "$dir"
    set +e
    INPUT="Source/Verify/Inputs/$input" Source/Verify/Repro/ReproBattle.sh --background --no-metal --deterministic \
        --widescreen-width 854 --no-wide-menu --log-camera --quit-after-frames "$frames" \
        --save-screens "$dir" --screens-every 10 "$@" > "$dir.txt" 2>&1
    local code=$?
    set -e
    printf '%-9s exit %s | fatal: %s | %s\n' "$case" "$code" "$(grep -c 'fatal\|panic' "$dir.txt" || true)" "$dir"
}
run turn WideTurnResize.txt 1500 "$@"
run summary WideVictoryResize.txt 1900 --victory 1100 "$@"
run gameover WideGameOverResize.txt 1600 --game-over 1100 "$@"
run narrow WideGameOverNarrow.txt 1500 --game-over 1100 "$@"

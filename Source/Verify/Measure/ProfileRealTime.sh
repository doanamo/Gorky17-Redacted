#!/bin/bash
# The CPU work a frame of a real-time run (no --deterministic), with and without an option: what
# the deterministic profiles can't show, work repeated because the clock moves within a frame
# (theirs stands still). Two background runs each, of 200 and 800 frames, side by side; the
# difference leaves the start out. Instructions are steady from run to run; the CPU time isn't
# (the Mac's clock follows the load). About 35 s.
# Usage (from anywhere): Source/Verify/Measure/ProfileRealTime.sh "OPTION" [game options]
#   e.g. ProfileRealTime.sh --no-scenery-light --level 01__port_trabant
set -euo pipefail
root="$(cd "$(dirname "$0")/../../.." && pwd)"
cd "$root"
game="$(Tools/GameFolder.sh)" || exit 1  # the game the player chose (the setting game-folder)
option=${1:?OPTION}; shift
run() {  # saves folder, frames, game options: instructions, user and system seconds
    mkdir -p "$1"
    { /usr/bin/time -l Build/Game --background --full-picture --skip-videos --skip-dialogues --metal-scale 3.5 --saves "$1" \
        --quit-after-frames "$2" "${@:3}" --game-folder "$game" 2>&1 || true; } |
        awk '/instructions retired/ {i = $1} / real / {u = $3 + $5} END {print i, u}'
}
measure() {  # name, game options
    local d="Build/Repro/RealTime-$1" name=$1 a b
    shift
    a=$(run "$d" 200 "$@"); b=$(run "$d" 800 "$@")
    echo "$a $b" | awk -v n="$name" '{printf "%-8s %.2f M instructions, %.2f ms CPU a frame\n", n, ($3 - $1) / 600 / 1e6, ($4 - $2) / 600 * 1000}'
}
measure default "$@" &
measure option "$@" "$option" &
wait

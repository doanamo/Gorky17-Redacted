#!/bin/bash
# Repro for walk_heal.rs (out of battle the panel's push button heals the party). Starts from the
# battle repro save (ReproBattle.sh; where the player first gets control, out of battle), hurts
# the party with `hurt 60` and clicks the heal button (WalkHeal.txt), once as is and once with
# --original-push-button; prints the heals, each hero's health at the end (--dump-items has no
# health: the `walk heal` and `hurt` lines tell it) and saves the screens from frame 990 on.
# Background, deterministic; logs in Build/Repro/WalkHeal-new.txt and WalkHeal-original.txt,
# pictures in Build/Repro/WalkHeal-<mode>/.
# Usage: Source/Verify/Repro/ReproWalkHeal.sh
set -euo pipefail
root="$(cd "$(dirname "$0")/../../.." && pwd)"
cd "$root"
mkdir -p Build/Repro
for mode in new original; do
    opt=""; [ $mode = original ] && opt="--original-push-button"
    log="Build/Repro/WalkHeal-$mode.txt"
    rm -rf "Build/Repro/WalkHeal-$mode"
    mkdir -p "Build/Repro/WalkHeal-$mode"
    INPUT=Source/Verify/Inputs/WalkHeal.txt Source/Verify/Repro/ReproBattle.sh --background --software --deterministic \
        --quit-after-frames 1400 --save-screens "Build/Repro/WalkHeal-$mode" --screens-every 10 --screens-from 990 $opt > "$log" 2>&1 || true
    printf '%-9s hurt: %s, heals: %s, fatal: %s\n' "$mode" "$(grep -a -c 'gorky17: hurt:' "$log" || true)" \
        "$(grep -a 'gorky17: walk heal: ' "$log" | sed 's/gorky17: walk heal: //' | paste -sd ';' - || true)" "$(grep -a -c fatal "$log" || true)"
done

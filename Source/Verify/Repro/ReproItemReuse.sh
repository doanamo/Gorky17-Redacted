#!/bin/bash
# Repro for item_reuse.rs (the next bandage stays picked after one is used, out of battle). Starts
# from the battle repro save (ReproBattle.sh; where the player first gets control), picks the
# bandages in the item list and clicks the second and the third hero's portrait
# (ItemReuse.txt), once with the fix and once with --no-keep-item-picked, and counts the first
# hero's bandages at the end (--dump-items): the fix uses two (2 left: 1 in the bag, the next in
# the hand), the original one (3 left: the second click selects the third hero).
# Background, deterministic; logs in Build/Repro/ItemReuse-fixed.txt and ItemReuse-original.txt.
# Usage: Source/Verify/Repro/ReproItemReuse.sh
set -euo pipefail
root="$(cd "$(dirname "$0")/../../.." && pwd)"
cd "$root"
mkdir -p Build/Repro
for mode in fixed original; do
    opt=""; [ $mode = original ] && opt="--no-keep-item-picked"
    log="Build/Repro/ItemReuse-$mode.txt"
    INPUT=Source/Verify/Inputs/ItemReuse.txt Source/Verify/Repro/ReproBattle.sh --background --no-metal --deterministic \
        --quit-after-frames 1600 --dump-items 1590 $opt > "$log" 2>&1 || true
    # The first hero's (Sullivan's) bandages (id 0x47) at frame 1590, by place (0x1 bag, 0xb hand).
    places="$(grep -a 'id58=0x47' "$log" | grep -a 'owner=Sullivan ' | grep -a -o 'place=0x[0-9a-f]*' | sort | uniq -c | sed 's/^ *//' | paste -sd, -)"
    printf '%-9s reuse lines: %s, Sullivan'"'"'s bandages: %s, fatal: %s\n' "$mode" "$(grep -a -c 'gorky17: item reuse:' "$log" || true)" "$places" "$(grep -a -c fatal "$log" || true)"
done

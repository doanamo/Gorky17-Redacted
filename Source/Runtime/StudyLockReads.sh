#!/bin/bash
# Does the game read the pixels it draws over after a Lock? (TODO.md, "Skip the Lock's read back";
# Source/Runtime/RESULTS.md, "Does the interface read the picture under it"). Plays the battle repro
# (a walk in the location, then the battle) deterministically in the background twice, with
# --study-lock-fill: at every Lock that reads the GPU's picture back, guest memory is filled with
# one colour instead (0821, a dark green, then f7de, a light grey). Each Unlock logs what the game
# wrote; Tools/Analysis/Scripts/CompareLockStudy.py pairs the two runs' lines. Where the game only
# writes, both runs log the same pixels and values; where it reads the pixels under it (blending,
# darkening), they differ. Every 100th frame's pictures are also saved (dump-<fill>/) and compared
# pixel by pixel (Tools/Analysis/Scripts/CompareLockDumps.py). About a minute; logs in
# Build/Logs/LockStudy/.
#
# Usage (from anywhere): Source/Runtime/StudyLockReads.sh [frames] [game options]
#   frames: how far to play (default 1500: the walk, the battle's start and some turns)
set -euo pipefail

root="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$root"
FRAMES=${1:-1500}
shift || true
LOGS=Build/Logs/LockStudy
mkdir -p "$LOGS"
rm -rf "$LOGS"/dump-*
for fill in 0821 f7de; do
    Source/Runtime/ReproBattle.sh --background --deterministic --skip-intro-videos --quit-after-frames "$FRAMES" \
        --study-lock-fill "$fill" --study-lock-dump "$LOGS/dump-$fill" "$@" > "$LOGS/fill-$fill.txt" 2>&1 || true
    echo "fill $fill: $(grep -c 'gorky17: study:' "$LOGS/fill-$fill.txt") studied locks"
done
python3 -I Tools/Analysis/Scripts/CompareLockStudy.py "$LOGS/fill-0821.txt" "$LOGS/fill-f7de.txt"
python3 -I Tools/Analysis/Scripts/CompareLockDumps.py "$LOGS/dump-0821" 0821 "$LOGS/dump-f7de" f7de

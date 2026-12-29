#!/bin/bash
# Watches the Mac's shared events (Docs/Runtime/FramePacing.md, "Pools on our threads"): a line at each
# interval with the kernel's count for all programs together (the limit is 65,535) and the open games.
# Only reads, so it may run beside the player's game. The count must stay level while a game with
# a shown window plays: a steady rise is a thread that keeps its drawables. Hidden windows
# (--background) take none, so those runs can't tell.
#
# Usage: Source/Verify/Measure/WatchSharedEvents.sh [SECONDS] [EVERY]   (60 and 5 by default)
set -euo pipefail

end=$((SECONDS + ${1:-60}))
while [ $SECONDS -lt $end ]; do
    count="$(ioclasscount IOSurfaceSharedEvent | grep -oE '[0-9]+')"
    games="$(pgrep -x Game | tr '\n' ' ' || true)"
    echo "$(date +%T) shared events $count, games: ${games:-none}"
    sleep "${2:-5}"
done

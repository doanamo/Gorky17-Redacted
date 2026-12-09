#!/bin/bash
# Runs the game, building it first when anything changed: Build.sh skips every step that is
# up to date (under a second when nothing changed), so the program started is always the current
# code. The build's output is shown here as it happens and also saved to Build/Logs/Build.txt.
# The game runs from the project folder, as Build/Game needs.
#
# Usage (from anywhere): ./RunGame.sh [game options]      e.g. ./RunGame.sh --fullscreen
set -euo pipefail

root="$(cd "$(dirname "$0")" && pwd)"
cd "$root"
mkdir -p Build/Logs
log=Build/Logs/Build.txt
echo "RunGame: building (skips up-to-date steps)..."
SECONDS=0
if ! Source/Build.sh 2>&1 | tee "$log"; then
    echo "RunGame: the build failed (log: $log)" >&2
    exit 1
fi
echo "RunGame: built in ${SECONDS}s, starting Build/Game"
exec Build/Game "$@"

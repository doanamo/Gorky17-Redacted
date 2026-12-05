#!/bin/bash
# Runs the game, building it first when anything changed: BuildGame.sh skips every step that is
# up to date (under a second when nothing changed), so the program started is always the current
# code. The build's output is shown here as it happens and also saved to Build/Logs/BuildGame.txt.
# The game runs from the project folder, as Build/gorky17 needs.
#
# Usage (from anywhere): ./RunGame.sh [gorky17 options]      e.g. ./RunGame.sh --fullscreen
set -euo pipefail

root="$(cd "$(dirname "$0")" && pwd)"
cd "$root"
mkdir -p Build/Logs
log=Build/Logs/BuildGame.txt
echo "RunGame: building (skips up-to-date steps)..."
SECONDS=0
if ! Source/BuildGame.sh 2>&1 | tee "$log"; then
    echo "RunGame: the build failed (log: $log)" >&2
    exit 1
fi
echo "RunGame: built in ${SECONDS}s, starting Build/gorky17"
exec Build/gorky17 "$@"

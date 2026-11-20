#!/bin/bash
# Runs the game, building it first when anything changed: BuildGame.sh skips every step that is
# up to date (under a second when nothing changed), so the program started is always the current
# code. The build's output goes to Build/Logs/BuildGame.txt; only a failure is shown here.
# The game runs from the project folder, as Build/gorky17 needs.
#
# Usage (from anywhere): ./RunGame.sh [gorky17 options]      e.g. ./RunGame.sh --fullscreen
set -euo pipefail

root="$(cd "$(dirname "$0")" && pwd)"
cd "$root"
mkdir -p Build/Logs
log=Build/Logs/BuildGame.txt
if ! Source/BuildGame.sh > "$log" 2>&1; then
    echo "RunGame: the build failed (log: $log)" >&2
    grep -A3 FAILED "$log" >&2 || tail -20 "$log" >&2
    exit 1
fi
grep '^program: ' "$log"
exec Build/gorky17 "$@"

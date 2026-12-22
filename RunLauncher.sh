#!/bin/bash
# Runs the launcher, building first when anything changed: Build.sh skips every step that is
# up to date (under a second when nothing changed) and builds the game and the launcher, so both
# are the current code. The build's output is shown here as it happens and also saved to
# Build/Logs/Build.txt. The launcher runs from the project folder. While no game folder is
# chosen (the game is built from the player's gorky17.exe), only the launcher is built, to choose it.
#
# Usage (from anywhere): ./RunLauncher.sh [--first-start]
#   --first-start: the launcher as a new player first sees it, with no game folder chosen; its
#                  settings are its own, so yours stay as they are
set -euo pipefail

root="$(cd "$(dirname "$0")" && pwd)"
cd "$root"
mkdir -p Build/Logs
log=Build/Logs/Build.txt
echo "RunLauncher: building (skips up-to-date steps)..."
SECONDS=0
only=()
if ! Tools/GameFolder.sh > /dev/null 2>&1; then
    echo "RunLauncher: no game folder chosen yet: building only the launcher (choose the game there, then run this again to build the game)"
    only=(--launcher-only)
fi
if ! Source/Build.sh ${only[@]+"${only[@]}"} 2>&1 | tee "$log"; then
    echo "RunLauncher: the build failed (log: $log)" >&2
    exit 1
fi
echo "RunLauncher: built in ${SECONDS}s, starting Build/Launcher"
exec Build/Launcher "$@"

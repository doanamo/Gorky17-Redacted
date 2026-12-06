#!/bin/bash
# Prints the full path of the game's folder (the one with gorky17.exe), as the player chose it in
# the launcher: the setting game-folder in Saves/Settings.ini, from the project's folder or a full
# path, as the game reads it. The build, the tests and the analysis scripts take the game from
# here. Stops with a message when no folder is chosen or it holds no gorky17.exe.
#   soundtrack   prints the soundtrack's folder instead (soundtrack-folder; nothing when none is
#                chosen, and no check)
#   --value NAME prints the setting NAME's value as written (for Tools/LinkWorktree.sh)
# Usage (from anywhere): Tools/GameFolder.sh [soundtrack | --value NAME]
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
settings="$root/Saves/Settings.ini"

value() {  # value NAME: the setting's value, blank when the file or the line is missing
    [ -f "$settings" ] || return 0
    sed -n "s/^[[:space:]]*$1[[:space:]]*=[[:space:]]*//p" "$settings" | tail -1 | sed 's/[[:space:]]*$//'
}
full() {  # full VALUE: from the project's folder, or a full path
    case "$1" in /*) echo "$1" ;; *) echo "$root/$1" ;; esac
}

case "${1:-}" in
    --value) value "$2" ;;
    soundtrack)
        folder="$(value soundtrack-folder)"
        [ -z "$folder" ] || full "$folder"
        ;;
    "")
        folder="$(value game-folder)"
        if [ -z "$folder" ]; then
            echo "No game folder chosen: choose the folder that holds gorky17.exe in the launcher (./RunLauncher.sh), or set game-folder in $settings." >&2
            exit 1
        fi
        folder="$(full "$folder")"
        if [ ! -f "$folder/gorky17.exe" ]; then
            echo "No gorky17.exe in $folder (the setting game-folder in $settings): choose the game's folder in the launcher (./RunLauncher.sh)." >&2
            exit 1
        fi
        echo "$folder"
        ;;
    *) echo "usage: Tools/GameFolder.sh [soundtrack | --value NAME]" >&2; exit 2 ;;
esac

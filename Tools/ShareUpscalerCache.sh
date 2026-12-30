#!/bin/bash
# Lets a run with saves of its own use the player's upscaled assets (Saves/Cache), or it makes each again while
# the player waits: links SAVES/Cache to it. Only for a run in the window, which the player sees: with --headless
# or --background among the game options nothing is linked, as automated runs never write to Saves/.
# The upscaler only adds to the cache there, as in any game of the player's (one file for each picture, model and precision).
#
# Usage (from anywhere): Tools/ShareUpscalerCache.sh SAVES [game options]
#   SAVES  the run's saves folder, made new for it (deleting it later removes the link, not the cache)
set -euo pipefail
test $# -ge 1 || { sed -n '7,8p' "$0" >&2; exit 1; }
saves="$1"
shift
case " $* " in *" --background "*|*" --headless "*) exit 0 ;; esac
root="$(cd "$(dirname "$0")/.." && pwd)"
mkdir -p "$saves"
[ -e "$saves/Cache" ] || [ ! -d "$root/Saves/Cache" ] || ln -s "$(cd "$root/Saves/Cache" && pwd -P)" "$saves/Cache"

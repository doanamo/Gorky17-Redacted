#!/bin/bash
# Starts the game at the first battle, for quick repros: loads the new game save (slot 1,
# "new game") and walks into the battle (Source/Verify/Inputs/Battle.txt). Makes the save first if it
# doesn't exist yet, or with --new-save: a deterministic new game up to the save, in the
# background, with the cutscene skipped (Source/Verify/Inputs/NewGameSave.txt, a few seconds).
#
# Usage (from anywhere): Source/Verify/Repro/ReproBattle.sh [--new-save] [game options]
#   e.g. Source/Verify/Repro/ReproBattle.sh --headless --deterministic --quit-after-frames 1200
#   or, to see it, --background --deterministic --quit-after-frames 1200 --save-screens Build/Repro/Screens
#   (both: no window, focus or sound, for unattended repros while the user works on; --headless
#   draws no models: Docs/Testing.md, "Game runs")
# Game options go to the program (main.rs). Input frames are deterministic-run frames; without
# --deterministic the game runs in real time in its window, where you can play on (with the player's upscaled assets).
# INPUT=file: another input script that starts the same way (default Battle.txt; WideBattleStep.txt).
# Needs the built program (Build.sh: Build/Game) and the game folder chosen in the launcher.
# The save is kept in Build/Repro/NewGameSave (each checkout makes its own; never in Saves/, the player's); every
# run starts from a fresh copy in Build/Repro/Saves, so the kept save never changes.
set -euo pipefail

root="$(cd "$(dirname "$0")/../../.." && pwd)"
cd "$root"
game="$(Tools/GameFolder.sh)" || exit 1  # the game the player chose (the setting game-folder)
P=Build/Game
KEPT=Build/Repro/NewGameSave
test -x "$P" || { echo "ReproBattle: $P missing: run Source/Build.sh first" >&2; exit 1; }

new_save=no
if [ "${1:-}" = "--new-save" ]; then new_save=yes; shift; fi
missing=no
Tools/CopySave.sh "$KEPT" 1 Build/Repro/Saves 2>/dev/null || missing=yes

if [ $new_save = yes ] || [ $missing = yes ]; then
    echo "ReproBattle: making the new game save (a deterministic new game in the background)"
    rm -rf Build/Repro/MakeSave
    mkdir -p Build/Repro
    set +e
    "$P" --background --no-metal --deterministic --skip-intro-videos --skip-dialogues --input Source/Verify/Inputs/NewGameSave.txt \
        --quit-after-script 60 --quit-after-frames 4000 \
        --saves Build/Repro/MakeSave --game-folder "$game" > Build/Repro/MakeSave.txt 2>&1
    code=$?
    set -e
    rm -rf "$KEPT"
    Tools/CopySave.sh Build/Repro/MakeSave 1 "$KEPT" || { echo "ReproBattle: no save made (exit code $code; log: Build/Repro/MakeSave.txt)" >&2; exit 1; }
    echo "ReproBattle: saved in $KEPT"
fi

rm -rf Build/Repro/Saves
Tools/CopySave.sh "$KEPT" 1 Build/Repro/Saves
Tools/ShareUpscalerCache.sh Build/Repro/Saves "$@"
# An unattended run's script clicks at fixed places of the picture, also after a hero is selected or
# walks: the original's camera unless asked for (the first of two switches counts).
fixed=()
case " $* " in *" --background "*|*" --headless "*) fixed=(--no-walk-camera --no-select-camera) ;; esac
exec "$P" --skip-videos --saves Build/Repro/Saves --input "${INPUT:-Source/Verify/Inputs/Battle.txt}" "$@" ${fixed[@]+"${fixed[@]}"} --game-folder "$game"

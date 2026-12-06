#!/bin/bash
# Starts the game at the first battle, for quick repros: loads the battle repro save (slot 1,
# "battle") and walks into the battle (Source/Verify/Inputs/Battle.txt). Makes the save first if it
# doesn't exist yet, or with --new-save: a deterministic new game up to the save, in the
# background, with the cutscene skipped (Source/Verify/Inputs/BattleSave.txt, a few seconds).
#
# Usage (from anywhere): Source/Verify/Repro/ReproBattle.sh [--new-save] [game options]
#   e.g. Source/Verify/Repro/ReproBattle.sh --background --deterministic --quit-after-frames 1200 --save-screens Build/Repro/Screens
#   (--background: no window, focus or sound, for unattended repros while the user works on)
# Game options go to the program (main.rs). Input frames are deterministic-run frames; without
# --deterministic the game runs in real time in its window, where you can play on.
# INPUT=file: another input script that starts the same way (default Battle.txt; WideBattleStep.txt).
# Needs the built program (BuildGame.sh: Build/Game) and the game folder chosen in the launcher.
# The save is kept in Build/Repro/Battle (each checkout makes its own; never in Saves/, the player's); every
# run starts from a fresh copy in Build/Repro/Saves, so the kept save never changes.
set -euo pipefail

root="$(cd "$(dirname "$0")/../../.." && pwd)"
cd "$root"
game="$(Tools/GameFolder.sh)" || exit 1  # the game the player chose (the setting game-folder)
P=Build/Game
KEPT=Build/Repro/Battle/SaveGame
FILES="1.sav 1.sav.dat 1.bmp"
test -x "$P" || { echo "ReproBattle: $P missing: run Source/BuildGame.sh first" >&2; exit 1; }

new_save=no
if [ "${1:-}" = "--new-save" ]; then new_save=yes; shift; fi
missing=no
for f in $FILES; do test -f "$KEPT/$f" || missing=yes; done

if [ $new_save = yes ] || [ $missing = yes ]; then
    echo "ReproBattle: making the battle save (a deterministic new game in the background)"
    rm -rf Build/Repro/MakeSave
    mkdir -p Build/Repro
    set +e
    "$P" --background --no-metal --deterministic --skip-intro-videos --input Source/Verify/Inputs/BattleSave.txt --quit-after-frames 2560 \
        --saves Build/Repro/MakeSave --game-folder "$game" > Build/Repro/MakeSave.txt 2>&1
    code=$?
    set -e
    for f in $FILES; do
        test -f "Build/Repro/MakeSave/$f" || { echo "ReproBattle: no $f made (exit code $code; log: Build/Repro/MakeSave.txt)" >&2; exit 1; }
    done
    mkdir -p "$KEPT"
    for f in $FILES; do cp "Build/Repro/MakeSave/$f" "$KEPT/$f"; done
    echo "ReproBattle: saved in $KEPT"
fi

rm -rf Build/Repro/Saves
mkdir -p Build/Repro/Saves
for f in $FILES; do cp "$KEPT/$f" Build/Repro/Saves/; done
exec "$P" --skip-intro-videos --saves Build/Repro/Saves --input "${INPUT:-Source/Verify/Inputs/Battle.txt}" "$@" --game-folder "$game"

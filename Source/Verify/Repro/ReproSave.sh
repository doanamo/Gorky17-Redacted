#!/bin/bash
# Loads one of the user's saves and saves pictures of it, for comparing renderers: copies slot N
# from Saves to a folder of its own (the original is never touched), clicks "continue"
# (Continue.txt: loads the newest save, the only one there) and saves every frame from 200.
# Background, deterministic; output in Build/Repro/Save-<name>.txt, pictures in
# Build/Repro/Save-<name>/ (name: the slot and "metal" or "software").
# SAVE_INPUT=<file> plays another input script (it must click "continue" too), SAVE_EVERY=<n>
# saves every n-th frame (default 50).
# Usage: Source/Verify/Repro/ReproSave.sh <slot> [frames (default 400)] [more game options, e.g. --no-metal]
set -euo pipefail
root="$(cd "$(dirname "$0")/../../.." && pwd)"
cd "$root"
game="$(Tools/GameFolder.sh)" || exit 1  # the game the player chose (the setting game-folder)
slot="$1"; frames="${2:-400}"; shift; shift || true
kind=metal; for a in "$@"; do [ "$a" = --no-metal ] && kind=software; done
name="$slot-$kind"
rm -rf "Build/Repro/SaveSaves-$name" "Build/Repro/Save-$name"
mkdir -p "Build/Repro/SaveSaves-$name" "Build/Repro/Save-$name"
for f in "$slot.sav" "$slot.sav.dat" "$slot.bmp"; do cp "Saves/$f" "Build/Repro/SaveSaves-$name/"; done
set +e
Build/Game --background --deterministic --skip-intro-videos --saves "Build/Repro/SaveSaves-$name" \
    --input "${SAVE_INPUT:-Source/Verify/Inputs/Continue.txt}" --quit-after-frames "$frames" \
    --save-screens "Build/Repro/Save-$name" --screens-every "${SAVE_EVERY:-50}" --game-folder "$game" "$@" > "Build/Repro/Save-$name.txt" 2>&1
echo "exit code $?"
grep -E "fatal|panic" "Build/Repro/Save-$name.txt" | cut -c1-220 | head
ls "Build/Repro/Save-$name" | tail -3

#!/bin/bash
# The recorded lines restored to three cutscenes (restored_lines.rs): starts a new game in the
# scene's location, plays the scene (dialogues on by themselves) and prints the commands added to it
# and the lines shown, each with the length of its speech (2.0 s for one without). Expected: port-deska adds page 6, and page 7 while Ovitz falls and the picture fades,
# port-out-bt page 8 and a delay, lab-bt_again pages 20 and 21; none with --no-restored-dialogue-lines.
# Headless, deterministic, the three at the same time; output in Build/Repro/RestoredLines-SCENE.txt.
# Usage: Source/Verify/Repro/ReproRestoredLines.sh [more game options]
set -euo pipefail
root="$(cd "$(dirname "$0")/../../.." && pwd)"
cd "$root"
game="$(Tools/GameFolder.sh)" || exit 1  # the game the player chose (the setting game-folder)
# The plank's scene is started by using the plank, which opens the way over it (scriptlet alone:
# Ovitz stays beside it).
start() { if [ "$1" = port-deska ]; then echo "run end_of_bridge UseItem decha Sullivan"; else echo "scriptlet $1"; fi; }
scenes=("01_port port-deska" "01_port port-out bt" "05_laboratory lab-bt_again")
out() { echo "Build/Repro/RestoredLines-${1// /-}"; }  # a scene's output
for entry in "${scenes[@]}"; do
    location="${entry%% *}" scene="${entry#* }"
    file="$(out "$scene")"
    rm -rf "$file-saves"
    mkdir -p "$file-saves"
    { code=0
      Build/Game --headless --no-metal --deterministic --skip-videos --skip-dialogues \
          --level "$location" --repair-items "300;$(start "$scene")" --quit-after-frames 5000 --quit-after 50 \
          --saves "$file-saves" --game-folder "$game" "$@" > "$file.txt" 2>&1 || code=$?
      echo "exit code $code" >> "$file.txt"; } &
done
wait
for entry in "${scenes[@]}"; do
    scene="${entry#* }"
    echo "== $scene"
    grep -aE "fatal|panic|repair:|restored line:|dialogue skipped|^exit code" "$(out "$scene").txt" | cut -c1-160 || true
done

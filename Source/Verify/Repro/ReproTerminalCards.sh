#!/bin/bash
# Repro for the museum terminal's card while an enemy attacks it (attack_cards.rs). Starts the
# museum monitor battle (--level 03__museum_monitor) and ends the heroes' turns
# (BattleSqueaker.txt's End turn clicks) so the enemies come and attack. Prints the attack cards'
# trace lines with the frame each came in: the attacks at tile 10,9 are at the terminal, and each
# has 1 target (0 with a build that gives the terminal no card). Saves pictures every 25 frames
# from 2575 to 3300 in Build/Repro/TerminalShots: the first attack at the terminal starts at
# frame 2570 and its card ("150/150", the name, a green bar) shows from about 2700, the health
# lower once the hit lands. Background, deterministic; log in Build/Repro/TerminalCards.txt.
# Usage: Source/Verify/Repro/ReproTerminalCards.sh
set -euo pipefail
root="$(cd "$(dirname "$0")/../../.." && pwd)"
cd "$root"
game="$(Tools/GameFolder.sh)" || exit 1  # the game the player chose (the setting game-folder)
mkdir -p Build/Repro/TerminalSaves
rm -rf Build/Repro/TerminalShots
mkdir -p Build/Repro/TerminalShots
log=Build/Repro/TerminalCards.txt
set +e
Build/Game --background --no-metal --deterministic --skip-intro-videos --trace --saves Build/Repro/TerminalSaves \
    --level 03__museum_monitor --input Source/Verify/Inputs/BattleSqueaker.txt --quit-after-frames 3300 \
    --save-screens Build/Repro/TerminalShots --screens-every 25 --screens-from 2575 --game-folder "$game" > "$log" 2>&1
code=$?
set -e
echo "exit $code, fatal: $(grep -c 'fatal' "$log")"
awk '/^  frame [0-9]+:/{frame=$2} /^gorky17: attack cards: /{sub(/^gorky17: attack cards: /, ""); print "frame " frame " " $0}' "$log"

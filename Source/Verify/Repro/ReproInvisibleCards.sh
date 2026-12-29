#!/bin/bash
# Repro for the cards of an unseen Invisible (unit_cards.rs): in 05__lab_generatorentrance
# (--level) Sullivan aims at an Invisible on 7,8 and fires (BattleInvisible.txt), once with a
# pistol (a hit that takes health) and once with the Dart Gun (no damage). Prints the cards'
# trace lines with their frames. Expected, both runs: while aiming the preview (frame 1300) is
# left out ("left out unseen: 7,8"), and so is the target's card from the attack's start
# (1404). The pistol's hit makes it reappear (draw state 6) and its card shows from about frame
# 1482 ("left out unseen: none", 53/60 on the picture); the dart leaves it unseen, so it gets
# no card until the attack's cards end. Pictures every 25 frames from 1350 in
# Build/Repro/Invisible/<weapon>/Shots. Background, deterministic; logs in
# Build/Repro/Invisible/<weapon>/Run.txt.
# Usage: Source/Verify/Repro/ReproInvisibleCards.sh [more game options]
set -euo pipefail
root="$(cd "$(dirname "$0")/../../.." && pwd)"
cd "$root"
game="$(Tools/GameFolder.sh)" || exit 1  # the game the player chose (the setting game-folder)
run() {
    local name="$1" items="$2"; shift 2
    local d="Build/Repro/Invisible/$name"
    rm -rf "$d"
    mkdir -p "$d/Saves" "$d/Shots"
    set +e
    Build/Game --background --no-metal --deterministic --skip-intro-videos --skip-dialogues --trace --saves "$d/Saves" \
        --level 05__lab_generatorentrance --repair-items "$items" --input Source/Verify/Inputs/BattleInvisible.txt \
        --quit-after-frames 1800 --save-screens "$d/Shots" --screens-every 25 --screens-from 1350 \
        --game-folder "$game" "$@" --no-walk-camera --no-select-camera > "$d/Run.txt" 2>&1
    local code=$?
    set -e
    echo "$name: exit $code, fatal: $(grep -c 'fatal' "$d/Run.txt")"
    awk '/^  frame [0-9]+:/{frame=$2} /^gorky17: (unit cards|attack cards|attack preview): /{sub(/^gorky17: /, ""); print "  frame " frame " " $0}' "$d/Run.txt"
}
run Pistol "1000;equip cw_pistol.s Sullivan;ammo ca_pistolammo.s Sullivan 15" "$@"
run DartGun "1000;equip cw_dartgun.s Sullivan;ammo ca_darts.s Sullivan 5" "$@"

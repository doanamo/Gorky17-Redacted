#!/bin/bash
# Repro for a hero's death (party.rs: a hero deleted in the party hands her items to the leader).
# MacFadden's death cutscene (city-macfadden_death_B) ends in DELETEOBJECT("MacFadden"). Here:
# 02_serwers (--level: a new game), where the party meets her; at frame 1200 she is put in play
# and joins as the level's script does when the party finds her (EnableObject,
# HERO_EnableEnumerate), then is deleted as DELETEOBJECT does (--repair-items `enable`, `join`,
# `delete`); the location's tick then removes her. The items are listed before (1100) and after
# (1300). Background, deterministic, output in Build/Repro/MacFadden.txt; expected: "macfadden
# was deleted in the party: 4 items to sullivan, 9 ammo stacks added to theirs".
# Usage: Source/Verify/Repro/ReproMacFadden.sh [frames (default 1500)] [more game options]
set -euo pipefail
root="$(cd "$(dirname "$0")/../../.." && pwd)"
cd "$root"
game="$(Tools/GameFolder.sh)" || exit 1  # the game the player chose (the setting game-folder)
frames="${1:-1500}"; shift || true
mkdir -p Build/Repro/MacFaddenSaves
set +e
Build/Game --background --no-metal --deterministic --skip-intro-videos --saves Build/Repro/MacFaddenSaves \
    --level 02_serwers --quit-after-frames "$frames" \
    --repair-items "1200;enable MacFadden;join MacFadden;delete MacFadden" --dump-items 1100,1300 \
    --game-folder "$game" "$@" > Build/Repro/MacFadden.txt 2>&1
echo "exit code $?"
grep -E "fatal|left the party|was deleted|repair:|party \\[|heroes \\[" Build/Repro/MacFadden.txt | cut -c1-220

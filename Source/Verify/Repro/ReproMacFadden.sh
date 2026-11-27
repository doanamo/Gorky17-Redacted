#!/bin/bash
# Repro for MacFadden's death (party.rs): loads the user's quick save (Saves/SaveGame/31.*, copied:
# the original is never touched; the city, MacFadden in the party), starts her death cutscene
# city-macfadden_death_B at frame 400 (--repair-items "400;scriptlet ...", the shortcut past the
# walk and the battle; it ends in DELETEOBJECT("MacFadden")) and lists the items before (380), in the battle (5100) and
# after (9900). Runs in the background, deterministic, output in Build/Repro/MacFadden.txt,
# pictures in Build/Repro/MacFaddenScreens.
# Usage: Source/Verify/Repro/ReproMacFadden.sh [frames (default 10000)] [more game options]
set -euo pipefail
root="$(cd "$(dirname "$0")/../../.." && pwd)"
cd "$root"
frames="${1:-10000}"; shift || true
rm -rf Build/Repro/MacFaddenSaves Build/Repro/MacFaddenScreens
mkdir -p Build/Repro/MacFaddenSaves/SaveGame Build/Repro/MacFaddenScreens
cp Saves/SaveGame/31.sav Saves/SaveGame/31.sav.dat Saves/SaveGame/31.bmp Build/Repro/MacFaddenSaves/SaveGame/
set +e
Build/gorky17 --background --software --deterministic --skip-intro-videos --saves Build/Repro/MacFaddenSaves \
    --input Source/Verify/Inputs/MacFaddenDeath.txt --quit-after-frames "$frames" \
    --repair-items "400;scriptlet city-macfadden_death_A" --dump-items 380,5100,9900 --victory 3000 \
    --save-screens Build/Repro/MacFaddenScreens --screens-every 100 Game/gorky17.exe "$@" > Build/Repro/MacFadden.txt 2>&1
echo "exit code $?"
grep -E "fatal|left the party|was deleted|repair:|party \\[|heroes \\[" Build/Repro/MacFadden.txt | cut -c1-220

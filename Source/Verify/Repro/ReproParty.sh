#!/bin/bash
# Repro for party.rs: loads the playthrough save in Saves/SaveGame (slot 1, copied: the
# original is never touched) and walks south (PartyLeave.txt). Runs in the background (no
# window, focus or sound), deterministic, output in Build/Repro/Party.txt.
# Usage: Source/Verify/Repro/ReproParty.sh [frames (default 1500)] [more game options]
set -euo pipefail
root="$(cd "$(dirname "$0")/../../.." && pwd)"
cd "$root"
frames="${1:-1500}"; shift || true
rm -rf Build/Repro/PartySaves Build/Repro/PartyScreens
mkdir -p Build/Repro/PartySaves/SaveGame Build/Repro/PartyScreens
cp Saves/SaveGame/1.sav Saves/SaveGame/1.sav.dat Saves/SaveGame/1.bmp Build/Repro/PartySaves/SaveGame/
set +e
Build/gorky17 --background --software --deterministic --skip-intro-videos --saves Build/Repro/PartySaves \
    --input Source/Verify/Inputs/PartyLeave.txt --quit-after-frames "$frames" \
    --save-screens Build/Repro/PartyScreens --screens-every 100 Game/gorky17.exe "$@" > Build/Repro/Party.txt 2>&1
echo "exit code $?"
grep -E "fatal|left the party" Build/Repro/Party.txt | cut -c1-220

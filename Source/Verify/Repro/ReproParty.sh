#!/bin/bash
# Repro for party.rs (a hero who leaves hands his or her items to the leader): starts in 01_port
# (--level: a new game; Sullivan, Ovitz and Trantigne), and at frame 1200 Ovitz leaves the party
# as the script command SETHERO("Ovitz", 0) makes a hero leave (--repair-items `leave`). The
# items are listed before (1100) and after (1300). Background, deterministic, output in
# Build/Repro/Party.txt; expected: "ovitz left the party: 10 items to sullivan, 9 ammo stacks
# added to theirs".
# Usage: Source/Verify/Repro/ReproParty.sh [frames (default 1500)] [more game options]
set -euo pipefail
root="$(cd "$(dirname "$0")/../../.." && pwd)"
cd "$root"
game="$(Tools/GameFolder.sh)" || exit 1  # the game the player chose (the setting game-folder)
frames="${1:-1500}"; shift || true
mkdir -p Build/Repro/PartySaves
set +e
Build/Game --background --no-metal --deterministic --skip-intro-videos --saves Build/Repro/PartySaves \
    --level 01_port --quit-after-frames "$frames" --repair-items "1200;leave Ovitz" --dump-items 1100,1300 \
    --game-folder "$game" "$@" > Build/Repro/Party.txt 2>&1
echo "exit code $?"
grep -E "fatal|left the party|repair:|party \\[" Build/Repro/Party.txt | cut -c1-220

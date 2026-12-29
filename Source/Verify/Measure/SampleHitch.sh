#!/bin/bash
# Samples (macOS `sample`) the game thread through the first shot of a battle (BattleFire.txt: the
# fire click is at frame 1340) to find what a one-frame hitch spends its time on.
# Usage: Source/Verify/Measure/SampleHitch.sh [game options]   (e.g. --repair-items "1000;equip cw_x.s Sullivan")
# Logs: Build/Logs/Hitch/Sample-game.txt (the game's), Sample.txt (the sample).
set -euo pipefail
cd "$(dirname "$0")/../../.."
mkdir -p Build/Logs/Hitch
INPUT=Source/Verify/Inputs/BattleFire.txt Source/Verify/Repro/ReproBattle.sh --background --full-picture --deterministic --quit-after-frames 1800 --log-frame-timing "$@" > Build/Logs/Hitch/Sample-game.txt 2>&1 &
pid=$!
until [ "$(grep -ac 'bridge: timing' Build/Logs/Hitch/Sample-game.txt)" -ge "${START:-1325}" ]; do sleep 0.02; done
sample $pid 2 1 -file Build/Logs/Hitch/Sample.txt > /dev/null 2>&1 || true
wait $pid || true

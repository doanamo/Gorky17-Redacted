#!/bin/bash
# What a cinematic costs and how long the game's thread waits for its pictures (ffmpeg.rs,
# `Video`: a worker decodes and denoises them ahead). A new game (NewGame.txt) in real time plays
# the opening cutscene (introkon.asf) for 40 s (--skip-videos-after), then the run ends.
# From 10 s to 30 s in: the process's CPU time (all threads, also those that have ended) as % of
# one core, the GPU's utilisation (system-wide), and a 6 s CPU sample. --log-video-waits logs the
# waits when the video closes. Background (60 frames a second by the timer, no window), fresh
# saves folder; log in Build/Logs/Profile/Video-NAME.txt, sample in Video-NAME-sample.txt.
#
# Usage: Source/Verify/Measure/ProfileVideo.sh NAME [game options]   e.g. ProfileVideo.sh off --video-nlmeans 0
set -euo pipefail
root="$(cd "$(dirname "$0")/../../.." && pwd)"
cd "$root"
game="$(Tools/GameFolder.sh)" || exit 1  # the game the player chose (the setting game-folder)
name=$1; shift
L=Build/Logs/Profile
mkdir -p "$L"
if pgrep -f "Build/Game .*--saves Build/Repro/ProfileVideoSaves" > /dev/null; then
    echo "ProfileVideo: a profile game is already running; stop it first" >&2; exit 1
fi
rm -rf Build/Repro/ProfileVideoSaves
mkdir -p Build/Repro/ProfileVideoSaves
Build/Game --background --full-picture --skip-intro-videos --saves Build/Repro/ProfileVideoSaves \
    --input Source/Verify/Inputs/NewGame.txt --skip-videos-after 40 --quit-after 55 --log-video-waits \
    "$@" --game-folder "$game" > "$L/Video-$name.txt" 2>&1 &
game=$!
trap 'kill $game 2> /dev/null || true' EXIT
sleep 10
# The process's CPU seconds (ps: [[h:]m:]s.cc).
cpu() { ps -o time= -p $game | awk -F: '{ s = 0; for (i = 1; i <= NF; i++) s = s * 60 + $i; print s }'; }
gpu() { ioreg -r -c IOAccelerator -d 1 | grep -o '"Device Utilization %"=[0-9]*' | head -1 | cut -d= -f2; }
before=$(cpu)
sample $game 6 1 -file "$L/Video-$name-sample.txt" > /dev/null 2>&1 &
g=0
for i in $(seq 20); do sleep 1; g=$((g + $(gpu))); done
after=$(cpu)
set +e
wait $game
status=$?
set -e
trap - EXIT
echo "ProfileVideo $name: exit $status (4: --quit-after, normal)"
awk -v b="$before" -v a="$after" 'BEGIN { printf "  CPU: %.0f%% of one core\n", (a - b) / 20 * 100 }'
echo "  GPU: device utilisation $((g / 20))% (mean of 20 readings)"
grep -E "video \"|pictures shown|warning" "$L/Video-$name.txt" || true

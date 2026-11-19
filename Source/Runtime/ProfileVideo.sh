#!/bin/bash
# How long the game's thread waits for video pictures (ffmpeg.rs, `Video`: a worker decodes and
# denoises them ahead). A new game (NewGame.txt) in real time plays the opening cutscene
# (introkon.asf) for 40 s (--skip-videos-after), then the run ends; --log-video-waits logs the
# waits when the video closes. Background (60 frames a second by the timer, no window), fresh
# saves folder; log in Build/Logs/Profile/Video-NAME.txt.
#
# Usage: Source/Runtime/ProfileVideo.sh NAME [game options]   e.g. ProfileVideo.sh off --video-nlmeans 0
set -euo pipefail
root="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$root"
name=$1; shift
L=Build/Logs/Profile
mkdir -p "$L"
rm -rf Build/Repro/ProfileVideoSaves
mkdir -p Build/Repro/ProfileVideoSaves
set +e
Build/gorky17 --background --skip-intro-videos --saves Build/Repro/ProfileVideoSaves \
    --input Source/Runtime/NewGame.txt --skip-videos-after 40 --quit-after 55 --log-video-waits \
    "$@" Game/gorky17.exe > "$L/Video-$name.txt" 2>&1
status=$?
set -e
echo "ProfileVideo $name: exit $status (4: --quit-after, normal)"
grep -E "video \"|pictures shown|warning" "$L/Video-$name.txt" || true

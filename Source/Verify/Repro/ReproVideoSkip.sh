#!/bin/bash
# Which input skips a video (video_skip.rs), in five background runs:
#   startup   the start-up videos played (no --skip-intro-videos): one letter during topware skips
#             it and all the rest, straight to the main menu: one skip line, only topware opened
#             (VideoSkipStartup.txt)
#   click     the same with one left click (VideoSkipClick.txt)
#   original  --original-video-skip, the game's rules, with a letter, a click and Space, one per
#             video (VideoSkipOriginal.txt): no skip lines (our wrapper is off); the letter and the
#             click skip nothing, Space skips the intro (the last one)
#   space     a new game: Space during its cutscene does not skip it (VideoSkipInGame.txt)
#   escape    a new game: Escape skips the cutscene (VideoSkipEscape.txt)
# Prints each run's video lines; logs in Build/Repro/VideoSkip/. Needs Build/gorky17 (BuildGame.sh).
set -euo pipefail
root="$(cd "$(dirname "$0")/../../.." && pwd)"
cd "$root"
out=Build/Repro/VideoSkip
rm -rf "$out"
mkdir -p "$out"
run() {
    local name=$1 input=$2 frames=$3
    shift 3
    mkdir -p "$out/$name.saves"
    set +e
    Build/gorky17 --background --software --deterministic --saves "$out/$name.saves" \
        --input "Source/Verify/Inputs/$input" --quit-after-frames "$frames" "$@" Game/gorky17.exe \
        > "$out/$name.txt" 2>&1
    local status=$?
    set -e
    echo "== $name (exit $status; 4: --quit-after-frames, normal)"
    grep -E '^gorky17: (video "|video skipped)' "$out/$name.txt" | sed 's/^gorky17: /   /' || true
}
run startup VideoSkipStartup.txt 40
run click VideoSkipClick.txt 40
run original VideoSkipOriginal.txt 40 --original-video-skip
run space VideoSkipInGame.txt 260 --skip-intro-videos --skip-videos-after 3
run escape VideoSkipEscape.txt 260 --skip-intro-videos --skip-videos-after 3

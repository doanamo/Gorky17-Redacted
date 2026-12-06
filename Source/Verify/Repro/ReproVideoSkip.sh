#!/bin/bash
# Which input skips a video (video_skip.rs), in five background runs:
#   startup   the start-up videos played (no --skip-intro-videos): one letter during topware skips
#             it and all the rest, straight to the main menu: one skip line, only topware opened
#             (VideoSkipStartup.txt)
#   click     the same with one left click (VideoSkipClick.txt)
#   original  --no-easy-video-skip, the game's rules, with a letter, a click and Space, one per
#             video (VideoSkipOriginal.txt): no skip lines (our wrapper is off); the letter and the
#             click skip nothing, Space skips the intro (the last one)
#   space     a new game: Space during its cutscene does not skip it (VideoSkipInGame.txt)
#   escape    a new game: Escape skips the cutscene (VideoSkipEscape.txt)
# Prints each run's video lines; logs in Build/Repro/VideoSkip/. Needs Build/Game (BuildGame.sh).
set -euo pipefail
root="$(cd "$(dirname "$0")/../../.." && pwd)"
cd "$root"
game="$(Tools/GameFolder.sh)" || exit 1  # the game the player chose (the setting game-folder)
out=Build/Repro/VideoSkip
rm -rf "$out"
mkdir -p "$out"
run() {
    local name=$1 input=$2 frames=$3
    shift 3
    mkdir -p "$out/$name.saves"
    set +e
    Build/Game --background --no-metal --deterministic --saves "$out/$name.saves" \
        --input "Source/Verify/Inputs/$input" --quit-after-frames "$frames" "$@" --game-folder "$game" \
        > "$out/$name.txt" 2>&1
    local status=$?
    set -e
    echo "== $name (exit $status; 4: --quit-after-frames, normal)"
    grep -E '^gorky17: (video "|video skipped)' "$out/$name.txt" | sed 's/^gorky17: /   /' || true
}
run startup VideoSkipStartup.txt 40
run click VideoSkipClick.txt 40
run original VideoSkipOriginal.txt 40 --no-easy-video-skip
run space VideoSkipInGame.txt 260 --skip-intro-videos --skip-videos-after 3
run escape VideoSkipEscape.txt 260 --skip-intro-videos --skip-videos-after 3

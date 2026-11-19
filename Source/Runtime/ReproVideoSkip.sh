#!/bin/bash
# Which input skips a video (video_skip.rs), in four background runs:
#   startup   the start-up videos played (no --skip-intro-videos): a letter, a mouse button and
#             Space each skip one of topware, logo and intro (VideoSkipStartup.txt)
#   original  the same input with --original-video-skip: the game's rules (no skip lines: our
#             wrapper is off; a letter or a click skips nothing, Space would skip all the rest)
#   space     a new game: Space during its cutscene does not skip it (VideoSkipInGame.txt)
#   escape    a new game: Escape skips the cutscene (VideoSkipEscape.txt)
# Prints each run's video lines; logs in Build/Repro/VideoSkip/. Needs Build/gorky17 (BuildGame.sh).
set -euo pipefail
root="$(cd "$(dirname "$0")/../.." && pwd)"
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
        --input "Source/Runtime/$input" --quit-after-frames "$frames" "$@" Game/gorky17.exe \
        > "$out/$name.txt" 2>&1
    local status=$?
    set -e
    echo "== $name (exit $status; 4: --quit-after-frames, normal)"
    grep -E '^gorky17: (video "|video skipped)' "$out/$name.txt" | sed 's/^gorky17: /   /' || true
}
run startup VideoSkipStartup.txt 40
run original VideoSkipStartup.txt 40 --original-video-skip
run space VideoSkipInGame.txt 260 --skip-intro-videos --skip-videos-after 3
run escape VideoSkipEscape.txt 260 --skip-intro-videos --skip-videos-after 3

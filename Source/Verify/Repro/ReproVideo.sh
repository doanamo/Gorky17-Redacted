#!/bin/bash
# Repro for the video layer (display.rs, `VideoPicture`): a new game (NewGame.txt) plays the
# opening cutscene (introkon.asf, line-doubled, with its caption), with --save-screens: the game's
# screens (screen_N.bmp, as the game drew them) and, for each one with a video layer, the
# window's picture at display.rs's VIDEO_WINDOW size (window_N.bmp: MetalFX, the caption).
# Background, deterministic, fresh saves folder; log in Build/Repro/Video.txt (with --trace's
# "video layer on/off" lines only), pictures in Build/Repro/VideoScreens (every 400th screen, or
# every $SCREENS_EVERY).
# Usage: Source/Verify/Repro/ReproVideo.sh [more game options, e.g. --no-enhanced-videos]
set -euo pipefail
root="$(cd "$(dirname "$0")/../../.." && pwd)"
cd "$root"
game="$(Tools/GameFolder.sh)" || exit 1  # the game the player chose (the setting game-folder)
rm -rf Build/Repro/VideoSaves Build/Repro/VideoScreens
mkdir -p Build/Repro/VideoSaves Build/Repro/VideoScreens
set +e
Build/Game --background --no-metal --deterministic --skip-intro-videos --saves Build/Repro/VideoSaves \
    --input Source/Verify/Inputs/NewGame.txt --quit-after-frames 260 --trace \
    --save-screens Build/Repro/VideoScreens --screens-every "${SCREENS_EVERY:-400}" "$@" --game-folder "$game" 2>&1 \
    | grep -E "^gorky17:|video layer" > Build/Repro/Video.txt
status=${PIPESTATUS[0]}
set -e
grep -E "video layer|video \"|warning" Build/Repro/Video.txt || true
echo "ReproVideo: exit $status (4: --quit-after-frames, normal); $(ls Build/Repro/VideoScreens | grep -c '^screen_') screens, $(ls Build/Repro/VideoScreens | grep -c '^window_') window pictures in Build/Repro/VideoScreens"

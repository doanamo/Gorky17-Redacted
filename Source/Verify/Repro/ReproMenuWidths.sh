#!/bin/bash
# Repro for wide_menu.rs: the main menu at several widths (default 640 700 764 768 854 960), the
# mouse at the frame's centre on "options" (x = width / 2, y 300; no save, so no "continue"), so
# the lens flare marks where the items must be centred; then "load" (y 250) clicked for the load
# menu. Background, deterministic, Metal (RENDERER=--no-metal for the other); saved pictures in
# Build/Repro/MenuWidths/<width>/ (frame 200: the menu, 400: the load menu), logs beside them.
# Usage: Source/Verify/Repro/ReproMenuWidths.sh [width ...]
set -uo pipefail
root="$(cd "$(dirname "$0")/../../.." && pwd)"
cd "$root"
game="$(Tools/GameFolder.sh)" || exit 1  # the game the player chose (the setting game-folder)
widths=("$@"); [ ${#widths[@]} -eq 0 ] && widths=(640 700 764 768 854 960)
for w in "${widths[@]}"; do
    d="Build/Repro/MenuWidths/$w"
    rm -rf "$d"; mkdir -p "$d/Saves"
    x=$((w / 2))
    printf '%s\n' "100 move $x 300" "250 move $x 250" "300 click left" "380 move $x 300" > "$d/Input.txt"
    Build/Game --background ${RENDERER:---metal} --deterministic --skip-intro-videos --saves "$d/Saves" \
        --input "$d/Input.txt" --quit-after-frames 401 --widescreen-width "$w" \
        --save-screens "$d" --screens-every 200 --game-folder "$game" > "$d/Log.txt" 2>&1
    echo "width $w: exit code $? $(grep -cE 'fatal|panic' "$d/Log.txt") errors"
done

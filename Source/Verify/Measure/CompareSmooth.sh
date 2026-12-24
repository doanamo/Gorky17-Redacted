#!/bin/bash
# Compares settings of the smooth models side by side (Runtime/Models.md, "Smooth models"): for each
# NAME=OPTIONS, a frame of two scenes at --metal-scale 6, cropped
# and joined left to right in the order given:
#   soldier: a NATO soldier in the laboratory's cutscene (frame 2000; the user's quick save,
#            LabWalkUp.txt; SOLDIER_SAVES, default Build/Logs/Nato/Saves: a folder with the
#            quick save, 31; skipped when missing),
#   hero:    Sullivan in the battle repro (frame 1499; ReproBattle.sh),
#   feet:    Trantigne in the same frame, his feet and helmet.
# Usage: Source/Verify/Measure/CompareSmooth.sh NAME=OPTIONS ...   e.g. off=--no-smooth-models "fill0=--smooth-fill 0"
# Output: Build/Logs/CompareSmooth/soldier.png, hero.png and feet.png (and each crop as NAME_scene.bmp).
set -euo pipefail

root="$(cd "$(dirname "$0")/../../.." && pwd)"
cd "$root"
game="$(Tools/GameFolder.sh)" || exit 1  # the game the player chose (the setting game-folder)
OUT=Build/Logs/CompareSmooth
SAVES=${SOLDIER_SAVES:-Build/Logs/Nato/Saves}
mkdir -p "$OUT"
soldiers=()
heroes=()
feet=()
for pair in "$@"; do
    name=${pair%%=*}
    # shellcheck disable=SC2206
    opts=(${pair#*=})
    if compgen -G "$SAVES/31.sav" > /dev/null || compgen -G "$SAVES/31 - *.sav" > /dev/null; then
        mkdir -p "$OUT/$name-soldier"
        Build/Game --background --deterministic --skip-intro-videos --skip-videos-after 3 --saves "$SAVES" \
            --input Source/Verify/Inputs/LabWalkUp.txt --quit-after-frames 2000 --metal-scale 6 \
            --save-screens "$OUT/$name-soldier" --screens-every 2000 ${opts[@]+"${opts[@]}"} --game-folder "$game" > "$OUT/$name-soldier.txt" 2>&1 || true
        sips -c 260 600 --cropOffset 520 1260 "$OUT/$name-soldier/frame_002000_full.bmp" -s format bmp --out "$OUT/${name}_soldier.bmp" > /dev/null
        soldiers+=("$OUT/${name}_soldier.bmp")
    fi
    mkdir -p "$OUT/$name-hero"
    Source/Verify/Repro/ReproBattle.sh --background --deterministic --skip-videos-after 3 --quit-after-frames 1500 --metal-scale 6 \
        --save-screens "$OUT/$name-hero" --screens-every 1499 ${opts[@]+"${opts[@]}"} > "$OUT/$name-hero.txt" 2>&1 || true
    sips -c 560 420 --cropOffset 1560 1360 "$OUT/$name-hero/frame_001499_full.bmp" -s format bmp --out "$OUT/${name}_hero.bmp" > /dev/null
    heroes+=("$OUT/${name}_hero.bmp")
    sips -c 600 400 --cropOffset 210 1860 "$OUT/$name-hero/frame_001499_full.bmp" -s format bmp --out "$OUT/${name}_feet.bmp" > /dev/null
    feet+=("$OUT/${name}_feet.bmp")
    echo "$name: done"
done
for scene in soldier hero feet; do
    case $scene in
        soldier) list=("${soldiers[@]+"${soldiers[@]}"}") ;;
        hero) list=("${heroes[@]}") ;;
        feet) list=("${feet[@]}") ;;
    esac
    [ ${#list[@]} -gt 0 ] || continue
    python3 -I Tools/Analysis/Scripts/JoinBmp.py "$OUT/$scene.bmp" "${list[@]}"
    sips -s format png "$OUT/$scene.bmp" --out "$OUT/$scene.png" > /dev/null
    echo "$OUT/$scene.png"
done

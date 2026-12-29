#!/bin/bash
# The battle summary's pictures of the enemies (render/enemy_pictures.rs), without fighting: starts
# battles that have every kind between them (--level), in the background, two at a time, long
# enough for each kind to stand idle, and saves each picture as it is made (--dump-enemy-pictures).
#
# Usage (from anywhere): Source/Verify/Measure/EnemyPictures.sh [BATTLE...]   (default: all kinds)
# Output: Build/Repro/EnemyPictures/<kind>.bmp and, with ffmpeg installed, Sheet.png (kinds in the
# order printed); the time each took; logs in Build/Logs/EnemyPictures/. About a minute for all.
set -euo pipefail
cd "$(dirname "$0")/../../.."
GAME="$(Tools/GameFolder.sh)" || exit 1  # the game the player chose (the setting game-folder)
OUT=Build/Repro/EnemyPictures
LOGS=Build/Logs/EnemyPictures
test -x Build/Game || { echo "EnemyPictures: Build/Game missing: run Source/Build.sh first" >&2; exit 1; }
[ $# -gt 0 ] || set -- 01__port_bulldozer2 01__port_citadel 01__port_courtyard 01__port_park 01__port_silos 01__port_store \
    "03__museum_medusa'sdeath" 03__museum_guard 03__museum_fatman 03__museum_monitor 03__museum_monuments 03__museum_stinger \
    04__city_backofvideoshop 04__city_crossing 04__city_hotelentrance 04__city_mfd 04__city_passing \
    04__city_trapatthetruck 04__elevator_messiah 05__lab_incubus 05__lab_lamare 05__lab_rightlowercorner 05__lab_thelastbattle
mkdir -p "$OUT" "$LOGS"
rm -f Build/Repro/EnemyPictures/*.bmp Build/Logs/EnemyPictures/*.txt

battle() {
    # The boss battles open with a dialogue: their enemies stand idle later.
    local frames=420
    case "$1" in 03__museum_guard|03__museum_fatman) frames=1500 ;; esac
    mkdir -p "$OUT/Saves/$1"
    Build/Game --background --full-picture --deterministic --skip-videos --skip-dialogues --level "$1" --quit-after-frames $frames \
        --dump-enemy-pictures "$OUT" --saves "$OUT/Saves/$1" --game-folder "$GAME" > "$LOGS/$1.txt" 2>&1 || true
    grep -q 'enemy picture' "$LOGS/$1.txt" || echo "EnemyPictures: none in $1"
}
export -f battle
export GAME OUT LOGS
printf '%s\0' "$@" | xargs -0 -P 2 -I{} bash -c 'battle "$1"' _ {}

cat "$LOGS"/*.txt | grep -E 'no picture of enemy|panicked' || true
cat "$LOGS"/*.txt | sed -nE 's/.*enemy picture: kind ([0-9]+) drawn in ([0-9.]+) ms/\2/p' | sort -n |
    awk '{ t[NR] = $1 } END { if (NR) printf "RESULT made=%d median=%s ms slowest=%s ms\n", NR, t[int((NR + 1) / 2)], t[NR] }'
cd "$OUT"
ls -- *.bmp | sed 's/\.bmp//' | tr '\n' ' '; echo
if command -v ffmpeg > /dev/null; then
    ffmpeg -loglevel error -y -pattern_type glob -i '*.bmp' -vf "scale=276:-1:flags=area,tile=8x5" -frames:v 1 Sheet.png
fi

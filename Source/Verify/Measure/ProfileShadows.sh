#!/bin/bash
# Measures what the shadow maps cost a frame, and where it goes. Plays the battle repro
# (ReproBattle.sh, Battle.txt) deterministically in the background, as ProfileRender.sh does:
# each setting runs to frame A and to frame B, and (time B − time A) / (B − A) is one battle
# frame's cost without start-up and loading. Settings, at each scale:
#   off      --no-real-shadows (the game's own shadows)
#   on       the shadow maps (the default)
#   noshade  the shadow maps, the shadow pass returning at once (--shadow-debug 3): all the
#            work but the pass's shading of the frame's pixels
# Then one run with --profile-shadows: the stages' times per frame (render/shadows/map.rs, `Profile`;
# its GPU passes are waited for, so the run itself is slower).
#
# Usage: Source/Verify/Measure/ProfileShadows.sh [scales...]   (default: 2 4.72; 4.72 is a
#   3021-pixel-wide frame, the user's window)
# Output: a table per scale and the profile's last line; logs in Build/Logs/ProfileShadows/.
set -euo pipefail

root="$(cd "$(dirname "$0")/../../.." && pwd)"
cd "$root"
A=${PROFILE_FROM:-1200}
B=${PROFILE_TO:-2400}
LOGS=Build/Logs/ProfileShadows
mkdir -p "$LOGS"
scales=("$@")
[ ${#scales[@]} -gt 0 ] || scales=(2 4.72)

run() { # name frames options... → seconds
    local name=$1 frames=$2; shift 2
    local start end
    start=$(python3 -I -c 'import time; print(time.time())')
    Source/Verify/Repro/ReproBattle.sh --background --full-picture --deterministic --skip-videos-after 3 \
        --quit-after-frames "$frames" "$@" > "$LOGS/$name-$frames.txt" 2>&1 || true
    end=$(python3 -I -c 'import time; print(time.time())')
    python3 -I -c "print(f'{$end - $start:.3f}')"
}

for scale in "${scales[@]}"; do
    echo "scale $scale"
    printf '  %-8s %8s %8s %10s\n' setting "to $A" "to $B" "ms/frame"
    for setting in off on noshade; do
        case $setting in
            off) opts=(--no-real-shadows) ;;
            on) opts=() ;;
            noshade) opts=(--shadow-debug 3) ;;
        esac
        name="$scale-$setting"
        ta=$(run "$name" "$A" --metal-scale "$scale" "${opts[@]+"${opts[@]}"}")
        tb=$(run "$name" "$B" --metal-scale "$scale" "${opts[@]+"${opts[@]}"}")
        ms=$(python3 -I -c "print(f'{($tb - $ta) * 1000 / ($B - $A):.2f}')")
        printf '  %-8s %8s %8s %10s\n' "$setting" "$ta" "$tb" "$ms"
    done
    run "$scale-profile" "$B" --metal-scale "$scale" --profile-shadows > /dev/null
    grep 'shadow profile' "$LOGS/$scale-profile-$B.txt" | tail -1 | sed 's/^gorky17: /  /'
done

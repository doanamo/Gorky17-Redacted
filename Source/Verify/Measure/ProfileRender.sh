#!/bin/bash
# Measures what a frame costs at different Direct3D resolutions and multisampling levels.
# Plays the battle repro (ReproBattle.sh, Battle.txt) deterministically in the background:
# the virtual clock never waits, so the wall time of a run is the work alone (game code,
# runtime, GPU). Each setting runs twice, to frame A and to frame B; (time B − time A) / (B − A)
# is the cost of one frame in the battle, without start-up and loading.
#
# Usage: Source/Verify/Measure/ProfileRender.sh [settings...]
#   a setting is "SCALE:MSAA" or "SCALE:MSAA:FILTER" (e.g. 3.5:4:sharp; filter metalfx,
#   sharp or smooth, default metalfx) or "SCALE:MSAA:FILTER:SHADOW" (the shadow texture's
#   side, --shadow-texture: 256, 512 or 1024), or "software"; default: a sweep.
# PROFILE_OPTIONS="...": more game options for every setting (e.g. "--no-smooth-models").
# PROFILE_SAMPLE=1: also a 10 s CPU sample (macOS `sample`) of each setting's longer run,
# in Build/Logs/Profile/<setting>-sample.txt.
# Output: one line per setting; logs in Build/Logs/Profile/.
set -euo pipefail

root="$(cd "$(dirname "$0")/../../.." && pwd)"
cd "$root"
A=${PROFILE_FROM:-1200}
B=${PROFILE_TO:-2400}
LOGS=Build/Logs/Profile
mkdir -p "$LOGS"
settings=("$@")
[ ${#settings[@]} -gt 0 ] || settings=(software 1:1 1:4 2:4 3.5:1 3.5:4 3.5:8 4:4 6:4)

run() { # name frames options... → seconds
    local name=$1 frames=$2; shift 2
    local start end
    start=$(python3 -I -c 'import time; print(time.time())')
    Source/Verify/Repro/ReproBattle.sh --background --full-picture --deterministic --skip-videos-after 3 \
        --quit-after-frames "$frames" "$@" > "$LOGS/$name-$frames.txt" 2>&1 &
    local pid=$!
    if [ "${PROFILE_SAMPLE:-}" = 1 ] && [ "$frames" = "$B" ]; then
        # Into the battle part of the run, then 10 s of samples (1 ms apart).
        sleep "$(python3 -I -c "print($ta * 1.05)")"
        sample "$pid" 10 1 -file "$LOGS/$name-sample.txt" > /dev/null 2>&1 || true
    fi
    wait "$pid" || true
    end=$(python3 -I -c 'import time; print(time.time())')
    python3 -I -c "print(f'{$end - $start:.3f}')"
}

printf '%-10s %8s %8s %10s\n' setting "to $A" "to $B" "ms/frame"
for s in "${settings[@]}"; do
    if [ "$s" = software ]; then
        opts=(--no-metal)
    else
        IFS=: read -r scale msaa filter shadow <<< "$s"
        opts=(--metal-scale "$scale" --no-smaa --msaa "$msaa" --filter "${filter:-metalfx}")
        [ -z "${shadow:-}" ] || opts+=(--shadow-texture "$shadow")
    fi
    # shellcheck disable=SC2206
    [ -z "${PROFILE_OPTIONS:-}" ] || opts+=(${PROFILE_OPTIONS})
    name=${s//:/x}
    ta=0
    ta=$(run "$name" "$A" "${opts[@]}")
    tb=$(run "$name" "$B" "${opts[@]}")
    ms=$(python3 -I -c "print(f'{($tb - $ta) * 1000 / ($B - $A):.2f}')")
    printf '%-10s %8s %8s %10s\n' "$s" "$ta" "$tb" "$ms"
done

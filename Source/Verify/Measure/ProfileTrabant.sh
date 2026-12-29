#!/bin/bash
# Profiles the Trabant battle (--level 01__port_trabant, TrabantFacing.txt: a top-down battle
# with the facing arrows), deterministic and in the background, so the wall time is the work.
#
# Usage: Source/Verify/Measure/ProfileTrabant.sh bridge NAME [game options]
#          per-frame timing of the Direct3D bridge (--log-frame-timing): medians over the last 300 of
#          2000 frames: frame time, the CPU's wait for the GPU, the GPU's busy time and span.
#          Log in Build/Logs/Profile/Trab-NAME.txt.
#        Source/Verify/Measure/ProfileTrabant.sh sample [game options]
#          a 10 s CPU sample (macOS `sample`) of the game thread from about 14 s in;
#          Build/Logs/Profile/Trab-sample.txt (the game's own log Trab-sampled.txt) and the
#          summary Trab-summary.txt (SummarizeSample.py). Pass --profile-shadows for the shadow
#          stages (it waits for the GPU at each, so the sample then shows waits that a normal
#          run doesn't have).
# Settings sweep for Docs/Performance.md, "Cost of the options": run `bridge` with no options, --no-smooth-models,
# --no-real-shadows, both, --no-smaa, --no-smaa --msaa 1 and --filter sharp. All at 3.5x (--metal-scale 3.5), or at the
# scale in the environment variable TRAB_SCALE (e.g. TRAB_SCALE=4.5 for a 4K-high picture).
# TRAB_LEVEL=NAME measures another location or battle instead, standing still (no input script):
# for an option that only some locations have (TRAB_LEVEL=01_port_castle for the floating dust).
set -euo pipefail
root="$(cd "$(dirname "$0")/../../.." && pwd)"
cd "$root"
game="$(Tools/GameFolder.sh)" || exit 1  # the game the player chose (the setting game-folder)
L=Build/Logs/Profile
mkdir -p "$L" Build/Repro
mode=${1:?mode: bridge or sample}; shift
run() { # logfile frames options...
    local log=$1 frames=$2; shift 2
    rm -rf Build/Repro/TrabantSaves; mkdir -p Build/Repro/TrabantSaves
    local place=(--level 01__port_trabant --input Source/Verify/Inputs/TrabantFacing.txt)
    [ -n "${TRAB_LEVEL:-}" ] && place=(--level "$TRAB_LEVEL" --skip-dialogues)
    Build/Game --background --full-picture --deterministic --skip-intro-videos --saves Build/Repro/TrabantSaves \
        "${place[@]}" --metal-scale "${TRAB_SCALE:-3.5}" \
        --quit-after-frames "$frames" "$@" --game-folder "$game" > "$log" 2>&1
}
case $mode in
bridge)
    name=${1:?NAME}; shift
    run "$L/Trab-$name.txt" 2000 --log-frame-timing "$@" || true
    python3 -I - "$L/Trab-$name.txt" "$name" <<'PY'
import re, sys, statistics as st
lines = [l for l in open(sys.argv[1]) if l.startswith("bridge: timing")][-300:]
rows = [[float(x) for x in re.findall(r"([\d.]+) ms", l.split("(")[0])] for l in lines]
if not rows:
    sys.exit("no bridge timing lines")
buffers = {}
for l in lines:
    m = re.search(r"span [\d.]+ ms \((.*?)\); window", l)
    for e in (m.group(1).split(", ") if m and m.group(1) else []):
        name, _, ms = e.rpartition(" ")
        buffers.setdefault(name, []).append(float(ms))
m = lambda i: st.median(r[i] for r in rows)
print(f"{sys.argv[2]:14s} frame {m(0):6.2f}  cpu-wait {m(1):5.2f}  gpu-busy {m(2):5.2f}  span {m(3):5.2f}")
print("  buffers  " + "  ".join(f"{n} {st.median(v):.2f}" for n, v in buffers.items()))
PY
    ;;
sample)
    run "$L/Trab-sampled.txt" 20000 "$@" &
    pid=$!
    sleep 14
    game=$(pgrep -f "Build/Game .*--saves Build/Repro/TrabantSaves" | tail -1)
    [ -n "$game" ] || { echo "ProfileTrabant: the game is not running" >&2; exit 1; }
    sample "$game" 10 1 -file "$L/Trab-sample.txt" > /dev/null 2>&1 || true
    wait "$pid" || true
    python3 -I Tools/Analysis/Scripts/SummarizeSample.py "$L/Trab-sample.txt" game 28 > "$L/Trab-summary.txt"
    head -1 "$L/Trab-summary.txt"
    ;;
*) echo "ProfileTrabant: unknown mode $mode" >&2; exit 2 ;;
esac

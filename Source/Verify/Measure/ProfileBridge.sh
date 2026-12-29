#!/bin/bash
# Per-frame timing of the Direct3D-on-Metal bridge in the battle repro (--log-frame-timing): the
# wall time between Flips, the CPU's wait for the GPU, the GPU's busy time. Medians and means
# over the last 300 frames.
# Usage: Source/Verify/Measure/ProfileBridge.sh [game options], e.g. --metal-scale 1 --no-smaa
# Log in Build/Logs/Profile/Bridge.txt.
set -euo pipefail
root="$(cd "$(dirname "$0")/../../.." && pwd)"
cd "$root"
mkdir -p Build/Logs/Profile
Source/Verify/Repro/ReproBattle.sh --background --full-picture --deterministic --skip-videos-after 3 --quit-after-frames 1500 \
    --log-frame-timing "$@" > Build/Logs/Profile/Bridge.txt 2>&1 || true
grep "bridge: timing" Build/Logs/Profile/Bridge.txt | tail -300 | python3 -I -c '
import sys, re, statistics as st
rows = [list(map(float, re.findall(r"([\d.]+) (?:ms|buffers)", l.split("(")[0]))) for l in sys.stdin]
for i, n in enumerate(["frame", "cpu waited", "gpu busy", "buffers", "gpu span"]):
    print(f"{n:12s} median {st.median(r[i] for r in rows):7.3f}  mean {st.mean(r[i] for r in rows):7.3f}")'

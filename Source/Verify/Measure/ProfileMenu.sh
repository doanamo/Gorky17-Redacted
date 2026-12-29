#!/bin/bash
# What the main menu costs: the game sits in the main menu (start-up videos skipped, no input)
# in the background, in real time (60 frames a second by the timer). Measures from 6 s in for
# 6 s: the game's CPU time (ps), the GPU's utilisation (ioreg, no root), a CPU sample, and
# the bridge's per-frame timing (--log-frame-timing: frame, CPU wait, GPU busy and its command buffers).
# Saves are a fresh copy of Saves/ in Build/Repro/MenuSaves (so "continue" shows as for the user).
#
# Usage: Source/Verify/Measure/ProfileMenu.sh NAME [game options]   e.g. ProfileMenu.sh 3x5 --metal-scale 3.5
# BRIDGE=0: without the timing line, for honest CPU numbers.
# Output: a summary; logs in Build/Logs/Profile/Menu-NAME.txt and Menu-NAME-sample.txt.
set -euo pipefail
root="$(cd "$(dirname "$0")/../../.." && pwd)"
cd "$root"
game="$(Tools/GameFolder.sh)" || exit 1  # the game the player chose (the setting game-folder)
name=$1; shift
L=Build/Logs/Profile
mkdir -p "$L"
pattern="Build/Game .*--saves Build/Repro/MenuSaves"
if pgrep -f "$pattern" > /dev/null; then
    echo "ProfileMenu: a menu profile game is already running; stop it first" >&2; exit 1
fi
rm -rf Build/Repro/MenuSaves
mkdir -p Build/Repro/MenuSaves
[ ! -d Saves ] || cp -R Saves/. Build/Repro/MenuSaves/
log=(--log-frame-timing)
[ "${BRIDGE:-1}" = 1 ] || log=()
Build/Game --background --full-picture --skip-intro-videos ${log[@]+"${log[@]}"} --saves Build/Repro/MenuSaves "$@" \
    --game-folder "$game" > "$L/Menu-$name.txt" 2>&1 &
trap 'pkill -f "$pattern" || true' EXIT
sleep 6
pid=$(pgrep -n -f "$pattern" || true)
[ -n "$pid" ] || { echo "ProfileMenu: the game is not running" >&2; exit 1; }
cpu() { ps -M -p "$pid" -o utime=,stime= | python3 -I -c '
import sys
def secs(t):
    m, s = t.split(":") if ":" in t else ("0", t)
    return int(m) * 60 + float(s)
total = 0.0
for l in sys.stdin:
    f = l.split()
    try: total += secs(f[-2]) + secs(f[-1])
    except (ValueError, IndexError): pass  # the header line
print(total)'; }
gpu() { ioreg -r -c IOAccelerator -d 1 | grep -o '"Device Utilization %"=[0-9]*' | head -1 | cut -d= -f2; }
before=$(cpu)
sample "$pid" 6 1 -file "$L/Menu-$name-sample.txt" > /dev/null 2>&1 &
g=0
for i in 1 2 3 4 5 6; do sleep 1; g=$((g + $(gpu))); done
after=$(cpu)
sleep 1
echo "== menu $name ($*)"
grep -E "Direct3D on Metal" "$L/Menu-$name.txt" | sed 's/^gorky17: /  /'
python3 -I -c "print(f'  CPU: {($after - $before) / 6 * 100:.0f}% of one core')"
echo "  GPU: device utilisation $((g / 6))% (mean of 6 readings)"
# The bridge's timing over the last 300 frames: medians, and each command buffer's median.
grep "bridge: timing" "$L/Menu-$name.txt" | tail -300 | python3 -I -c '
import sys, re, statistics as st
rows = [l for l in sys.stdin]
if not rows: sys.exit()
head = [list(map(float, re.findall(r"([\d.]+) (?:ms|buffers)", l.split("(")[0]))) for l in rows]
for i, n in enumerate(["frame", "cpu waited", "gpu busy", "buffers", "gpu span"]):
    print(f"  {n:12s} median {st.median(r[i] for r in head):7.3f}  mean {st.mean(r[i] for r in head):7.3f}")
kinds = {}
for l in rows:
    inner = l.split("(", 1)[1].split(")")[0]
    seen = {}
    for k, v in re.findall(r"(\w+) ([\d.]+)", inner):
        seen[k] = seen.get(k, 0) + float(v)
    for k, v in seen.items():
        kinds.setdefault(k, []).append(v)
print("  GPU by kind (median ms a frame): " + ", ".join(f"{k} {st.median(v):.3f}" for k, v in kinds.items()))'

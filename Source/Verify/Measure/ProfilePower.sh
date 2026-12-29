#!/bin/bash
# What the game keeps busy while a battle plays in real time: CPU time per thread, the GPU's
# utilisation, and a CPU sample. No root needed (powermetrics would need it). Runs with
# --background (60 frames a second by the timer, no window): a visible game pauses while its
# window is not the active one, so it would stop whenever the user works elsewhere.
# Plays the battle repro (ReproBattle.sh), measures from 25 s in for 6 s (the battle: its input
# script walks into it about 17 s in, after loading the location and the battle), then stops the
# game (also if anything fails, so no game is left running).
#
# Usage: Source/Verify/Measure/ProfilePower.sh NAME [game options]   e.g. ProfilePower.sh low --low-power
# Output: a summary; the sample in Build/Logs/Profile/Power-NAME-sample.txt.
set -euo pipefail
root="$(cd "$(dirname "$0")/../../.." && pwd)"
cd "$root"
name=$1; shift
L=Build/Logs/Profile
mkdir -p "$L"
if pgrep -f "Build/Game .*--saves Build/Repro/Saves" > /dev/null; then
    echo "ProfilePower: a repro game is already running; stop it first" >&2; exit 1
fi
Source/Verify/Repro/ReproBattle.sh --background --full-picture "$@" > "$L/Power-$name.txt" 2>&1 &
trap 'pkill -f "Build/Game .*--saves Build/Repro/Saves" || true' EXIT
sleep 25
pid=$(pgrep -n -f "Build/Game .*--saves Build/Repro/Saves" || true)
[ -n "$pid" ] || { echo "ProfilePower: the game is not running" >&2; exit 1; }
# CPU seconds per thread now and 6 s later (ps -M: user and system time per thread).
threads() { ps -M -p "$pid" -o utime=,stime= | python3 -I -c '
import sys
def secs(t):
    m, s = t.split(":") if ":" in t else ("0", t)
    return int(m) * 60 + float(s)
for i, l in enumerate(sys.stdin):
    f = l.split()
    try: print(i, secs(f[-2]) + secs(f[-1]))
    except (ValueError, IndexError): pass  # the header line'; }
gpu() { ioreg -r -c IOAccelerator -d 1 | grep -o '"Device Utilization %"=[0-9]*' | head -1 | cut -d= -f2; }
before=$(threads)
g=0
sample "$pid" 6 1 -file "$L/Power-$name-sample.txt" > /dev/null 2>&1 &
for i in 1 2 3 4 5 6; do sleep 1; g=$((g + $(gpu))); done
sleep 1
after=$(threads)
echo "== $name ($*)"
python3 -I - "$before" "$after" <<'PY'
import sys
b = dict(l.split() for l in sys.argv[1].splitlines())
a = dict(l.split() for l in sys.argv[2].splitlines())
# ps -M lists threads without ids, and not always in the same order: totals only.
total = sum(float(v) for v in a.values()) - sum(float(v) for v in b.values())
print(f"  CPU: {total / 6 * 100:.0f}% of one core")
PY
echo "  GPU: device utilisation $((g / 6))% (mean of 6 readings)"
grep -E "paced by|Low Power" "$L/Power-$name.txt" | sed 's/^/  /'

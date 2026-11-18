#!/usr/bin/env python3
"""CompareDrawRanges.py: Direct3D draws whose x range differs between two `--log-shadow` logs.

Usage: python3 -I CompareDrawRanges.py A.txt B.txt [MAX_LINES (default 30)] [--uv]
With --uv: the texture coordinates' ranges (`shadow: uv draw N u LO..HI v LO..HI`) instead.
Both logs hold `gorky17: shadow: draw N ... x LO..HI ...` lines of the same run at two
widescreen widths (the same camera). Prints the draws whose x range differs (A's, B's, the
shift of each end, the draw's other fields) and "RESULT draws=N differing=M".
"""
import re
import sys

uv = "--uv" in sys.argv
if uv:
    sys.argv.remove("--uv")
pat = re.compile(r"shadow: uv draw (\d+)() u ([-0-9.]+)\.\.([-0-9.]+) (.*)" if uv else r"shadow: draw (\d+) (.*?) x ([-0-9.]+)\.\.([-0-9.]+) (.*)")
def load(path):
    out = {}
    for line in open(path):
        m = pat.search(line)
        if m:
            out[int(m.group(1))] = (float(m.group(3)), float(m.group(4)), m.group(2), m.group(5)[:90])
    return out
a, b = load(sys.argv[1]), load(sys.argv[2])
limit = int(sys.argv[3]) if len(sys.argv) > 3 else 30
diff = [n for n in sorted(a) if n in b and (a[n][0], a[n][1]) != (b[n][0], b[n][1])]
for n in diff[:limit]:
    (a0, a1, info, rest), (b0, b1, _, _) = a[n], b[n]
    print(f"draw {n}: {a0}..{a1} -> {b0}..{b1} (shift {b0 - a0:+.1f}, {b1 - a1:+.1f}) {info} {rest}")
print(f"RESULT draws={len(a)} differing={len(diff)}")

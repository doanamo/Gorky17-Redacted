#!/usr/bin/env python3
"""DiffBmp.py: where two PNG or BMP images differ, over the area they share (top-left aligned).

Usage: python3 -I DiffBmp.py A.png B.png OUT.png [THRESHOLD (default 24)]
OUT shows A in grey, darkened where B is darker than A by more than THRESHOLD (sum of channels)
in blue, brighter in red (`.png` writes PNG, else 24-bit BMP). Prints the bounding box of each
kind and "RESULT darker=N brighter=M".
"""
import sys

sys.path.insert(0, __file__.rsplit("/", 1)[0])
from ImageIo import read_image, write_image  # noqa: E402

aw, ah, a = read_image(sys.argv[1])
bw, bh, b = read_image(sys.argv[2])
t = int(sys.argv[4]) if len(sys.argv) > 4 else 24
w, h = min(aw, bw), min(ah, bh)
counts = {"darker": [0, w, h, 0, 0], "brighter": [0, w, h, 0, 0]}
lines = []
for y in range(h):
    ra, rb = a[y], b[y]
    line = bytearray()
    for x in range(w):
        i = 3 * x
        pa, pb = ra[i:i + 3], rb[i:i + 3]
        d = sum(pb) - sum(pa)
        g = sum(pa) // 6
        if d < -t:
            k, px = "darker", bytes((g, g, 255))
        elif d > t:
            k, px = "brighter", bytes((255, g, g))
        else:
            k, px = None, bytes((g, g, g))
        if k:
            c = counts[k]
            c[0] += 1
            c[1], c[2], c[3], c[4] = min(c[1], x), min(c[2], y), max(c[3], x), max(c[4], y)
        line += px
    lines.append(bytes(line))
write_image(sys.argv[3], w, h, lines)
for k, c in counts.items():
    print(f"{k}: {c[0]} pixels" + (f", box {c[1]},{c[2]}-{c[3]},{c[4]}" if c[0] else ""))
print(f"RESULT darker={counts['darker'][0]} brighter={counts['brighter'][0]}")

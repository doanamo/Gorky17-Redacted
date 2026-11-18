#!/usr/bin/env python3
"""DiffBmp.py: where two 24-bit BMPs differ, over the area they share (top-left aligned).

Usage: python3 -I DiffBmp.py A.bmp B.bmp OUT.bmp [THRESHOLD (default 24)]
OUT shows A in grey, darkened where B is darker than A by more than THRESHOLD (sum of channels)
in blue, brighter in red. Prints the bounding box of each kind and
"RESULT darker=N brighter=M".
"""
import struct
import sys

def load(path):
    d = open(path, "rb").read()
    off, w, h = struct.unpack_from("<I", d, 10)[0], *struct.unpack_from("<ii", d, 18)
    row = (w * 3 + 3) & ~3
    return w, h, lambda x, y: d[off + (h - 1 - y) * row + 3 * x: off + (h - 1 - y) * row + 3 * x + 3]

aw, ah, a = load(sys.argv[1])
bw, bh, b = load(sys.argv[2])
t = int(sys.argv[4]) if len(sys.argv) > 4 else 24
w, h = min(aw, bw), min(ah, bh)
row = (w * 3 + 3) & ~3
body = bytearray()
counts = {"darker": [0, w, h, 0, 0], "brighter": [0, w, h, 0, 0]}
lines = []
for y in range(h):
    line = bytearray()
    for x in range(w):
        pa, pb = a(x, y), b(x, y)
        d = sum(pb) - sum(pa)
        g = sum(pa) // 6
        if d < -t:
            k, px = "darker", bytes((255, g, g))
        elif d > t:
            k, px = "brighter", bytes((g, g, 255))
        else:
            k, px = None, bytes((g, g, g))
        if k:
            c = counts[k]
            c[0] += 1
            c[1], c[2], c[3], c[4] = min(c[1], x), min(c[2], y), max(c[3], x), max(c[4], y)
        line += px
    lines.append(bytes(line) + b"\0" * (row - 3 * w))
body = b"".join(reversed(lines))
head = b"BM" + struct.pack("<IHHI", 54 + len(body), 0, 0, 54) + struct.pack("<IiiHHIIiiII", 40, w, h, 1, 24, 0, len(body), 2835, 2835, 0, 0)
open(sys.argv[3], "wb").write(head + body)
for k, c in counts.items():
    print(f"{k}: {c[0]} pixels" + (f", box {c[1]},{c[2]}-{c[3]},{c[4]}" if c[0] else ""))
print(f"RESULT darker={counts['darker'][0]} brighter={counts['brighter'][0]}")

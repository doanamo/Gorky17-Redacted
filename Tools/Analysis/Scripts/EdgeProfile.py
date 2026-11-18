#!/usr/bin/env python3
"""EdgeProfile.py: how bright a picture's outermost rows and columns are (for lines along its edges).

Usage: python3 -I EdgeProfile.py PICTURE.bmp [N (default 12)]
Reads a 24- or 32-bit BMP and prints, for each edge (top, bottom, left, right), the mean
brightness ((R + G + B) / 3) of its N outermost lines, outermost first, then the mean of the
lines 40-60 in from that edge for comparison. Ends with "RESULT edges top=... bottom=... left=...
right=..." (the outermost line's mean minus the inner mean, rounded).
"""
import struct
import sys


def load(path):
    d = open(path, "rb").read()
    off = struct.unpack_from("<I", d, 10)[0]
    w, h = struct.unpack_from("<ii", d, 18)
    bpp = struct.unpack_from("<H", d, 28)[0]
    step = bpp // 8
    pitch = (w * step + 3) & ~3
    rows = []
    for y in range(abs(h)):
        src = y if h < 0 else abs(h) - 1 - y
        base = off + src * pitch
        rows.append([(d[base + x * step] + d[base + x * step + 1] + d[base + x * step + 2]) / 3 for x in range(w)])
    return w, abs(h), rows


def main():
    w, h, px = load(sys.argv[1])
    n = int(sys.argv[2]) if len(sys.argv) > 2 else 12
    row = lambda y: sum(px[y]) / w
    col = lambda x: sum(px[y][x] for y in range(h)) / h
    edges = {
        "top": [row(i) for i in range(60)],
        "bottom": [row(h - 1 - i) for i in range(60)],
        "left": [col(i) for i in range(60)],
        "right": [col(w - 1 - i) for i in range(60)],
    }
    result = []
    for name, v in edges.items():
        inner = sum(v[40:60]) / 20
        print(f"{name:6} " + " ".join(f"{x:5.1f}" for x in v[:n]) + f"   inner {inner:5.1f}")
        result.append(f"{name}={round(v[0] - inner)}")
    print(f"RESULT {w}x{h} edges " + " ".join(result))


main()

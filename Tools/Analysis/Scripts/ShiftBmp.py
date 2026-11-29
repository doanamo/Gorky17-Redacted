#!/usr/bin/env python3
"""ShiftBmp.py: how far a region of one 24-bit BMP has moved in another (whole pixels).

Usage: python3 -I ShiftBmp.py A.bmp B.bmp X0 Y0 X1 Y1 [RANGE (default 4)]
For every offset (dx, dy) up to RANGE pixels, compares A's region [X0, X1) x [Y0, Y1) (top-down
rows) with B's region moved by (dx, dy), and prints the mean absolute difference per channel of
the best offset and of (0, 0): "RESULT best dx,dy MEAN zero MEAN". A region that moved shows a
best offset other than 0,0 with a much smaller mean; one that only changed (an animation) shows
no offset that matches well. Every 2nd pixel is sampled.
"""
import struct
import sys


def load(path):
    d = open(path, "rb").read()
    off, w, h = struct.unpack_from("<I", d, 10)[0], *struct.unpack_from("<ii", d, 18)
    row = (w * 3 + 3) & ~3
    # Top-down grey levels (sum of the channels), as a flat list.
    grey = [0] * (w * h)
    for y in range(h):
        base = off + (h - 1 - y) * row
        line = d[base: base + 3 * w]
        grey[y * w: (y + 1) * w] = [line[3 * x] + line[3 * x + 1] + line[3 * x + 2] for x in range(w)]
    return w, h, grey


aw, ah, a = load(sys.argv[1])
bw, bh, b = load(sys.argv[2])
x0, y0, x1, y1 = map(int, sys.argv[3:7])
r = int(sys.argv[7]) if len(sys.argv) > 7 else 4
x0, y0 = max(x0, r), max(y0, r)
x1, y1 = min(x1, aw - r, bw - r), min(y1, ah - r, bh - r)


def mean(dx, dy):
    total = n = 0
    for y in range(y0, y1, 2):
        ra, rb = y * aw, (y + dy) * bw + dx
        for x in range(x0, x1, 2):
            total += abs(a[ra + x] - b[rb + x])
            n += 1
    return total / n / 3


scores = sorted((mean(dx, dy), dx, dy) for dy in range(-r, r + 1) for dx in range(-r, r + 1))
best = scores[0]
print(f"RESULT best {best[1]},{best[2]} {best[0]:.2f} zero {mean(0, 0):.2f}")

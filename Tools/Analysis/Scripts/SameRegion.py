#!/usr/bin/env python3
"""SameRegion.py: share of equal pixels in one rectangle of two 24-bit BMPs (same size).

Usage: python3 -I SameRegion.py A.bmp B.bmp X Y W H
Prints "RESULT equal=N of=M share=S". A region that should have changed (the camera moved)
but is all equal was not redrawn.
"""
import struct
import sys

def load(path):
    d = open(path, "rb").read()
    off, w, h = struct.unpack_from("<I", d, 10)[0], *struct.unpack_from("<ii", d, 18)
    row = (w * 3 + 3) & ~3
    return lambda x, y: d[off + (h - 1 - y) * row + 3 * x: off + (h - 1 - y) * row + 3 * x + 3]

a, b = load(sys.argv[1]), load(sys.argv[2])
x0, y0, w, h = map(int, sys.argv[3:7])
eq = sum(a(x, y) == b(x, y) for y in range(y0, y0 + h) for x in range(x0, x0 + w))
print(f"RESULT equal={eq} of={w * h} share={eq / (w * h):.3f}")

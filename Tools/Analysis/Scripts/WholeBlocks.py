#!/usr/bin/env python3
"""WholeBlocks.py: share of a 640x480 picture's pixels that a larger one shows as whole blocks.

Usage: python3 -I WholeBlocks.py LARGE.bmp SMALL.bmp Y0 Y1
LARGE is a whole multiple of SMALL's size (both 24-bit BMPs). A pixel of SMALL's rows Y0 to Y1
counts when its block in LARGE has one colour (its corners and middle), the pixel's own but for
16-bit rounding. Blurred or unevenly enlarged 2D fails. Prints "RESULT blocks=N of=M share=S".
"""
import struct
import sys

def load(path):
    d = open(path, "rb").read()
    off, w, h = struct.unpack_from("<I", d, 10)[0], *struct.unpack_from("<ii", d, 18)
    row = (w * 3 + 3) & ~3
    return w, h, lambda x, y: d[off + (h - 1 - y) * row + 3 * x: off + (h - 1 - y) * row + 3 * x + 3]

lw, lh, large = load(sys.argv[1])
w, h, small = load(sys.argv[2])
y0, y1 = int(sys.argv[3]), int(sys.argv[4])
k = lw // w
if (lw, lh) != (w * k, h * k):
    sys.exit(f"{lw}x{lh} is no whole multiple of {w}x{h}")
places = [(0, 0), (k - 1, 0), (0, k - 1), (k - 1, k - 1), (k // 2, k // 2)]
n = 0
for y in range(y0, y1):
    for x in range(w):
        c = large(k * x, k * y)
        n += all(large(k * x + i, k * y + j) == c for i, j in places) and all(abs(p - q) <= 8 for p, q in zip(c, small(x, y)))
of = (y1 - y0) * w
print(f"RESULT blocks={n} of={of} share={n / of:.3f}")

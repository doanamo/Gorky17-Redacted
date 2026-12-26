#!/usr/bin/env python3
"""WholeBlocks.py: share of a 640x480 picture's pixels that a larger one shows as whole blocks.

Usage: python3 -I WholeBlocks.py LARGE.png SMALL.png Y0 Y1
LARGE is a whole multiple of SMALL's size (both PNG or BMP). A pixel of SMALL's rows Y0 to Y1
counts when its block in LARGE has one colour (its corners and middle), the pixel's own but for
16-bit rounding. Blurred or unevenly enlarged 2D fails. Prints "RESULT blocks=N of=M share=S".
"""
import sys

sys.path.insert(0, __file__.rsplit("/", 1)[0])
from ImageIo import read_image  # noqa: E402

lw, lh, lrows = read_image(sys.argv[1])
w, h, srows = read_image(sys.argv[2])
y0, y1 = int(sys.argv[3]), int(sys.argv[4])
k = lw // w
if (lw, lh) != (w * k, h * k):
    sys.exit(f"{lw}x{lh} is no whole multiple of {w}x{h}")
places = [(0, 0), (k - 1, 0), (0, k - 1), (k - 1, k - 1), (k // 2, k // 2)]
n = 0
for y in range(y0, y1):
    sr = srows[y]
    for x in range(w):
        c = lrows[k * y][3 * (k * x):3 * (k * x) + 3]
        n += all(lrows[k * y + j][3 * (k * x + i):3 * (k * x + i) + 3] == c for i, j in places) and all(abs(p - q) <= 8 for p, q in zip(c, sr[3 * x:3 * x + 3]))
of = (y1 - y0) * w
print(f"RESULT blocks={n} of={of} share={n / of:.3f}")

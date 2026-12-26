#!/usr/bin/env python3
"""SameRegion.py: share of equal pixels in one rectangle of two PNG or BMP images (same size).

Usage: python3 -I SameRegion.py A.png B.png X Y W H
Prints "RESULT equal=N of=M share=S". A region that should have changed (the camera moved)
but is all equal was not redrawn.
"""
import sys

sys.path.insert(0, __file__.rsplit("/", 1)[0])
from ImageIo import read_image  # noqa: E402

_, _, a = read_image(sys.argv[1])
_, _, b = read_image(sys.argv[2])
x0, y0, w, h = map(int, sys.argv[3:7])
eq = sum(a[y][3 * x:3 * x + 3] == b[y][3 * x:3 * x + 3] for y in range(y0, y0 + h) for x in range(x0, x0 + w))
print(f"RESULT equal={eq} of={w * h} share={eq / (w * h):.3f}")

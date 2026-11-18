#!/usr/bin/env python3
"""BlackFrom.py: the first row from which a column of a 24-bit BMP is black down to the bottom.

Usage: python3 -I BlackFrom.py IMAGE.bmp X [X...]
Prints, per column, the row where the black run that reaches the bottom starts (the height if
the bottom pixel is not black), and "RESULT rows=..." with them all.
"""
import struct
import sys

d = open(sys.argv[1], "rb").read()
off, w, h = struct.unpack_from("<I", d, 10)[0], *struct.unpack_from("<ii", d, 18)
row = (w * 3 + 3) & ~3
px = lambda x, y: d[off + (h - 1 - y) * row + 3 * x: off + (h - 1 - y) * row + 3 * x + 3]
out = []
for x in map(int, sys.argv[2:]):
    y = h
    while y > 0 and px(x, y - 1) == b"\0\0\0":
        y -= 1
    out.append(y)
    print(f"x {x}: black from row {y}")
print("RESULT rows=" + ",".join(map(str, out)))

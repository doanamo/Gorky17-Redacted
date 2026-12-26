#!/usr/bin/env python3
"""BlackFrom.py: the first row from which a column of a PNG or BMP image is black down to the bottom.

Usage: python3 -I BlackFrom.py IMAGE.png X [X...]
Prints, per column, the row where the black run that reaches the bottom starts (the height if
the bottom pixel is not black), and "RESULT rows=..." with them all.
"""
import sys

sys.path.insert(0, __file__.rsplit("/", 1)[0])
from ImageIo import read_image  # noqa: E402

w, h, rows = read_image(sys.argv[1])
out = []
for x in map(int, sys.argv[2:]):
    y = h
    while y > 0 and rows[y - 1][3 * x:3 * x + 3] == b"\0\0\0":
        y -= 1
    out.append(y)
    print(f"x {x}: black from row {y}")
print("RESULT rows=" + ",".join(map(str, out)))

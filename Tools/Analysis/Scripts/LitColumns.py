#!/usr/bin/env python3
"""LitColumns.py: the leftmost and rightmost lit column of saved pictures (widescreen checks).

Usage: python3 -I LitColumns.py BMP [BMP...]
Each BMP is a 24-bit picture from `--save-screens`. A pixel is lit when one of its channels is
above 40; every second row is looked at. Prints `file first last` per picture (`-` if none is
lit), then a summary line with the rightmost lit column of all. Used for the loading spinner:
the spinner alone spans x 234-402 of the 640 loading screen; a leftover of the squeeze's sprite
(centred at 427 in an 854 frame) reaches x 509.
"""
import struct
import sys

right = -1
for path in sys.argv[1:]:
    d = open(path, "rb").read()
    off = struct.unpack_from("<I", d, 10)[0]
    w, h = struct.unpack_from("<ii", d, 18)
    row = (w * 3 + 3) & ~3
    xs = [x for y in range(0, abs(h), 2) for x in range(w) if max(d[off + y * row + 3 * x:off + y * row + 3 * x + 3]) > 40]
    print(path, min(xs) if xs else "-", max(xs) if xs else "-")
    if xs:
        right = max(right, max(xs))
print(f"RESULT pictures={len(sys.argv) - 1} rightmost={right}")

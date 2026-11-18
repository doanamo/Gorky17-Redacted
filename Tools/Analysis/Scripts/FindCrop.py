#!/usr/bin/env python3
"""FindCrop.py: is one saved frame a cut-out of another? (widescreen: battle backgrounds)

Usage: python3 -I FindCrop.py PART.bmp WHOLE.bmp [DX_MIN DX_MAX DY_MIN DY_MAX]
Both are 24-bit BMPs from `--save-screens`. For every offset (dx, dy) in the range (default:
the whole overlap), counts the pixels of PART at (x, y) equal to WHOLE at (x - dx, y - dy) over
the rows above the interface panel (y < 400), and prints the best offsets with the share of equal
pixels. A share near 1 (characters and cursor aside) means PART's background is WHOLE's shifted.
"""
import struct
import sys


def load(path):
    d = open(path, "rb").read()
    off, w, h = struct.unpack_from("<I", d, 10)[0], *struct.unpack_from("<ii", d, 18)
    row = (w * 3 + 3) & ~3
    px = []
    for y in range(h):
        r = off + (h - 1 - y) * row
        px.append([d[r + 3 * x:r + 3 * x + 3] for x in range(w)])
    return w, h, px


pw, ph, part = load(sys.argv[1])
ww, wh, whole = load(sys.argv[2])
if len(sys.argv) > 6:
    dx0, dx1, dy0, dy1 = map(int, sys.argv[3:7])
else:
    dx0, dx1, dy0, dy1 = -(ww - 1), pw - 1, -(wh - 1), ph - 1
rows = min(ph, 400)
best = []
for dy in range(dy0, dy1 + 1):
    for dx in range(dx0, dx1 + 1):
        same = total = 0
        for y in range(0, rows, 4):  # every 4th row and column: fast enough, clear enough
            wy = y - dy
            if not 0 <= wy < min(wh, 400):
                continue
            for x in range(0, pw, 4):
                wx = x - dx
                if 0 <= wx < ww:
                    total += 1
                    same += part[y][x] == whole[wy][wx]
        if total >= 500:
            best.append((same / total, dx, dy, total))
best.sort(reverse=True)
for share, dx, dy, total in best[:5]:
    print(f"dx {dx} dy {dy}: {share:.3f} equal of {total} samples")

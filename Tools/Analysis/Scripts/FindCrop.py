#!/usr/bin/env python3
"""FindCrop.py: is one saved frame a cut-out of another? (widescreen: battle backgrounds)

Usage: python3 -I FindCrop.py PART.png WHOLE.png [DX_MIN DX_MAX DY_MIN DY_MAX]
Both are PNG or BMP images from `--save-screens`. For every offset (dx, dy) in the range (default:
the whole overlap), counts the pixels of PART at (x, y) equal to WHOLE at (x - dx, y - dy) over
the rows above the interface panel (y < 400), and prints the best offsets with the share of equal
pixels. A share near 1 (characters and cursor aside) means PART's background is WHOLE's shifted.
"""
import sys

sys.path.insert(0, __file__.rsplit("/", 1)[0])
from ImageIo import read_image  # noqa: E402


def load(path):
    w, h, lines = read_image(path)
    return w, h, [[line[3 * x:3 * x + 3] for x in range(w)] for line in lines]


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

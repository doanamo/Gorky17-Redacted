#!/usr/bin/env python3
"""CropScale.py: a rectangle of a PNG or 24/32-bit BMP, enlarged by a whole factor (nearest), as
a PNG (`.png`) or 24-bit BMP.

Usage: python3 -I CropScale.py IN.png OUT.png X Y W H [FACTOR (default 2)]
For looking at details of saved frames (`--save-screens`). Prints "RESULT WxH".
"""
import sys

sys.path.insert(0, __file__.rsplit("/", 1)[0])
from ImageIo import read_image, write_image  # noqa: E402

src, dst = sys.argv[1], sys.argv[2]
x0, y0, w, h = map(int, sys.argv[3:7])
k = int(sys.argv[7]) if len(sys.argv) > 7 else 2
sw, sh, lines = read_image(src)
ow, oh = w * k, h * k
out = []
for y in range(h):
    line = lines[min(sh - 1, y0 + y)]
    wide = b"".join(line[3 * min(sw - 1, x0 + x):3 * min(sw - 1, x0 + x) + 3] * k for x in range(w))
    out.extend([wide] * k)
write_image(dst, ow, oh, out)
print(f"RESULT {ow}x{oh}")

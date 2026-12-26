#!/usr/bin/env python3
"""CropGrid.py: the same rectangle of several PNG or 24/32-bit BMPs (`--save-screens` frames),
laid out left to right in rows of COLUMNS on one image (`.png` writes PNG, else 24-bit BMP), with
a 2-pixel white gap. For following an animation frame by frame (e.g. where double_hit.rs lands its
second blows).

Usage: python3 -I CropGrid.py OUT.png X Y W H COLUMNS FILE...
X, Y from the top-left corner, in pixels. The files are laid out in the order given. Prints
"RESULT WxH N frames".
"""
import sys

sys.path.insert(0, __file__.rsplit("/", 1)[0])
from ImageIo import read_image, write_image  # noqa: E402

GAP = 2


def main():
    out = sys.argv[1]
    x0, y0, w, h, columns = map(int, sys.argv[2:7])
    files = sys.argv[7:]
    rows = (len(files) + columns - 1) // columns
    ow, oh = columns * (w + GAP) - GAP, rows * (h + GAP) - GAP
    white = b"\xff\xff\xff"
    picture = [[white] * ow for _ in range(oh)]
    for i, path in enumerate(files):
        sw, sh, lines = read_image(path)
        cx, cy = (i % columns) * (w + GAP), (i // columns) * (h + GAP)
        for y in range(h):
            sy = min(sh - 1, max(0, y0 + y))
            src = lines[sy]
            dst = picture[cy + y]
            for x in range(w):
                sx = min(sw - 1, max(0, x0 + x))
                dst[cx + x] = src[3 * sx:3 * sx + 3]
    write_image(out, ow, oh, [b"".join(row) for row in picture])
    print(f"RESULT {ow}x{oh} {len(files)} frames")


if __name__ == "__main__":
    main()

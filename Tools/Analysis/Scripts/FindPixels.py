#!/usr/bin/env python3 -I
"""Searches game data files for a run of pixels taken from a saved screen picture.

Usage: Tools/Analysis/Scripts/FindPixels.py PICTURE.png X Y LENGTH FILE...

PICTURE is a PNG or BMP saved by the runtime (--save-screens), whose colours are RGB 565 values
widened to 8 bits; the run of LENGTH pixels from (X, Y) is turned back into RGB 565 and searched
for, as little-endian 16-bit words, in each FILE (also as RGB 555). Prints every place found and
"RESULT <file>: <n> found". If the scenery's pixels are stored as they are shown, they turn up
here: then the files hold the scenery at the screen's resolution (Phase 4b, filtering).
"""
import sys

sys.path.insert(0, __file__.rsplit("/", 1)[0])
from ImageIo import read_image  # noqa: E402


def read_row(path, x, y, length):
    _, _, rows = read_image(path)
    line = rows[y]
    return [(line[3 * (x + i)], line[3 * (x + i) + 1], line[3 * (x + i) + 2]) for i in range(length)]


def main():
    picture, x, y, length = sys.argv[1], int(sys.argv[2]), int(sys.argv[3]), int(sys.argv[4])
    pixels = read_row(picture, x, y, length)
    rgb565 = b"".join((((r >> 3) << 11) | ((g >> 2) << 5) | (b >> 3)).to_bytes(2, "little") for r, g, b in pixels)
    rgb555 = b"".join((((r >> 3) << 10) | ((g >> 3) << 5) | (b >> 3)).to_bytes(2, "little") for r, g, b in pixels)
    for path in sys.argv[5:]:
        with open(path, "rb") as f:
            data = f.read()
        found = 0
        for name, needle in (("RGB 565", rgb565), ("RGB 555", rgb555)):
            at = data.find(needle)
            while at >= 0:
                found += 1
                print(f"  {path}: {name} run at {at:#x}")
                at = data.find(needle, at + 1)
        print(f"RESULT {path}: {found} found")


if __name__ == "__main__":
    main()

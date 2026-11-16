#!/usr/bin/env python3 -I
"""Searches game data files for a run of pixels taken from a saved screen picture.

Usage: Tools/Analysis/Scripts/FindPixels.py PICTURE.bmp X Y LENGTH FILE...

PICTURE is a 24-bit BMP saved by the runtime (--save-screens), whose colours are RGB 565 values
widened to 8 bits; the run of LENGTH pixels from (X, Y) is turned back into RGB 565 and searched
for, as little-endian 16-bit words, in each FILE (also as RGB 555). Prints every place found and
"RESULT <file>: <n> found". If the scenery's pixels are stored as they are shown, they turn up
here: then the files hold the scenery at the screen's resolution (Phase 4b, filtering).
"""
import sys


def read_bmp_row(path, x, y, length):
    with open(path, "rb") as f:
        data = f.read()
    offset = int.from_bytes(data[10:14], "little")
    width = int.from_bytes(data[18:22], "little")
    height = int.from_bytes(data[22:26], "little")
    row = (width * 3 + 3) & ~3
    start = offset + (height - 1 - y) * row + 3 * x  # BMP rows go bottom to top
    pixels = []
    for i in range(length):
        b, g, r = data[start + 3 * i:start + 3 * i + 3]
        pixels.append((r, g, b))
    return pixels


def main():
    picture, x, y, length = sys.argv[1], int(sys.argv[2]), int(sys.argv[3]), int(sys.argv[4])
    pixels = read_bmp_row(picture, x, y, length)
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

"""Prints the mean brightness of each 24-bit BMP file (the game's saved screens, --save-screens).

Usage: python3 -I Tools/Analysis/Scripts/PrintBrightness.py [--rows Y1 Y2] A.bmp B.bmp ...
One line per file: the name, the mean of all channels (0-255) and the share of pixels brighter
than 200 in any channel, to find a picture that flashes in a run of saved frames (a fade or a
transition). --rows: only the rows Y1 to Y2 - 1 (top-left origin), e.g. the location above the
panel.
"""
import struct
import sys


def read(path):
    data = open(path, "rb").read()
    offset, = struct.unpack_from("<I", data, 10)
    w, h = struct.unpack_from("<ii", data, 18)
    bpp, = struct.unpack_from("<H", data, 28)
    if bpp != 24:
        sys.exit(f"{path}: {bpp} bits per pixel, not 24")
    stride = (w * 3 + 3) & ~3
    bottom_up = h > 0
    h = abs(h)
    rows = []
    for y in range(h):
        src = h - 1 - y if bottom_up else y
        rows.append(data[offset + src * stride: offset + src * stride + w * 3])
    return w, h, rows


def main():
    args = sys.argv[1:]
    y1 = y2 = None
    if args[:1] == ["--rows"]:
        y1, y2 = int(args[1]), int(args[2])
        args = args[3:]
    if not args:
        sys.exit(__doc__)
    for path in args:
        w, h, rows = read(path)
        rows = rows[y1:y2] if y1 is not None else rows
        total = bright = 0
        for row in rows:
            total += sum(row)
            bright += sum(1 for i in range(0, len(row), 3) if max(row[i], row[i + 1], row[i + 2]) > 200)
        pixels = w * len(rows)
        print(f"{path.rsplit('/', 1)[-1]}  mean {total / (pixels * 3):6.1f}  bright {100 * bright / pixels:5.1f}%")


if __name__ == "__main__":
    main()

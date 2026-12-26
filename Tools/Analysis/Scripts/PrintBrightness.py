"""Prints the mean brightness of each PNG or BMP file (the game's saved screens, --save-screens).

Usage: python3 -I Tools/Analysis/Scripts/PrintBrightness.py [--rows Y1 Y2] A.png B.png ...
One line per file: the name, the mean of all channels (0-255) and the share of pixels brighter
than 200 in any channel, to find a picture that flashes in a run of saved frames (a fade or a
transition). --rows: only the rows Y1 to Y2 - 1 (top-left origin), e.g. the location above the
panel.
"""
import sys

sys.path.insert(0, __file__.rsplit("/", 1)[0])
from ImageIo import read_image as read  # noqa: E402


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

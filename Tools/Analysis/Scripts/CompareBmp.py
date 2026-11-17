"""Compares two 24-bit BMP files pixel by pixel (the game's saved screens, --save-screens).

Usage: python3 -I Tools/Analysis/Scripts/CompareBmp.py A.bmp B.bmp
Prints the size, how many pixels differ, how many by more than 8 and more than 24 in a channel,
the largest difference in one channel, and the rectangle that holds the differing pixels (x1,
y1, x2, y2, top-left origin).
"""
import struct
import sys


def read(path):
    data = open(path, "rb").read()
    offset, = struct.unpack_from("<I", data, 10)
    w, h = struct.unpack_from("<ii", data, 18)
    bits, = struct.unpack_from("<H", data, 28)
    assert bits == 24, f"{path}: {bits} bits per pixel"
    row = (w * 3 + 3) & ~3
    rows = [data[offset + (abs(h) - 1 - y) * row: offset + (abs(h) - 1 - y) * row + w * 3] for y in range(abs(h))]
    return w, abs(h), rows


def main():
    (w, h, a), (w2, h2, b) = read(sys.argv[1]), read(sys.argv[2])
    if (w, h) != (w2, h2):
        print(f"sizes differ: {w}x{h} and {w2}x{h2}")
        return
    n, worst, box, over8, over24 = 0, 0, [w, h, -1, -1], 0, 0
    for y in range(h):
        if a[y] == b[y]:
            continue
        for x in range(w):
            pa, pb = a[y][3 * x:3 * x + 3], b[y][3 * x:3 * x + 3]
            if pa != pb:
                n += 1
                d = max(abs(p - q) for p, q in zip(pa, pb))
                worst, over8, over24 = max(worst, d), over8 + (d > 8), over24 + (d > 24)
                box = [min(box[0], x), min(box[1], y), max(box[2], x), max(box[3], y)]
    print(f"{w}x{h}: {n} pixels differ" + (f" ({over8} by more than 8, {over24} by more than 24), at most {worst} in a channel, within {box}" if n else ""))


if __name__ == "__main__":
    main()

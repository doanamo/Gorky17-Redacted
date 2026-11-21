"""Joins 24-bit BMP files of the same height side by side, with a 4-pixel white gap between them.

Usage: python3 -I Tools/Analysis/Scripts/JoinBmp.py [--zoom N] OUT.bmp IN1.bmp IN2.bmp ...
--zoom N: each picture enlarged N times first, by repeating pixels (no smoothing), to see single
pixels.
"""
import struct
import sys


def read(path):
    data = open(path, "rb").read()
    offset, = struct.unpack_from("<I", data, 10)
    w, h = struct.unpack_from("<ii", data, 18)
    assert struct.unpack_from("<H", data, 28)[0] == 24, f"{path}: 24-bit BMP only"
    row = (w * 3 + 3) & ~3
    # Rows bottom to top, as most BMPs store them; a negative height means top to bottom (sips
    # writes those), turned around here.
    rows = [data[offset + y * row: offset + y * row + w * 3] for y in range(abs(h))]
    if h < 0:
        rows.reverse()
    return w, abs(h), rows


def main():
    args = sys.argv[1:]
    zoom = 1
    if args[0] == "--zoom":
        zoom, args = int(args[1]), args[2:]
    out, ins = args[0], [read(p) for p in args[1:]]
    if zoom > 1:
        def big(pic):
            w, h, rows = pic
            wide = [b"".join(r[3 * x:3 * x + 3] * zoom for x in range(w)) for r in rows]
            return w * zoom, h * zoom, [r for r in wide for _ in range(zoom)]
        ins = [big(i) for i in ins]
    h = ins[0][1]
    assert all(i[1] == h for i in ins), "all the same height"
    gap = b"\xff" * 3 * 4
    rows = [gap.join(i[2][y] for i in ins) for y in range(h)]
    w = len(rows[0]) // 3
    row = (w * 3 + 3) & ~3
    body = b"".join(r + b"\0" * (row - len(r)) for r in rows)
    header = b"BM" + struct.pack("<IHHI", 54 + len(body), 0, 0, 54)
    info = struct.pack("<IiiHHIIiiII", 40, w, h, 1, 24, 0, len(body), 2835, 2835, 0, 0)
    open(out, "wb").write(header + info + body)


if __name__ == "__main__":
    main()

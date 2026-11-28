#!/usr/bin/env python3
"""CropGrid.py: the same rectangle of several 24- or 32-bit BMPs (`--save-screens` frames), laid
out left to right in rows of COLUMNS on one 24-bit BMP, with a 2-pixel white gap. For following
an animation frame by frame (e.g. where double_hit.rs lands its second blows).

Usage: python3 -I CropGrid.py OUT.bmp X Y W H COLUMNS FILE...
X, Y from the top-left corner, in pixels. The files are laid out in the order given. Prints
"RESULT WxH N frames".
"""
import struct
import sys

GAP = 2


def reader(path):
    d = open(path, "rb").read()
    off, sw, sh = struct.unpack_from("<I", d, 10)[0], *struct.unpack_from("<ii", d, 18)
    b = struct.unpack_from("<H", d, 28)[0] // 8
    row = (sw * b + 3) & ~3
    top_down = sh < 0
    sh = abs(sh)

    def px(x, y):
        x, y = min(sw - 1, max(0, x)), min(sh - 1, max(0, y))
        line = y if top_down else sh - 1 - y
        at = off + line * row + b * x
        return d[at:at + 3]
    return px


def main():
    out = sys.argv[1]
    x0, y0, w, h, columns = map(int, sys.argv[2:7])
    files = sys.argv[7:]
    rows = (len(files) + columns - 1) // columns
    ow, oh = columns * (w + GAP) - GAP, rows * (h + GAP) - GAP
    white = b"\xff\xff\xff"
    picture = [[white] * ow for _ in range(oh)]
    for i, path in enumerate(files):
        px = reader(path)
        cx, cy = (i % columns) * (w + GAP), (i // columns) * (h + GAP)
        for y in range(h):
            line = picture[cy + y]
            for x in range(w):
                line[cx + x] = px(x0 + x, y0 + y)
    orow = (ow * 3 + 3) & ~3
    body = bytearray()
    for y in range(oh - 1, -1, -1):
        body += b"".join(picture[y]) + b"\0" * (orow - ow * 3)
    head = b"BM" + struct.pack("<IHHI", 54 + len(body), 0, 0, 54) + struct.pack("<IiiHHIIiiII", 40, ow, oh, 1, 24, 0, len(body), 2835, 2835, 0, 0)
    open(out, "wb").write(head + body)
    print(f"RESULT {ow}x{oh} {len(files)} frames")


if __name__ == "__main__":
    main()

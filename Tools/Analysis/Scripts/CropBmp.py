"""Cuts a rectangle out of a 24-bit BMP file (the game's saved screens) into a new 24-bit BMP.

Usage: python3 -I Tools/Analysis/Scripts/CropBmp.py IN.bmp OUT.bmp X Y WIDTH HEIGHT
X, Y from the top-left corner, in pixels.
"""
import struct
import sys


def main():
    src, dst = sys.argv[1], sys.argv[2]
    x, y, w, h = (int(v) for v in sys.argv[3:7])
    data = open(src, "rb").read()
    offset, = struct.unpack_from("<I", data, 10)
    sw, sh = struct.unpack_from("<ii", data, 18)
    assert struct.unpack_from("<H", data, 28)[0] == 24, "24-bit BMP only"
    sh = abs(sh)
    row = (sw * 3 + 3) & ~3
    out_row = (w * 3 + 3) & ~3
    body = bytearray()
    for oy in range(h - 1, -1, -1):  # BMP rows go bottom to top
        sy = y + oy
        start = offset + (sh - 1 - sy) * row + x * 3
        line = data[start:start + w * 3]
        body += line + b"\0" * (out_row - len(line))
    header = b"BM" + struct.pack("<IHHI", 54 + len(body), 0, 0, 54)
    info = struct.pack("<IiiHHIIiiII", 40, w, h, 1, 24, 0, len(body), 2835, 2835, 0, 0)
    open(dst, "wb").write(header + info + body)


if __name__ == "__main__":
    main()

"""Cuts a rectangle out of a 24- or 32-bit BMP file (the game's saved screens, screenshots made
BMP with sips) into a new 24-bit BMP.

Usage: python3 -I Tools/Analysis/Scripts/CropBmp.py IN.bmp OUT.bmp X Y WIDTH HEIGHT [GAIN]
X, Y from the top-left corner, in pixels. GAIN (default 1) multiplies every colour value
(clamped to 255), to see detail in dark crops.
"""
import struct
import sys


def main():
    src, dst = sys.argv[1], sys.argv[2]
    x, y, w, h = (int(v) for v in sys.argv[3:7])
    gain = float(sys.argv[7]) if len(sys.argv) > 7 else 1.0
    data = open(src, "rb").read()
    offset, = struct.unpack_from("<I", data, 10)
    sw, sh = struct.unpack_from("<ii", data, 18)
    bpp = struct.unpack_from("<H", data, 28)[0]
    assert bpp in (24, 32), "24- or 32-bit BMP only"
    step = bpp // 8
    top_down = sh < 0
    sh = abs(sh)
    row = (sw * step + 3) & ~3
    out_row = (w * 3 + 3) & ~3
    body = bytearray()
    for oy in range(h - 1, -1, -1):  # BMP rows go bottom to top
        sy = y + oy
        start = offset + (sy if top_down else sh - 1 - sy) * row + x * step
        line = data[start:start + w * step]
        if step == 4:
            line = b"".join(line[i:i + 3] for i in range(0, len(line), 4))
        if gain != 1.0:
            line = bytes(min(255, int(v * gain)) for v in line)
        body += line + b"\0" * (out_row - len(line))
    header = b"BM" + struct.pack("<IHHI", 54 + len(body), 0, 0, 54)
    info = struct.pack("<IiiHHIIiiII", 40, w, h, 1, 24, 0, len(body), 2835, 2835, 0, 0)
    open(dst, "wb").write(header + info + body)


if __name__ == "__main__":
    main()

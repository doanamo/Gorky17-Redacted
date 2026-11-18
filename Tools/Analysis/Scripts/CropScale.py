#!/usr/bin/env python3
"""CropScale.py: a rectangle of a 24- or 32-bit BMP (32-bit: what `sips -s format bmp` writes), enlarged by a whole factor (nearest), as a BMP.

Usage: python3 -I CropScale.py IN.bmp OUT.bmp X Y W H [FACTOR (default 2)]
For looking at details of saved frames (`--save-screens`). Prints "RESULT WxH".
"""
import struct
import sys

src, dst = sys.argv[1], sys.argv[2]
x0, y0, w, h = map(int, sys.argv[3:7])
k = int(sys.argv[7]) if len(sys.argv) > 7 else 2
d = open(src, "rb").read()
off, sw, sh = struct.unpack_from("<I", d, 10)[0], *struct.unpack_from("<ii", d, 18)
b = struct.unpack_from("<H", d, 28)[0] // 8
row = (sw * b + 3) & ~3
line_of = (lambda y: y) if sh < 0 else (lambda y: sh - 1 - y)  # top-down when the height is negative
sh = abs(sh)
px = lambda x, y: d[off + line_of(y) * row + b * x: off + line_of(y) * row + b * x + 3]
ow, oh = w * k, h * k
orow = (ow * 3 + 3) & ~3
body = bytearray()
for y in range(oh - 1, -1, -1):
    line = b"".join(px(min(sw - 1, x0 + x // k), min(sh - 1, y0 + y // k)) for x in range(ow))
    body += line + b"\0" * (orow - ow * 3)
head = b"BM" + struct.pack("<IHHI", 54 + len(body), 0, 0, 54) + struct.pack("<IiiHHIIiiII", 40, ow, oh, 1, 24, 0, len(body), 2835, 2835, 0, 0)
open(dst, "wb").write(head + body)
print(f"RESULT {ow}x{oh}")

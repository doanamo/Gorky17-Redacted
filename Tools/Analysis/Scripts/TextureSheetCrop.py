"""Cuts the same texel rectangle out of each of the four panels of a texture study sheet
(--dump-textures, texture_study.rs: nearest, bilinear, MetalFX 2x, MetalFX 4x, each 4 times the
texture's size, 8 pixels apart) and lays the four crops side by side, 8 pixels apart.

Usage: python3 -I Tools/Analysis/Scripts/TextureSheetCrop.py SHEET.bmp OUT.bmp TEXWIDTH X Y W H
TEXWIDTH is the texture's width in texels; X Y W H are texels of the texture (top-left origin).
The sheet is a 24-bit BMP (sips -s format bmp from the PNG).
"""
import struct
import sys

SCALE, GAP, PANELS = 4, 8, 4


def read_bmp(path):
    data = open(path, "rb").read()
    offset = struct.unpack_from("<I", data, 10)[0]
    w, h = struct.unpack_from("<ii", data, 18)
    bits = struct.unpack_from("<H", data, 28)[0]
    bpp = bits // 8
    row = (w * bpp + 3) & ~3
    top_down = h < 0
    h = abs(h)
    pixels = []
    for y in range(h):
        src = y if top_down else h - 1 - y
        start = offset + src * row
        line = data[start:start + w * bpp]
        pixels.append(b"".join(line[i:i + 3] for i in range(0, w * bpp, bpp)))
    return w, h, pixels


def write_bmp(path, w, h, rows):
    row = (w * 3 + 3) & ~3
    out = bytearray(b"BM" + struct.pack("<IHHI", 54 + row * h, 0, 0, 54))
    out += struct.pack("<IiiHHIIiiII", 40, w, h, 1, 24, 0, row * h, 2835, 2835, 0, 0)
    for line in reversed(rows):
        out += line + bytes(row - len(line))
    open(path, "wb").write(out)


def main():
    sheet, dst = sys.argv[1], sys.argv[2]
    tw, x, y, w, h = (int(v) for v in sys.argv[3:8])
    _, _, pixels = read_bmp(sheet)
    pw = tw * SCALE
    cw, ch = w * SCALE, h * SCALE
    out_w = PANELS * cw + (PANELS - 1) * GAP
    rows = []
    for r in range(ch):
        line = bytearray()
        for p in range(PANELS):
            left = p * (pw + GAP) + x * SCALE
            line += pixels[y * SCALE + r][left * 3:(left + cw) * 3]
            if p < PANELS - 1:
                line += bytes(GAP * 3)
        rows.append(bytes(line))
    write_bmp(dst, out_w, ch, rows)


main()

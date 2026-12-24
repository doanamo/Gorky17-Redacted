#!/usr/bin/env python3
"""PrintTextureDump.py: a texture saved by `--dump-textures` (texture_study.rs) as text: its alpha
map ('#' opaque, '+' partly, '.' clear) and the colour of every texel, row by row.

Usage: python3 -I PrintTextureDump.py FOLDER/tex_NNN
Reads tex_NNN_orig.bmp (the colours) and tex_NNN_sheet.bmp (the alpha: the second row's first
panel, the texture at 4 times its size, nearest). For looking at small textures such as the facing
arrow (tex_029 in the BattleFacing.txt repro, Runtime/Motion.md "The facing arrows").
"""
import struct
import sys


def read_bmp(path):
    d = open(path, "rb").read()
    off = struct.unpack_from("<I", d, 10)[0]
    w, h = struct.unpack_from("<ii", d, 18)
    bpp = struct.unpack_from("<H", d, 28)[0] // 8
    stride = (w * bpp + 3) & ~3
    rows = []
    for y in range(abs(h)):
        sy = abs(h) - 1 - y if h > 0 else y
        r = d[off + sy * stride: off + sy * stride + w * bpp]
        rows.append([(r[x * bpp + 2], r[x * bpp + 1], r[x * bpp]) for x in range(w)])
    return rows


base = sys.argv[1]
colour = read_bmp(base + "_orig.bmp")
sheet = read_bmp(base + "_sheet.bmp")
h, w = len(colour), len(colour[0])
top = 4 * h + 8  # the alpha row: below the first row and an 8-pixel gap
alpha = [[sheet[top + 4 * y + 2][4 * x + 2][0] for x in range(w)] for y in range(h)]
print(f"{w}x{h}")
for y in range(h):
    print("".join("#" if a > 200 else "+" if a > 40 else "." for a in alpha[y]))
print("colours (x,y: r g b a) of the opaque texels:")
for y in range(h):
    print(f"{y:2}: " + " ".join(f"{colour[y][x][0]:3},{colour[y][x][1]:3},{colour[y][x][2]:3}" if alpha[y][x] > 40 else "    .      " for x in range(w)))

"""Black levels in a texture study sheet (--dump-textures, texture_study.rs): where the nearest
panel (the game's texels) is exactly black, what the bilinear, MetalFX 2x and MetalFX 4x panels
hold there. Textures drawn with additive or screen blending are transparent where black, so
anything above 0 there shows as a faint box.

Usage: python3 -I Tools/Analysis/Scripts/SheetBlackLevels.py SHEET.bmp TEXWIDTH
Prints, per panel: the share of those pixels not black, their largest and mean channel value.
"""
import struct
import sys

SCALE, GAP = 4, 8


def main():
    data = open(sys.argv[1], "rb").read()
    tw = int(sys.argv[2])
    offset = struct.unpack_from("<I", data, 10)[0]
    w, h = struct.unpack_from("<ii", data, 18)
    bpp = struct.unpack_from("<H", data, 28)[0] // 8
    row = (w * bpp + 3) & ~3
    pw = tw * SCALE
    rows = range(abs(h)) if h > 0 else range(abs(h))
    stats = {p: [0, 0, 0, 0] for p in (1, 2, 3)}  # count, nonblack, max, sum
    for y in rows:
        line = data[offset + y * row: offset + y * row + w * bpp]
        for x in range(pw):
            base = line[x * bpp: x * bpp + 3]
            if base != b"\0\0\0":
                continue
            for p in (1, 2, 3):
                px = line[(p * (pw + GAP) + x) * bpp: (p * (pw + GAP) + x) * bpp + 3]
                s = stats[p]
                s[0] += 1
                m = max(px)
                if m:
                    s[1] += 1
                s[2] = max(s[2], m)
                s[3] += sum(px) / 3
    for p, name in ((1, "bilinear"), (2, "metalfx 2x"), (3, "metalfx 4x")):
        n, nonblack, largest, total = stats[p]
        if n:
            print(f"{name:11} black texels {n}: not black {100 * nonblack / n:.1f}%, largest {largest}, mean {total / n:.2f}")


main()

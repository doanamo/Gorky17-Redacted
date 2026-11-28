"""Checks a saved full-resolution twin (`frame_NNNNNN_full.bmp`, --save-screens on Metal) against
its 640-wide game picture (`frame_NNNNNN.bmp`) scaled the way the twin paints it (direct3d/renderer.rs,
`filtered`: sharp bilinear). Pixels the GPU drew (3D) differ by design, so use it on screens the
game draws alone (the inventory). A pixel off by more than THRESHOLD in a channel is a stale
twin pixel: the painting missed it (a fringe left behind).

Usage: python3 -I Tools/Analysis/Scripts/CheckTwin.py SMALL.bmp FULL.bmp [THRESHOLD (default 24)] [X Y W H [LIST]]
X Y W H: only that rectangle of the game picture. LIST: a file for every stale twin pixel ("x y",
one a line), to compare two frames with `comm` (the ones stale since an earlier frame are the
trail). Prints "RESULT stale N box x1 y1 x2 y2" (game pixels) and up to 10 examples.
"""
import math
import struct
import sys


def read(path):
    data = open(path, "rb").read()
    offset, = struct.unpack_from("<I", data, 10)
    w, h = struct.unpack_from("<ii", data, 18)
    bits, = struct.unpack_from("<H", data, 28)
    step = bits // 8
    row = (w * step + 3) & ~3
    h = abs(h)
    rows = []
    for y in range(h):
        start = offset + (h - 1 - y) * row
        line = data[start:start + w * step]
        rows.append([(line[x * step + 2], line[x * step + 1], line[x * step]) for x in range(w)])
    return w, h, rows


def main():
    gw, gh, game = read(sys.argv[1])
    tw, th, twin = read(sys.argv[2])
    threshold = int(sys.argv[3]) if len(sys.argv) > 3 else 24
    x0, y0, w, h = map(int, sys.argv[4:8]) if len(sys.argv) > 7 else (0, 0, gw, gh)
    listing = open(sys.argv[8], "w") if len(sys.argv) > 8 else None
    # The twin covers the surface's columns, which in widescreen are more than the saved
    # picture's (the frame's active width): the columns follow from the twin's own scale.
    sy = th / gh
    sx = tw / round(tw / sy)
    prescale = max(1, math.floor(min(sx, sy)))
    rng = 0.5 - 0.5 / prescale

    def color(x, y):
        return game[min(max(y, 0), gh - 1)][min(max(x, 0), gw - 1)]

    def filtered(tx, ty):
        out = []
        coords = []
        for v in (tx, ty):
            d = v - math.floor(v) - 0.5
            t = math.floor(v) + (d - min(max(d, -rng), rng)) * prescale
            i = math.floor(t)
            coords.append((i, t - i))
        (ix, wx), (iy, wy) = coords
        a, b, c, d = color(ix, iy), color(ix + 1, iy), color(ix, iy + 1), color(ix + 1, iy + 1)
        for k in range(3):
            top = a[k] + (b[k] - a[k]) * wx
            bottom = c[k] + (d[k] - c[k]) * wx
            out.append(top + (bottom - top) * wy)
        return out

    stale, box, examples = 0, [gw, gh, -1, -1], []
    for py in range(math.floor(y0 * sy), min(th, math.ceil((y0 + h) * sy))):
        for px in range(math.floor(x0 * sx), min(tw, math.ceil((x0 + w) * sx))):
            tx, ty = (px + 0.5) / sx, (py + 0.5) / sy
            want = filtered(tx, ty)
            got = twin[py][px]
            off = max(abs(g - e) for g, e in zip(got, want))
            if off > threshold:
                stale += 1
                gx, gy = int(tx), int(ty)
                box = [min(box[0], gx), min(box[1], gy), max(box[2], gx), max(box[3], gy)]
                if len(examples) < 10:
                    examples.append(f"  twin {px},{py} (game {gx},{gy}): {got} want {[round(v) for v in want]}")
                if listing:
                    listing.write(f"{px} {py}\n")
    print("\n".join(examples))
    print(f"RESULT stale {stale} box {' '.join(map(str, box))}")


main()

#!/usr/bin/env python3
"""How dark the game's shadows are, against the shadow maps' pass (Source/Runtime/RESULTS.md,
"Shadow maps: the study", step 3).

Reads two 24-bit BMPs of the same frame: GAME (the game's shadows) and OURS (the shadow maps'
pass, with STRENGTH), and NONE (the same frame without any shadow). Over the pixels where the
game's frame is darker than NONE by more than 5% (the game's shadow), prints the median of
GAME / NONE: the factor the game's shadow multiplies the picture by; and the same of OURS / NONE
over the pixels where ours is darker than NONE by more than 5%. Then how far the two shadows
overlap (pixels shadowed in both, in the game's only, in ours only).

With OUT.bmp, also a picture of the overlap over NONE in grey: both green, the game's only red,
ours only blue.

Usage: python3 -I ShadowDarkness.py GAME.bmp OURS.bmp NONE.bmp [OUT.bmp]
"""
import struct
import sys


def read(path):
    data = open(path, "rb").read()
    read.header = data
    offset = struct.unpack_from("<I", data, 10)[0]
    w, h = struct.unpack_from("<ii", data, 18)
    row = (w * 3 + 3) & ~3
    return w, abs(h), [sum(data[offset + y * row + x * 3: offset + y * row + x * 3 + 3]) for y in range(abs(h)) for x in range(w)]


def factors(a, none):
    out = [p / n for p, n in zip(a, none) if n > 60 and p < 0.95 * n]
    out.sort()
    return len(out), out[len(out) // 2] if out else 0.0


def main():
    _, _, game = read(sys.argv[1])
    _, _, ours = read(sys.argv[2])
    _, _, none = read(sys.argv[3])
    for name, picture in (("game", game), ("ours", ours)):
        n, f = factors(picture, none)
        print(f"RESULT {name}: {n} shadowed pixels, median factor {f:.3f}")
    # Where the two shadows lie: the game's shadow pixels also shadowed in ours, and the reverse.
    shade = lambda p, n: n > 60 and p < 0.95 * n
    g = [shade(p, n) for p, n in zip(game, none)]
    o = [shade(p, n) for p, n in zip(ours, none)]
    both = sum(a and b for a, b in zip(g, o))
    print(f"RESULT overlap: both {both}, game only {sum(g) - both}, ours only {sum(o) - both}")
    if len(sys.argv) > 4:
        data = bytearray(open(sys.argv[3], "rb").read())
        offset = struct.unpack_from("<I", data, 10)[0]
        w, h = struct.unpack_from("<ii", data, 18)
        row = (w * 3 + 3) & ~3
        for i, (a, b, n) in enumerate(zip(g, o, none)):
            y, x = divmod(i, w)
            at = offset + y * row + x * 3
            grey = n // 6
            colour = (grey, grey, grey) if not (a or b) else ((60, 200, 60) if a and b else ((40, 40, 220) if a else (220, 60, 40)))
            data[at:at + 3] = bytes(colour)  # BMP: blue, green, red
        open(sys.argv[4], "wb").write(data)


if __name__ == "__main__":
    main()

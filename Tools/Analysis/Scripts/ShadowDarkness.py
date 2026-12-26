#!/usr/bin/env python3
"""How dark the game's shadows are, against the shadow maps' pass (Runtime/Light.md,
"Shadow maps", step 3).

Reads three PNG or BMP images of the same frame: GAME (the game's shadows), OURS (the shadow
maps' pass, with STRENGTH), and NONE (the same frame without any shadow). Over the pixels where
the game's frame is darker than NONE by more than 5% (the game's shadow), prints the median of
GAME / NONE: the factor the game's shadow multiplies the picture by; and the same of OURS / NONE
over the pixels where ours is darker than NONE by more than 5%. Then how far the two shadows
overlap (pixels shadowed in both, in the game's only, in ours only).

With OUT.png (or OUT.bmp), also a picture of the overlap over NONE in grey: both green, the
game's only red, ours only blue.

Usage: python3 -I ShadowDarkness.py GAME.png OURS.png NONE.png [OUT.png]
"""
import sys

sys.path.insert(0, __file__.rsplit("/", 1)[0])
from ImageIo import read_image, write_image  # noqa: E402


def read(path):
    w, h, rows = read_image(path)
    return w, h, [row[x * 3] + row[x * 3 + 1] + row[x * 3 + 2] for row in rows for x in range(w)]


def factors(a, none):
    out = [p / n for p, n in zip(a, none) if n > 60 and p < 0.95 * n]
    out.sort()
    return len(out), out[len(out) // 2] if out else 0.0


def main():
    _, _, game = read(sys.argv[1])
    _, _, ours = read(sys.argv[2])
    w, h, none = read(sys.argv[3])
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
        out_rows = []
        for y in range(h):
            line = bytearray()
            base = y * w
            for x in range(w):
                a, b, n = g[base + x], o[base + x], none[base + x]
                grey = n // 6
                colour = (grey, grey, grey) if not (a or b) else ((60, 200, 60) if a and b else ((220, 40, 40) if a else (40, 60, 220)))
                line.extend(colour)
            out_rows.append(bytes(line))
        write_image(sys.argv[4], w, h, out_rows)


if __name__ == "__main__":
    main()

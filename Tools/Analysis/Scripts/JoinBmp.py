"""Joins PNG or BMP files of the same height side by side, with a 4-pixel white gap between them.

Usage: python3 -I Tools/Analysis/Scripts/JoinBmp.py [--zoom N] OUT.png IN1.png IN2.png ...
--zoom N: each picture enlarged N times first, by repeating pixels (no smoothing), to see single
pixels. Writes PNG for `.png` paths, else 24-bit BMP.
"""
import sys

sys.path.insert(0, __file__.rsplit("/", 1)[0])
from ImageIo import read_image, write_image  # noqa: E402


def main():
    args = sys.argv[1:]
    zoom = 1
    if args[0] == "--zoom":
        zoom, args = int(args[1]), args[2:]
    out, ins = args[0], [read_image(p) for p in args[1:]]
    if zoom > 1:
        def big(pic):
            w, h, rows = pic
            wide = [b"".join(r[3 * x:3 * x + 3] * zoom for x in range(w)) for r in rows]
            return w * zoom, h * zoom, [r for r in wide for _ in range(zoom)]
        ins = [big(i) for i in ins]
    h = ins[0][1]
    assert all(i[1] == h for i in ins), "all the same height"
    gap = b"\xff" * 3 * 4
    rows = [gap.join(i[2][y] for i in ins) for y in range(h)]
    write_image(out, len(rows[0]) // 3, h, rows)


if __name__ == "__main__":
    main()

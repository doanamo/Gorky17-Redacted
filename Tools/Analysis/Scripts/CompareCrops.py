"""Side-by-side crops of pictures of different sizes that show the same scene (the video
layer's study: MetalFX's input and output, and filters tried on the input). Each picture is a
PNG or BMP (read only); a region given as fractions of the video's rectangle is cut from each,
enlarged to a common size with plain pixel blocks (nearest neighbour, so no filter of this
script's own blurs or sharpens anything), and the crops are put next to each other in one image
(`.png` writes PNG, else 24-bit BMP), with a 4-pixel white gap between them.

Usage: python3 -I Tools/Analysis/Scripts/CompareCrops.py OUT.png X Y W H SIZE PICTURE[@TOP,HEIGHT] ...
  X Y W H: the region, fractions (0-1) of the video's rectangle, e.g. 0.3 0.25 0.33 0.4
  SIZE: each crop's width in the output, in pixels (its height follows the region's shape)
  PICTURE@TOP,HEIGHT: where the video's rectangle is in that picture (rows); without it the
  whole picture is the video (MetalFX's input).
"""
import sys

sys.path.insert(0, __file__.rsplit("/", 1)[0])
from ImageIo import read_image, write_image  # noqa: E402


def main():
    args = sys.argv[1:]
    if len(args) < 7:
        sys.exit(__doc__)
    out = args[0]
    x, y, w, h = (float(v) for v in args[1:5])
    size = int(args[5])
    crops = []
    for spec in args[6:]:
        path, _, place = spec.partition("@")
        pw, ph, rows = read_image(path)
        top, vh = (int(v) for v in place.split(",")) if place else (0, ph)
        cw, ch = size, round(size * (h * vh) / (w * pw))
        crop = []
        for r in range(ch):
            sy = min(ph - 1, top + int((y + h * (r + 0.5) / ch) * vh))
            src = rows[sy]
            line = bytearray()
            for c in range(cw):
                sx = min(pw - 1, int((x + w * (c + 0.5) / cw) * pw))
                line += src[3 * sx:3 * sx + 3]
            crop.append(bytes(line))
        crops.append(crop)
        print(f"{path}: {pw}x{ph}, video rows {top}-{top + vh}, crop {round(w * pw)}x{round(h * vh)} pixels")
    ch = min(len(c) for c in crops)
    gap = b"\xff" * 12
    rows = [gap.join(c[r] for c in crops) for r in range(ch)]
    write_image(out, len(rows[0]) // 3, ch, rows)
    print(f"RESULT {out}: {len(crops)} crops of {size}x{ch}")


if __name__ == "__main__":
    main()

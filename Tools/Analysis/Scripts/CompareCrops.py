"""Side-by-side crops of pictures of different sizes that show the same scene (the video
layer's study: MetalFX's input and output, and filters tried on the input). Each picture is a
24-bit BMP (read only); a region given as fractions of the video's rectangle is cut from each,
enlarged to a common size with plain pixel blocks (nearest neighbour, so no filter of this
script's own blurs or sharpens anything), and the crops are put next to each other in one BMP
(`sips -s format png` turns it into PNG), with a 4-pixel white gap between them.

Usage: python3 -I Tools/Analysis/Scripts/CompareCrops.py OUT.bmp X Y W H SIZE PICTURE[@TOP,HEIGHT] ...
  X Y W H: the region, fractions (0-1) of the video's rectangle, e.g. 0.3 0.25 0.33 0.4
  SIZE: each crop's width in the output, in pixels (its height follows the region's shape)
  PICTURE@TOP,HEIGHT: where the video's rectangle is in that picture (rows); without it the
  whole picture is the video (MetalFX's input).
"""
import struct
import sys


def read_bmp(path):
    with open(path, "rb") as f:
        data = f.read()
    offset = struct.unpack_from("<I", data, 10)[0]
    width, height = struct.unpack_from("<ii", data, 18)
    if struct.unpack_from("<H", data, 28)[0] != 24:
        raise SystemExit(f"{path}: not a 24-bit BMP")
    row = (width * 3 + 3) & ~3
    h = abs(height)
    rows = [data[offset + (r if height < 0 else h - 1 - r) * row:][:width * 3] for r in range(h)]
    return width, h, rows


def write_bmp(path, width, height, rows):
    row = (width * 3 + 3) & ~3
    out = bytearray(b"BM" + struct.pack("<IHHI", 54 + row * height, 0, 0, 54))
    out += struct.pack("<IiiHHIIiiII", 40, width, height, 1, 24, 0, row * height, 2835, 2835, 0, 0)
    for r in range(height - 1, -1, -1):
        out += rows[r] + bytes(row - width * 3)
    with open(path, "wb") as f:
        f.write(out)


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
        pw, ph, rows = read_bmp(path)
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
    write_bmp(out, len(rows[0]) // 3, ch, rows)
    print(f"RESULT {out}: {len(crops)} crops of {size}x{ch}")


if __name__ == "__main__":
    main()

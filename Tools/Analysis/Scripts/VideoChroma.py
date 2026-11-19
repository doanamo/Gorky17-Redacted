"""Is the cinematics' grain also in the colour? For the video layer's denoise: if the colour
planes carry grain of their own, filtering them harder than the brightness would help cheaply.
Reads a luma dump (`--dump-video FILE OUT`, see VideoFields.py) and a colour dump of the same
video (`--dump-video FILE OUT --chroma`: a line `width height count` of the colour planes, then
per picture an 8-byte little-endian f64 time and the U plane, then the V plane, each width x
height bytes: the decoder's own values, half the luma's size each way).

For about 200 pairs of consecutive pictures, every 2nd colour sample (and the luma 2x2 block
it covers): counted are samples that are dark (the block's luma mean under 48) and still (the
3x3 mean of the plane changed by under 2 levels). For luma (per 2x2 block mean, so on the same
grid), U and V it prints:
  - grain: the mean |sample - its 3x3 mean|;
  - flicker: the mean change of that from one picture to the next.

Usage: python3 -I Tools/Analysis/Scripts/VideoChroma.py LUMA_DUMP CHROMA_DUMP
"""
import struct
import sys

sys.path.insert(0, __file__.rsplit("/", 1)[0])
import VideoFields  # noqa: E402


def read_chroma(path):
    with open(path, "rb") as f:
        data = f.read()
    end = data.index(b"\n")
    width, height, count = (int(v) for v in data[:end].split())
    size = width * height
    pictures = []
    at = end + 1
    for _ in range(count):
        (t,) = struct.unpack_from("<d", data, at)
        pictures.append((t, data[at + 8:at + 8 + size], data[at + 8 + size:at + 8 + 2 * size]))
        at += 8 + 2 * size
    return width, height, pictures


def parts(width, plane, points):
    lows, highs = [], []
    for o in points:
        s = 0
        for k in (o - width, o, o + width):
            s += plane[k - 1] + plane[k] + plane[k + 1]
        lows.append(s / 9)
        highs.append(plane[o] - s / 9)
    return lows, highs


def main():
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    lw, lh, lumas = VideoFields.read_dump(sys.argv[1])
    cw, ch, colours = read_chroma(sys.argv[2])
    if (cw, ch, len(colours)) != (lw // 2, lh // 2, len(lumas)):
        sys.exit("the dumps are not of the same video")
    # The luma per 2x2 block: on the colour planes' grid.
    def block_luma(y):
        return bytes(round((y[2 * r * lw + 2 * c] + y[2 * r * lw + 2 * c + 1] + y[(2 * r + 1) * lw + 2 * c] + y[(2 * r + 1) * lw + 2 * c + 1]) / 4) for r in range(ch) for c in range(cw))
    points = [r * cw + c for r in range(1, ch - 1, 2) for c in range(1, cw - 1, 2)]
    step = max(1, (len(lumas) - 1) // 200)
    stats = {name: [0.0, 0.0, 0] for name in ("luma", "U", "V")}
    for k in range(1, len(lumas), step):
        before = {"luma": block_luma(lumas[k - 1][1]), "U": colours[k - 1][1], "V": colours[k - 1][2]}
        now = {"luma": block_luma(lumas[k][1]), "U": colours[k][1], "V": colours[k][2]}
        dark = [now["luma"][o] < 48 for o in points]
        for name in stats:
            l0, h0 = parts(cw, before[name], points)
            l1, h1 = parts(cw, now[name], points)
            s = stats[name]
            for d, a, b, ha, hb in zip(dark, l0, l1, h0, h1):
                if d and abs(b - a) < 2:
                    s[0] += abs(hb)
                    s[1] += abs(hb - ha)
                    s[2] += 1
    name = sys.argv[1].rsplit("/", 1)[-1]
    text = "; ".join(f"{n} grain {g / max(c, 1):.2f}, flicker {f / max(c, 1):.2f}" for n, (g, f, c) in stats.items())
    print(f"RESULT {name}: dark still samples {stats['luma'][2]} (luma); {text}")


if __name__ == "__main__":
    main()

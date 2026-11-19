"""How much does a video's fine grain flicker in dark, still areas? For the video layer's
denoise (the user: the zigzag looks like TV static in dark scenes). Reads a luma dump
(`--dump-video FILE OUT [--processed]`, see VideoFields.py), takes about 200 pairs of
consecutive pictures spread over the video, and for every 3rd pixel computes its high-pass
part (luma minus its 3x3 mean) and its low-pass part (the 3x3 mean). Counted are pixels that
are dark (low-pass under 48) and still (low-pass changed by under 2 levels: no motion). For
them it prints:
  - grain: the mean |high-pass| (what MetalFX sharpens into zigzags);
  - flicker: the mean change of the high-pass part from one picture to the next (the static).
  - coarse flicker: over all dark pixels (still or not), the median change of the low-pass
    part from one picture to the next: blotches of grain bigger than a pixel that brighten and
    darken (motion is rare enough not to move the median).
A denoise should bring both down; motion is excluded, so smearing doesn't count as a gain
(check moving scenes by eye).

Usage: python3 -I Tools/Analysis/Scripts/VideoFlicker.py DUMP [...]
"""
import sys

sys.path.insert(0, __file__.rsplit("/", 1)[0])
import VideoFields  # noqa: E402


def parts(width, height, y, points):
    lows, highs = [], []
    for o in points:
        s = 0
        for k in (o - width, o, o + width):
            s += y[k - 1] + y[k] + y[k + 1]
        lows.append(s / 9)
        highs.append(y[o] - s / 9)
    return lows, highs


def main():
    for path in sys.argv[1:] or sys.exit(__doc__):
        width, height, pictures = VideoFields.read_dump(path)
        points = [r * width + c for r in range(1, height - 1, 3) for c in range(1, width - 1, 3)]
        step = max(1, (len(pictures) - 1) // 200)
        grain = flicker = 0.0
        n = 0
        coarse = []
        for k in range(1, len(pictures), step):
            l0, h0 = parts(width, height, pictures[k - 1][1], points)
            l1, h1 = parts(width, height, pictures[k][1], points)
            for a, b, ha, hb in zip(l0, l1, h0, h1):
                if b < 48:
                    coarse.append(abs(b - a))
                if b < 48 and abs(b - a) < 2:
                    grain += abs(hb)
                    flicker += abs(hb - ha)
                    n += 1
        name = "/".join(path.rsplit("/", 2)[-2:])
        print(f"RESULT {name}: dark still pixels {n}, grain {grain / max(n, 1):.2f}, flicker {flicker / max(n, 1):.2f}, coarse flicker {sorted(coarse)[len(coarse) // 2] if coarse else 0:.2f}")


if __name__ == "__main__":
    main()

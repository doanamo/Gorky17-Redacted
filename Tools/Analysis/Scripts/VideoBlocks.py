"""Do the compression's 8x8 blocks show? The cinematics are MS-MPEG-4 (msmpeg4v3: 8x8 DCT
blocks, no deblocking filter), so at low bitrate each block's edge may be a small step, which
MetalFX would sharpen into a visible grid. Reads luma dumps (`--dump-video FILE OUT`, raw, or
with `--processed`: after the video layer's denoise; see VideoFields.py).

For about 200 pictures spread over the video, every pair of neighbouring pixels across a
column (x, x+1) and across a row (y, y+1) is counted by where it lies in the 8x8 grid: on a
block edge (x % 8 == 7) or inside (x % 8 in 1..5, away from the edge). Only pairs in flat
areas count (the 4 pixels on each side of the pair along the line differ by at most 6 levels
from their own mean: no real edge), split into dark (pair mean under 48) and bright. For each
it prints the mean |step| at block edges, inside, and their ratio: about 1 means no blocking;
above 1, the grid shows.

Usage: python3 -I Tools/Analysis/Scripts/VideoBlocks.py DUMP [...]
"""
import sys

sys.path.insert(0, __file__.rsplit("/", 1)[0])
import VideoFields  # noqa: E402


def flat(values):
    m = sum(values) / len(values)
    return max(abs(v - m) for v in values) <= 6


def measure(width, height, pictures):
    # stats[direction][dark][edge] = [sum, count]
    stats = {d: {k: {e: [0, 0] for e in (True, False)} for k in (True, False)} for d in ("across", "down")}
    step = max(1, len(pictures) // 200)
    for k in range(0, len(pictures), step):
        y = pictures[k][1]
        for r in range(0, height, 2):
            row = r * width
            for x in range(3, width - 5):
                pos = x % 8
                edge = pos == 7
                if not edge and not 1 <= pos <= 5:
                    continue
                a, b = y[row + x], y[row + x + 1]
                if not (flat(y[row + x - 3:row + x + 1]) and flat(y[row + x + 1:row + x + 5])):
                    continue
                s = stats["across"][(a + b) / 2 < 48][edge]
                s[0] += abs(b - a)
                s[1] += 1
        for x in range(0, width, 2):
            for r in range(3, height - 5):
                pos = r % 8
                edge = pos == 7
                if not edge and not 1 <= pos <= 5:
                    continue
                col = [y[(r + i) * width + x] for i in range(-3, 5)]
                if not (flat(col[:4]) and flat(col[4:])):
                    continue
                a, b = col[3], col[4]
                s = stats["down"][(a + b) / 2 < 48][edge]
                s[0] += abs(b - a)
                s[1] += 1
    return stats


def main():
    if len(sys.argv) < 2:
        sys.exit(__doc__)
    for path in sys.argv[1:]:
        width, height, pictures = VideoFields.read_dump(path)
        stats = measure(width, height, pictures)
        parts = []
        for d in ("across", "down"):
            for dark, label in ((True, "dark"), (False, "bright")):
                (es, en), (is_, in_) = stats[d][dark][True], stats[d][dark][False]
                e, i = es / max(en, 1), is_ / max(in_, 1)
                parts.append(f"{d} {label} edge {e:.2f}, inside {i:.2f}, ratio {e / max(i, 1e-9):.2f}")
        name = "/".join(path.rsplit("/", 2)[-2:])
        print(f"RESULT {name}: " + "; ".join(parts))


if __name__ == "__main__":
    main()

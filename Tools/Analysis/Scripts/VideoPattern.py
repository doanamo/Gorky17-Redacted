"""Is the cinematics' fine grain a fixed pattern? Reads a luma dump (`--dump-video`, see
VideoFields.py) and measures the picture's finest detail: each pixel minus the mean of its
3x3 neighbourhood (the high-pass part, where a one-pixel pattern lives).

  - spectrum: the mean size of the alternating parts across (every other column:
    p0 - p1 + p2 - p3 ..., per 8 pixels) and down (every other row), over all pictures, and
    the mean neighbour difference for scale. A pattern that alternates column by column shows
    as an alternating part across well above the one down;
  - fixed: the high-pass part averaged per pixel over all pictures that aren't nearly black.
    Moving scenery averages out; a pattern fixed on the screen (from the encoder, or dither
    burned into the source) stays. "kept" = the average's size / the single pictures' size
    (near 0: no fixed pattern; near 1: all of the grain is fixed). The average is the pattern
    estimate that could be subtracted (`--save-pattern`).
  - per stretch: the same in 4 stretches of the video (a fixed pattern looks alike in each:
    their correlation).

Usage: python3 -I Tools/Analysis/Scripts/VideoPattern.py DUMP [--save-pattern OUT.bmp]
Prints RESULT lines; the saved pattern is grey 128 at 0, amplified 16x.
"""
import sys

sys.path.insert(0, __file__.rsplit("/", 1)[0])
import VideoFields  # noqa: E402  (read_dump, save_bmp, correlation)


def highpass(width, height, y):
    out = [0.0] * (width * height)
    for r in range(1, height - 1):
        o = r * width
        for c in range(1, width - 1):
            s = 0
            for k in (o - width, o, o + width):
                s += y[k + c - 1] + y[k + c] + y[k + c + 1]
            out[o + c] = y[o + c] - s / 9
    return out


def alternating(width, height, y):
    """Mean |alternating sum| over runs of 8 across and 8 down, and the mean neighbour difference."""
    across = down = diff = 0.0
    na = nd = 0
    for r in range(0, height - 8, 3):
        o = r * width
        for c in range(0, width - 8, 8):
            across += abs(sum(y[o + c + i] * (1 - 2 * (i & 1)) for i in range(8))) / 8
            down += abs(sum(y[o + i * width + c] * (1 - 2 * (i & 1)) for i in range(8))) / 8
            diff += abs(y[o + c + 1] - y[o + c])
            na += 1
    return across / na, down / na, diff / na


def main():
    args = sys.argv[1:]
    if not args:
        sys.exit(__doc__)
    width, height, pictures = VideoFields.read_dump(args[0])
    name = args[0].rsplit("/", 1)[-1]
    lit = [y for _, y in pictures if sum(y[::101]) / len(y[::101]) > 12]
    step = max(1, len(lit) // 120)
    used = lit[::step]
    a = d = n = 0.0
    for y in used[::4]:
        x = alternating(width, height, y)
        a, d, n = a + x[0], d + x[1], n + x[2]
    k = len(used[::4])
    print(f"RESULT {name}: alternating across {a / k:.2f}, down {d / k:.2f}, neighbour difference {n / k:.2f}")
    total = [0.0] * (width * height)
    stretches = [[0.0] * (width * height) for _ in range(4)]
    single = 0.0
    for i, y in enumerate(used):
        h = highpass(width, height, y)
        single += sum(abs(v) for v in h[::7]) / len(h[::7])
        part = stretches[min(3, i * 4 // len(used))]
        for j, v in enumerate(h):
            total[j] += v
            part[j] += v
    mean = [v / len(used) for v in total]
    size = sum(abs(v) for v in mean[::7]) / len(mean[::7])
    single /= len(used)
    print(f"RESULT {name}: {len(used)} pictures; high-pass size single {single:.2f}, averaged {size:.2f}, kept {size / single:.2f}")
    sample = [s[::5] for s in stretches]
    cors = [VideoFields.correlation(sample[i], sample[j]) for i in range(4) for j in range(i + 1, 4)]
    print(f"RESULT {name}: stretches alike: correlation min {min(cors):.2f}, mean {sum(cors) / len(cors):.2f}")
    if "--save-pattern" in args:
        out = args[args.index("--save-pattern") + 1]
        VideoFields.save_bmp(out, width, height, bytes(max(0, min(255, round(128 + 16 * v))) for v in mean))


if __name__ == "__main__":
    main()

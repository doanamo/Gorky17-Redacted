"""Is there a dither weave in a video's pictures? Reads a luma dump (`--dump-video FILE OUT
[--processed]`, see VideoFields.py), takes 16x16 blocks spread over the given pictures (Hann
window) and prints the median strength of each wave in them: across (columns: 0-8 cycles in 16
pixels) by down (rows: -7 to 8). A picture's own detail falls off smoothly away from 0, 0; a
4x4 ordered dither stands out as sharp peaks at 4 or 8 across with 4 down. The RESULT line
gives the strongest of those peaks and the mean strength of the waves two steps from it (the
window spreads a wave over the steps next to it), about the same when there is no weave.

Usage: python3 -I Tools/Analysis/Scripts/VideoSpectrum.py DUMP PICTURE [PICTURE ...]
"""
import cmath
import math
import sys

sys.path.insert(0, __file__.rsplit("/", 1)[0])
import VideoFields  # noqa: E402

N = 16


def main():
    if len(sys.argv) < 3:
        sys.exit(__doc__)
    width, height, pictures = VideoFields.read_dump(sys.argv[1])
    turn = [[cmath.exp(-2j * math.pi * k * n / N) for n in range(N)] for k in range(N)]
    window = [0.5 - 0.5 * math.cos(2 * math.pi * (n + 0.5) / N) for n in range(N)]
    sizes = {(kx, ky): [] for kx in range(N // 2 + 1) for ky in range(N)}
    for picture in sys.argv[2:]:
        y = pictures[int(picture)][1]
        for top in range(4, height - N, 24):
            for left in range(4, width - N, 48):
                block = [y[(top + r) * width + left:][:N] for r in range(N)]
                mean = sum(map(sum, block)) / N / N
                rows = [[window[r] * sum((v - mean) * window[x] * turn[kx][x] for x, v in enumerate(row))
                         for kx in range(N // 2 + 1)] for r, row in enumerate(block)]
                for (kx, ky), out in sizes.items():
                    out.append(abs(sum(rows[r][kx] * turn[ky][r] for r in range(N))))
    median = {k: sorted(v)[len(v) // 2] for k, v in sizes.items()}
    print("down\\across" + "".join(f"{kx:7d}" for kx in range(N // 2 + 1)))
    for ky in list(range(N // 2 + 1, N)) + list(range(N // 2 + 1)):
        print(f"{ky if ky <= N // 2 else ky - N:11d}" + "".join(f"{median[kx, ky]:7.1f}" for kx in range(N // 2 + 1)))
    kx, ky = max([(4, 4), (4, 12), (8, 4)], key=lambda k: median[k])
    around = [median[kx, (ky + 2) % N], median[kx, ky - 2], median[kx - 2, ky]]
    print(f"RESULT {sys.argv[1].rsplit('/', 1)[-1]}: weave {median[kx, ky]:.1f}, around it {sum(around) / 3:.1f}")


if __name__ == "__main__":
    main()

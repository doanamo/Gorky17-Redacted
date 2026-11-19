"""How much fine detail is left in a picture, by brightness? For the video layer's study: the
grain MetalFX turns into zigzags shows in dark scenes even after denoising. Reads 24-bit BMP
pictures (read only; MetalFX's input `video_N.bmp` or anything else) and, for each pixel, its
brightness (luma, 0.299 R + 0.587 G + 0.114 B) and its high-pass part (luma minus the mean of
its 3x3 neighbourhood). Per brightness band it prints: pixels, the mean |high-pass| (fine
detail and grain), the share of pixels whose high-pass is under 1 level (flat but for
rounding), and the mean step between neighbours that differ at all (1.0: only one-level
rounding steps left, which an 8-bit picture can't avoid).

Usage: python3 -I Tools/Analysis/Scripts/VideoNoiseByLevel.py PICTURE.bmp [...]
"""
import sys

sys.path.insert(0, __file__.rsplit("/", 1)[0])
from CompareCrops import read_bmp  # noqa: E402

BANDS = ((0, 24), (24, 48), (48, 96), (96, 256))


def main():
    files = sys.argv[1:]
    if not files:
        sys.exit(__doc__)
    for path in files:
        width, height, rows = read_bmp(path)
        luma = [[0.114 * r[3 * x] + 0.587 * r[3 * x + 1] + 0.299 * r[3 * x + 2] for x in range(width)] for r in rows]
        stats = {b: [0, 0.0, 0, 0.0, 0] for b in BANDS}
        for y in range(1, height - 1, 2):
            above, row, below = luma[y - 1], luma[y], luma[y + 1]
            for x in range(1, width - 1, 2):
                v = row[x]
                mean = (sum(above[x - 1:x + 2]) + sum(row[x - 1:x + 2]) + sum(below[x - 1:x + 2])) / 9
                hp = abs(v - mean)
                step = abs(row[x + 1] - v)
                for b in BANDS:
                    if b[0] <= v < b[1]:
                        s = stats[b]
                        s[0] += 1
                        s[1] += hp
                        s[2] += hp < 1
                        if step >= 0.5:
                            s[3] += step
                            s[4] += 1
        name = "/".join(path.rsplit("/", 2)[-2:])
        parts = []
        for b in BANDS:
            n, hp, flat, steps, ns = stats[b]
            if n:
                parts.append(f"{b[0]}-{b[1] - 1}: {n} px, high-pass {hp / n:.2f}, flat {100 * flat / n:.0f}%, step {steps / max(ns, 1):.2f}")
        print(f"RESULT {name}: " + "; ".join(parts))


if __name__ == "__main__":
    main()

"""How much of the game's own lines of a line-doubled cinematic is left in the enlarged picture?
Reads pairs of pictures from ReproVideo.sh's folder (PNG or BMP, `--save-screens`):
screen_N.png, where the video is on every other row (60, 62, ... 418), and window_N.png, the
video layer at 3024x1898 (display.rs, VIDEO_WINDOW). The window is sampled at the middle of
each pixel of those rows only, so the lines between don't count, and the detail there (each
pixel's luma against its two neighbours, along the line and across the lines) compared with the
game's: 1 = all of it. The screen's includes its dither weave and RGB 565 dither, so the
denoise's work lowers it too: compare runs, not single numbers.

Usage: python3 -I Tools/Analysis/Scripts/VideoLines.py DIR N [N ...]   (N: the 6 digits)
"""
import sys

sys.path.insert(0, __file__.rsplit("/", 1)[0])
from ImageIo import read_image  # noqa: E402

WIDTH, HEIGHT, TOP = 640, 180, 60
SCALE = 3024 / WIDTH
WINDOW_TOP = 117  # the video's first row in the 3024x1898 window (fit_video)


def luma(row, x):
    return 0.299 * row[3 * x] + 0.587 * row[3 * x + 1] + 0.114 * row[3 * x + 2]


def main():
    if len(sys.argv) < 3:
        sys.exit(__doc__)
    folder = sys.argv[1]
    for n in sys.argv[2:]:
        width, _, rows = read_image(f"{folder}/screen_{n}.png")
        left = (width - WIDTH) // 2
        game = [[luma(rows[TOP + 2 * r], left + c) for c in range(WIDTH)] for r in range(HEIGHT)]
        _, _, rows = read_image(f"{folder}/window_{n}.png")
        at = [int((c + 0.5) * SCALE) for c in range(WIDTH)]
        window = [[luma(rows[WINDOW_TOP + int((2 * r + 0.5) * SCALE)], x) for x in at] for r in range(HEIGHT)]
        kept = []
        for dx, dy in ((1, 0), (0, 1)):
            both = own = 0.0
            # Not the bottom rows, which the caption covers.
            for r in range(3, HEIGHT - 14, 2):
                for c in range(4, WIDTH - 4, 3):
                    a, b = (p[r][c] - (p[r - dy][c - dx] + p[r + dy][c + dx]) / 2 for p in (game, window))
                    both += a * b
                    own += a * a
            kept.append(both / own if own else 0.0)
        print(f"RESULT {n}: detail kept along the lines {kept[0]:.2f}, across them {kept[1]:.2f}")


if __name__ == "__main__":
    main()

"""Cuts a rectangle out of a PNG or 24/32-bit BMP file (the game's saved screens) into a new PNG
(`.png`) or 24-bit BMP.

Usage: python3 -I Tools/Analysis/Scripts/CropBmp.py IN.png OUT.png X Y WIDTH HEIGHT [GAIN]
X, Y from the top-left corner, in pixels. GAIN (default 1) multiplies every colour value
(clamped to 255), to see detail in dark crops.
"""
import sys

sys.path.insert(0, __file__.rsplit("/", 1)[0])
from ImageIo import read_image, write_image  # noqa: E402


def main():
    src, dst = sys.argv[1], sys.argv[2]
    x, y, w, h = (int(v) for v in sys.argv[3:7])
    gain = float(sys.argv[7]) if len(sys.argv) > 7 else 1.0
    _, _, rows = read_image(src)
    cropped = []
    for sy in range(y, y + h):
        line = rows[sy][3 * x:3 * (x + w)]
        if gain != 1.0:
            line = bytes(min(255, int(v * gain)) for v in line)
        cropped.append(line)
    write_image(dst, w, h, cropped)


if __name__ == "__main__":
    main()

"""What does the game draw outside a line-doubled video's rows? Reads saved screens (24-bit
BMP files from `--save-screens`, read only) and, for each, counts the non-black pixels in
three bands: above the video (rows 0-59), the video's rows (60-419) and below it (420-479),
and how many of the video's odd rows (61, 63, ... 419: the lines the game leaves out) are
not black. A video drawn by the game alone has nothing above or below and black odd rows.

Usage: python3 -I Tools/Analysis/Scripts/VideoBands.py FILE.bmp [...]
Prints one line per file and a RESULT line.
"""
import struct
import sys


def read_bmp(path):
    with open(path, "rb") as f:
        data = f.read()
    offset = struct.unpack_from("<I", data, 10)[0]
    width, height = struct.unpack_from("<ii", data, 18)
    bits = struct.unpack_from("<H", data, 28)[0]
    if bits != 24:
        raise SystemExit(f"{path}: {bits} bits per pixel, expected 24")
    row = (width * 3 + 3) & ~3
    rows = []
    for r in range(abs(height)):
        src = r if height < 0 else abs(height) - 1 - r
        rows.append(data[offset + src * row:offset + src * row + width * 3])
    return width, rows


def lit(row, threshold=24):
    return sum(1 for i in range(0, len(row), 3) if max(row[i], row[i + 1], row[i + 2]) > threshold)


def main():
    files = sys.argv[1:]
    if not files:
        sys.exit(__doc__)
    totals = [0, 0, 0, 0]
    for path in files:
        width, rows = read_bmp(path)
        above = sum(lit(r) for r in rows[0:60])
        video = sum(lit(r) for r in rows[60:420])
        below = sum(lit(r) for r in rows[420:480])
        odd = sum(1 for r in range(61, 420, 2) if lit(rows[r]) > 0)
        for k, v in enumerate((above, video, below, odd)):
            totals[k] += v > 0
        print(f"{path.rsplit('/', 1)[-1]}: width {width}, lit above {above}, video {video}, below {below}, odd rows lit {odd}")
    print(f"RESULT {len(files)} screens: with something above {totals[0]}, in the video rows {totals[1]}, below {totals[2]}, with lit odd rows {totals[3]}")


if __name__ == "__main__":
    main()

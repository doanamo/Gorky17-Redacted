"""Were the cinematics' 180-row pictures made from interlaced fields? Reads a luma dump made
by `Build/gorky17 --dump-video FILE OUT` (testing/studies.rs: a line `width height count`, then per
picture an 8-byte little-endian f64 time and width x height luma bytes) and measures:

  - the picture rate (pictures per second, from the times);
  - detail across and down: the mean absolute difference between neighbouring pixels in a
    row (dx) and between neighbouring rows (dy). A picture sampled evenly both ways has
    dy close to dx; rows taken from a picture twice as tall (every other row, or a field)
    have dy well above dx (each step down is two original rows);
  - field shifts: for pairs of consecutive pictures that barely change (still shots), the
    vertical shift in rows (-0.5 .. 0.5, quarter-row steps, rows blended linearly) that
    matches the second picture to the first best. Alternating fields of one interlaced
    source would match best at +0.5 and -0.5 in turn; a progressive source at 0;
  - aliasing: for still pairs, how much the best shift beats no shift (a gain near 0 means
    nothing can be won from the neighbour pictures);
  - grain: the checkerboard part of each 2x2 block, (p00 - p01 - p10 + p11) / 4, the finest
    pattern a picture can hold (a one-pixel dither shows there); its mean size, and for the
    still pairs how alike it is in both pictures (correlation 1: a fixed pattern, which
    averaging pictures over time can't remove; near 0: noise that changes every picture).

Usage: python3 -I Tools/Analysis/Scripts/VideoFields.py DUMP [--save-pictures DIR N,N,...]
Prints RESULT lines; with --save-pictures, writes those pictures as 8-bit grey BMP files
(`sips -s format png` turns them into PNG).
"""
import struct
import sys


def read_dump(path):
    with open(path, "rb") as f:
        data = f.read()
    end = data.index(b"\n")
    width, height, count = (int(v) for v in data[:end].split())
    size = width * height
    pictures = []
    at = end + 1
    for _ in range(count):
        (t,) = struct.unpack_from("<d", data, at)
        pictures.append((t, data[at + 8:at + 8 + size]))
        at += 8 + size
    return width, height, pictures


def detail(width, height, y):
    """Mean |dx| and |dy| over the picture (every 2nd pixel, for speed)."""
    sx = sy = n = 0
    for r in range(0, height - 1, 2):
        row, below = r * width, (r + 1) * width
        for c in range(0, width - 1, 2):
            p = y[row + c]
            sx += abs(y[row + c + 1] - p)
            sy += abs(y[below + c] - p)
            n += 1
    return sx / n, sy / n


def change(width, height, a, b):
    """Mean |a - b| (every 4th pixel)."""
    s = n = 0
    for i in range(0, width * height, 4):
        s += abs(a[i] - b[i])
        n += 1
    return s / n


SHIFTS = (-0.5, -0.25, 0.0, 0.25, 0.5)


def shift_error(width, height, a, b, s):
    """Mean |b(r, c) - a(r + s, c)|, a's rows blended linearly; rows 8 .. height - 8 (every
    4th column)."""
    err = n = 0
    for r in range(8, height - 8):
        pos = r + s
        r0 = int(pos // 1)
        f = pos - r0
        o0, o1, ob = r0 * width, (r0 + 1) * width, r * width
        for c in range(0, width, 4):
            v = a[o0 + c] * (1 - f) + a[o1 + c] * f
            err += abs(b[ob + c] - v)
            n += 1
    return err / n


def checker(width, height, y):
    """The checkerboard part of every 2x2 block (every 2nd block across, for speed)."""
    out = []
    for r in range(0, height - 1, 2):
        o0, o1 = r * width, (r + 1) * width
        for c in range(0, width - 1, 4):
            out.append((y[o0 + c] - y[o0 + c + 1] - y[o1 + c] + y[o1 + c + 1]) / 4)
    return out


def correlation(a, b):
    n = len(a)
    ma, mb = sum(a) / n, sum(b) / n
    sab = sum((x - ma) * (z - mb) for x, z in zip(a, b))
    saa = sum((x - ma) ** 2 for x in a)
    sbb = sum((z - mb) ** 2 for z in b)
    return sab / (saa * sbb) ** 0.5 if saa and sbb else 0.0


def save_bmp(path, width, height, y):
    row = (width + 3) & ~3
    palette = b"".join(bytes((i, i, i, 0)) for i in range(256))
    offset = 14 + 40 + len(palette)
    size = offset + row * height
    out = bytearray(b"BM" + struct.pack("<IHHI", size, 0, 0, offset))
    out += struct.pack("<IiiHHIIiiII", 40, width, height, 1, 8, 0, row * height, 2835, 2835, 256, 0)
    out += palette
    for r in range(height - 1, -1, -1):
        out += y[r * width:(r + 1) * width] + bytes(row - width)
    with open(path, "wb") as f:
        f.write(out)


def main():
    args = sys.argv[1:]
    if not args:
        sys.exit(__doc__)
    width, height, pictures = read_dump(args[0])
    name = args[0].rsplit("/", 1)[-1]
    if "--save-pictures" in args:
        i = args.index("--save-pictures")
        folder, numbers = args[i + 1], [int(v) for v in args[i + 2].split(",")]
        for k in numbers:
            save_bmp(f"{folder}/{name}.{k}.bmp", width, height, pictures[k][1])
    times = [t for t, _ in pictures]
    rate = (len(times) - 1) / (times[-1] - times[0]) if times[-1] > times[0] else 0
    print(f"RESULT {name}: {width}x{height}, {len(pictures)} pictures, {rate:.2f} a second")

    # Detail across and down, over 20 pictures spread through the video.
    step = max(1, len(pictures) // 20)
    dx = dy = 0.0
    sample = pictures[step // 2::step][:20]
    for _, y in sample:
        a, b = detail(width, height, y)
        dx += a
        dy += b
    dx, dy = dx / len(sample), dy / len(sample)
    print(f"RESULT {name}: detail across {dx:.2f}, down {dy:.2f}, ratio down/across {dy / dx:.2f}")

    # Field shifts on still pairs: the 40 consecutive pairs with the least change (but not
    # identical, and not black).
    pairs = []
    for k in range(0, len(pictures) - 1):
        a, b = pictures[k][1], pictures[k + 1][1]
        if a == b or max(a[::97]) < 24:
            continue
        pairs.append((change(width, height, a, b), k))
    pairs.sort()
    best_counts = {s: 0 for s in SHIFTS}
    gains = []
    lines = []
    for ch, k in pairs[:40]:
        a, b = pictures[k][1], pictures[k + 1][1]
        errs = {s: shift_error(width, height, a, b, s) for s in SHIFTS}
        best = min(errs, key=errs.get)
        best_counts[best] += 1
        gains.append(errs[0.0] - errs[best])
        lines.append(f"  pair {k}/{k + 1}: change {ch:.2f}, best shift {best:+.2f}, error at 0 {errs[0.0]:.2f}, best {errs[best]:.2f}")
    for line in sorted(lines, key=lambda l: int(l.split()[1].split("/")[0])):
        print(line)
    grain = []
    alike = []
    for _, k in pairs[:40]:
        a, b = checker(width, height, pictures[k][1]), checker(width, height, pictures[k + 1][1])
        grain.append(sum(abs(v) for v in a) / len(a))
        alike.append(correlation(a, b))
    counts = ", ".join(f"{s:+.2f}: {n}" for s, n in best_counts.items())
    mean_gain = sum(gains) / len(gains) if gains else 0
    print(f"RESULT {name}: still pairs {len(gains)}, best shifts {counts}; mean gain over no shift {mean_gain:.3f}")
    if grain:
        print(f"RESULT {name}: grain (checkerboard part) mean {sum(grain) / len(grain):.2f}; alike in still pairs: correlation {sum(alike) / len(alike):.2f}")


if __name__ == "__main__":
    main()

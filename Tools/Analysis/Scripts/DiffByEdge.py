"""Where two same-size 24-bit BMPs differ, by distance from the picture's nearest edge.

Usage: python3 -I Tools/Analysis/Scripts/DiffByEdge.py A.bmp B.bmp [STEP]
Prints, per band of STEP pixels from the edge (default 4), how many pixels differ, by more
than 8 in a channel, and the largest difference; then the pixels farther in, summed. Used to
check that a change at the picture's border (empty_locks.rs) changed nothing inside.
"""
import struct
import sys


def read(path):
    data = open(path, "rb").read()
    offset, = struct.unpack_from("<I", data, 10)
    w, h = struct.unpack_from("<ii", data, 18)
    row = (w * 3 + 3) & ~3
    return w, abs(h), data, offset, row


def main():
    wa, ha, a, oa, ra = read(sys.argv[1])
    wb, hb, b, ob, rb = read(sys.argv[2])
    step = int(sys.argv[3]) if len(sys.argv) > 3 else 4
    if (wa, ha) != (wb, hb):
        sys.exit(f"sizes differ: {wa}x{ha} and {wb}x{hb}")
    bands = {}
    for y in range(ha):
        for x in range(wa):
            pa, pb = oa + y * ra + 3 * x, ob + y * rb + 3 * x
            d = max(abs(a[pa + i] - b[pb + i]) for i in range(3))
            if d:
                edge = min(x, y, wa - 1 - x, ha - 1 - y)
                band = edge // step
                n, big, top = bands.get(band, (0, 0, 0))
                bands[band] = (n + 1, big + (d > 8), max(top, d))
    print(f"{wa}x{ha}: {sum(v[0] for v in bands.values())} pixels differ")
    for band in sorted(bands)[:8]:
        n, big, top = bands[band]
        print(f"  {band * step}-{band * step + step - 1} from the edge: {n} differ, {big} by more than 8, at most {top}")
    rest = [v for k, v in bands.items() if k >= 8]
    print(f"  {8 * step} or more from the edge: {sum(v[0] for v in rest)} differ, at most {max((v[2] for v in rest), default=0)}")


main()

"""Where two same-size PNG or BMP images differ, by distance from the picture's nearest edge.

Usage: python3 -I Tools/Analysis/Scripts/DiffByEdge.py A.png B.png [STEP]
Prints, per band of STEP pixels from the edge (default 4), how many pixels differ, by more
than 8 in a channel, and the largest difference; then the pixels farther in, summed. Used to
check that a change at the picture's border (empty_locks.rs) changed nothing inside.
"""
import sys

sys.path.insert(0, __file__.rsplit("/", 1)[0])
from ImageIo import read_image  # noqa: E402


def main():
    wa, ha, a = read_image(sys.argv[1])
    wb, hb, b = read_image(sys.argv[2])
    step = int(sys.argv[3]) if len(sys.argv) > 3 else 4
    if (wa, ha) != (wb, hb):
        sys.exit(f"sizes differ: {wa}x{ha} and {wb}x{hb}")
    bands = {}
    for y in range(ha):
        ra, rb = a[y], b[y]
        if ra == rb:
            continue
        for x in range(wa):
            i = 3 * x
            d = max(abs(ra[i + k] - rb[i + k]) for k in range(3))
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

#!/usr/bin/env python3 -I
"""FitProjection.py: fits the game's ground-plane projection from a `--log-shadow` run.

Reads the `gorky17: shadow: draw ... pos X,Y,Z cam CX,CY` lines (world position, camera scroll) (one per Direct3D draw of a character
object: its world position and the screen ranges of the draw's vertices), takes for each
character the bottom-centre of all its draws' screen box as its feet, and fits
  - a homography (X, Y) -> (screen x, screen y) for the ground plane, and
  - an affine depth  zc = a*X + b*Y + c  (the game's z, which equals 1/rhw),
then prints the residuals in pixels / depth units. A small residual means the characters stand
on a plane that a pinhole camera maps this way, so screen points of the floor can be turned
back into world points (the first step of GPU shadows).

Usage: python3 -I Tools/Analysis/Scripts/FitProjection.py Build/Logs/Shadow.log [height]
  height: only characters whose world Z is this value (default: the most common one).
"""
import re
import sys
from collections import Counter, defaultdict

LINE = re.compile(
    r"shadow: draw (\d+) obj (0x[0-9a-f]+) kind \d+ v (\d+) i \d+ "
    r"x ([-\d.]+)\.\.([-\d.]+) y ([-\d.]+)\.\.([-\d.]+) z ([-\d.]+)\.\.([-\d.]+) .*? pos ([-\d.e]+),([-\d.e]+),([-\d.e]+) cam (-?\d+),(-?\d+)"
)


def solve(a, b):
    """Least squares through the normal equations (no numpy needed)."""
    n = len(a[0])
    ata = [[sum(r[i] * r[j] for r in a) for j in range(n)] for i in range(n)]
    atb = [sum(r[i] * y for r, y in zip(a, b)) for i in range(n)]
    for i in range(n):
        p = max(range(i, n), key=lambda k: abs(ata[k][i]))
        ata[i], ata[p] = ata[p], ata[i]
        atb[i], atb[p] = atb[p], atb[i]
        for k in range(i + 1, n):
            f = ata[k][i] / ata[i][i]
            for j in range(i, n):
                ata[k][j] -= f * ata[i][j]
            atb[k] -= f * atb[i]
    x = [0.0] * n
    for i in reversed(range(n)):
        x[i] = (atb[i] - sum(ata[i][j] * x[j] for j in range(i + 1, n))) / ata[i][i]
    return x


def main():
    path = sys.argv[1]
    groups = defaultdict(list)  # (pos) -> draws
    for line in open(path, errors="replace"):
        m = LINE.search(line)
        if not m:
            continue
        v = list(map(float, m.groups()[3:]))
        groups[(m.group(2), tuple(v[6:11]))].append(v)
    heights = Counter(k[1][2] for k in groups)
    wanted = float(sys.argv[2]) if len(sys.argv) > 2 else heights.most_common(1)[0][0]
    pts = []
    for (obj, pos), draws in groups.items():
        if abs(pos[2] - wanted) > 0.01:
            continue
        # Only the big meshes: parts of a character hang off it, the body fills the box.
        # Characters cut by the screen edge have a box that is not theirs: skipped.
        if min(d[0] for d in draws) < 8 or max(d[1] for d in draws) > 630 or max(d[3] for d in draws) > 470 or min(d[2] for d in draws) < 8:
            continue
        x0 = min(d[0] for d in draws)
        x1 = max(d[1] for d in draws)
        y1 = max(d[3] for d in draws)
        zs = [d[4] for d in draws] + [d[5] for d in draws]
        pts.append((pos[0] - pos[3], pos[1] - pos[4], (x0 + x1) / 2, y1, sum(zs) / len(zs)))
    print(f"world height {wanted}: {len(heights)} heights, {len(pts)} positions")
    if len(pts) < 8:
        sys.exit("too few positions: move the characters around in the run")
    # Affine first: sx = a X + b Y + c, sy = d X + e Y + f.
    af = solve([[X, Y, 1] for X, Y, *_ in pts], [p[2] for p in pts]), solve([[X, Y, 1] for X, Y, *_ in pts], [p[3] for p in pts])
    ae = [((af[0][0] * X + af[0][1] * Y + af[0][2] - sx) ** 2 + (af[1][0] * X + af[1][1] * Y + af[1][2] - sy) ** 2) ** 0.5 for X, Y, sx, sy, _ in pts]
    print("affine sx", [round(v, 5) for v in af[0]], "sy", [round(v, 5) for v in af[1]])
    print(f"affine screen residual px: mean {sum(ae) / len(ae):.2f} max {max(ae):.2f}")
    # Homography: sx = (h0 X + h1 Y + h2) / (h6 X + h7 Y + 1), sy likewise.
    a, b = [], []
    for X, Y, sx, sy, _ in pts:
        a.append([X, Y, 1, 0, 0, 0, -sx * X, -sx * Y])
        b.append(sx)
        a.append([0, 0, 0, X, Y, 1, -sy * X, -sy * Y])
        b.append(sy)
    h = solve(a, b)
    errs = []
    for X, Y, sx, sy, _ in pts:
        w = h[6] * X + h[7] * Y + 1
        px, py = (h[0] * X + h[1] * Y + h[2]) / w, (h[3] * X + h[4] * Y + h[5]) / w
        errs.append(((px - sx) ** 2 + (py - sy) ** 2) ** 0.5)
    print("homography", [round(v, 6) for v in h])
    print(f"screen residual px: mean {sum(errs) / len(errs):.2f} max {max(errs):.2f}")
    d = solve([[X, Y, 1] for X, Y, *_ in pts], [z for *_, z in pts])
    dz = [abs(d[0] * X + d[1] * Y + d[2] - z) for X, Y, *_, z in pts]
    print("depth zc = %.6g*X + %.6g*Y + %.6g" % tuple(d))
    print(f"depth residual: mean {sum(dz) / len(dz):.5f} max {max(dz):.5f} (z spans {min(p[4] for p in pts):.3f}..{max(p[4] for p in pts):.3f})")


main()

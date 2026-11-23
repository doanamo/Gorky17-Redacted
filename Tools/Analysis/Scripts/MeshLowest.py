#!/usr/bin/env python3
"""The lowest faces of one mesh part (a character's feet; TODO.md, "Smooth models"; RUNTIME.md,
"Smooth models: boxes curve whole").

Reads a game log made with --log-meshes (studies.rs `log_mesh`) and, for one mesh list's first
shape, takes the faces whose corners all lie in the lowest SHARE of the part along the axis it is
tallest in (its height) and prints: the part's extent, those faces' count, and every edge between
two of them or one of them and another face: its length (as a share of the part's height) and the
angle between its faces (0 = flat, 90 = a box's edge), sorted by angle, then a histogram.

Usage: python3 -I Tools/Analysis/Scripts/MeshLowest.py LOG LIST [SHARE]   (SHARE default 0.12)
"""
import math
import sys
from collections import defaultdict

sys.path.insert(0, __file__.rsplit("/", 1)[0])
from MeshAngles import parse, dot, norm  # noqa: E402


def main():
    log, lst = sys.argv[1], sys.argv[2]
    share = float(sys.argv[3]) if len(sys.argv) > 3 else 0.12
    mesh = next(m for (l, _), m in parse(log).items() if l == lst)
    faces = mesh["faces"]
    pts = [c[2] for _, cs in faces for c in cs]
    lo = [min(p[i] for p in pts) for i in range(3)]
    hi = [max(p[i] for p in pts) for i in range(3)]
    axis = max(range(3), key=lambda i: hi[i] - lo[i])
    height = hi[axis] - lo[axis]
    # Which end is the bottom: the end with fewer positions near it is not decided by data, so
    # print both: "low" is the minimum along the axis, "high" the maximum.
    for end in ("low", "high"):
        def near(p):
            d = p[axis] - lo[axis] if end == "low" else hi[axis] - p[axis]
            return d <= share * height
        chosen = [i for i, (_, cs) in enumerate(faces) if all(near(c[2]) for c in cs)]
        edges = defaultdict(list)
        for i, (_, cs) in enumerate(faces):
            for k in range(3):
                a, b = cs[k], cs[(k + 1) % 3]
                if a[0] != b[0]:
                    edges[(min(a[0], b[0]), max(a[0], b[0]))].append((i, a[2], b[2]))
        rows = []
        cs_set = set(chosen)
        for key, lst2 in edges.items():
            if not any(i in cs_set for i, _, _ in lst2):
                continue
            length = norm(tuple(x - y for x, y in zip(lst2[0][1], lst2[0][2]))) / height
            if len(lst2) != 2:
                rows.append((999.0, length, len(lst2)))
                continue
            n1, n2 = faces[lst2[0][0]][0], faces[lst2[1][0]][0]
            c = max(-1.0, min(1.0, dot(n1, n2) / (norm(n1) * norm(n2) or 1)))
            rows.append((math.degrees(math.acos(c)), length, 2))
        rows.sort()
        print(f"{end} end: axis {axis}, height {height:.3f}, faces {len(chosen)} of {len(faces)}, edges {len(rows)}")
        hist = defaultdict(int)
        for ang, length, n in rows:
            hist["open" if n != 2 else f"{int(ang // 15) * 15:3d}-{int(ang // 15) * 15 + 15}"] += 1
        print("  angles: " + ", ".join(f"{k}: {v}" for k, v in sorted(hist.items())))
        print("  edges (angle, length/height): " + " ".join(f"{a:.0f}/{l:.3f}" for a, l, n in rows if n == 2))


if __name__ == "__main__":
    main()

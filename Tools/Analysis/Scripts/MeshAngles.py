#!/usr/bin/env python3
"""The models' shapes (Source/Runtime/RESULTS.md, "The models' shapes"; TODO.md, "Smooth models").

Reads a game log made with --log-meshes (studies.rs `log_mesh`: every mesh part, whole, once per
shape) and prints what smoothing the models would meet:

- the parts: how many, their face counts, how many belong to characters, how many change shape
  (a part whose model-space positions move between drawings is animated by deforming, not only
  by its transform);
- welding: faces name their corners by vertex (+0xC) and by position (+8); several vertices on one
  position are texture seams. Edges are taken between positions;
- edges: open (one face: a hole or the part's border), shared by two faces, or by more;
- the angle between the two faces at each shared edge (0 = flat, 90 = a box's edge; taken from
  the game's own face normals, the ones it culls with), as a histogram, and the share of edges
  (and of edge length) sharper than each threshold: those a smoothing would keep as creases;
- the positions where every edge is below the threshold: fully smooth points.

Usage: python3 -I Tools/Analysis/Scripts/MeshAngles.py LOG [--first-shape-only] [--list ADDRESS]
  --list ADDRESS: only that mesh list (e.g. the exploding barrel's, Source/Runtime/RESULTS.md,
  "Smooth models: barrels"), every angle printed
"""
import math
import sys
from collections import defaultdict

THRESHOLDS = (20, 30, 40, 45, 50, 60, 75, 90)


def parse(path):
    """Returns {(list, shape): {"faces": [...], "character": bool, "obj": str}}, one per shape."""
    meshes = {}
    current = None
    with open(path, errors="replace") as f:
        for line in f:
            if line.startswith("gorky17: mesh: "):
                w = line.split()
                info = dict(zip(w[2::2], w[3::2]))
                key = (info["list"], info["shape"])
                current = meshes.setdefault(key, {"faces": [], "character": info["character"] == "true", "obj": info["obj"], "count": int(info["faces"])})
                if current["faces"]:
                    current = None  # the same shape printed twice: keep the first
            elif line.startswith("gorky17: mesh-face: ") and current is not None:
                w = line.split()[2:]
                normal = tuple(float(x) for x in w[2:5])
                corners = []
                for k in range(3):
                    c = w[6 + 5 * k: 11 + 5 * k]
                    corners.append((int(c[0]), int(c[1]), (float(c[2]), float(c[3]), float(c[4]))))
                current["faces"].append((normal, corners))
    return meshes


def sub(a, b):
    return (a[0] - b[0], a[1] - b[1], a[2] - b[2])


def cross(a, b):
    return (a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0])


def dot(a, b):
    return a[0] * b[0] + a[1] * b[1] + a[2] * b[2]


def norm(a):
    return math.sqrt(dot(a, a))


def analyse(mesh, stats):
    faces = mesh["faces"]
    positions = {}
    vertices_at = defaultdict(set)
    edges = defaultdict(list)
    for fi, (normal, corners) in enumerate(faces):
        for p, v, xyz in corners:
            old = positions.setdefault(p, xyz)
            if old != xyz:
                stats["position index with two places"] += 1
            vertices_at[p].add(v)
        pts = [c[2] for c in corners]
        area2 = norm(cross(sub(pts[1], pts[0]), sub(pts[2], pts[0])))
        if area2 < 1e-9:
            stats["degenerate faces"] += 1
        geo = cross(sub(pts[1], pts[0]), sub(pts[2], pts[0]))
        if norm(geo) > 0 and norm(normal) > 0:
            stats["face normal agrees with winding" if dot(geo, normal) > 0 else "face normal against winding"] += 1
        ids = [c[0] for c in corners]
        for k in range(3):
            a, b = ids[k], ids[(k + 1) % 3]
            if a != b:
                edges[(min(a, b), max(a, b))].append(fi)
    stats["positions"] += len(positions)
    stats["vertices"] += sum(len(v) for v in vertices_at.values())
    stats["positions with several vertices (seams)"] += sum(1 for v in vertices_at.values() if len(v) > 1)
    sharpest_at = defaultdict(float)
    for (a, b), fs in edges.items():
        length = norm(sub(positions[a], positions[b]))
        if len(fs) == 1:
            stats["open edges"] += 1
            sharpest_at[a] = max(sharpest_at[a], 180.0)
            sharpest_at[b] = max(sharpest_at[b], 180.0)
            continue
        if len(fs) > 2:
            stats["edges of more than two faces"] += 1
            continue
        stats["shared edges"] += 1
        n0, n1 = faces[fs[0]][0], faces[fs[1]][0]
        if norm(n0) == 0 or norm(n1) == 0:
            continue
        c = max(-1.0, min(1.0, dot(n0, n1) / (norm(n0) * norm(n1))))
        angle = math.degrees(math.acos(c))
        stats["angles"].append((angle, length))
        sharpest_at[a] = max(sharpest_at[a], angle)
        sharpest_at[b] = max(sharpest_at[b], angle)
    for p in positions:
        stats["sharpest"].append(sharpest_at.get(p, 0.0))


def new_stats():
    s = defaultdict(int)
    s["angles"] = []
    s["sharpest"] = []
    return s


def report(name, meshes):
    if not meshes:
        print(f"{name}: no parts")
        return
    s = new_stats()
    counts = sorted(len(m["faces"]) for m in meshes)
    for m in meshes:
        analyse(m, s)
    total_faces = sum(counts)
    print(f"{name}: {len(meshes)} parts, {total_faces} faces; faces per part min {counts[0]}, median {counts[len(counts) // 2]}, max {counts[-1]}")
    print(f"  positions {s['positions']}, vertices {s['vertices']}, positions with several vertices (seams) {s['positions with several vertices (seams)']}")
    print(f"  edges: shared by two faces {s['shared edges']}, open {s['open edges']}, of more than two faces {s['edges of more than two faces']}")
    print(f"  face normal agrees with winding {s['face normal agrees with winding']}, against {s['face normal against winding']}; degenerate faces {s['degenerate faces']}; position index with two places {s['position index with two places']}")
    angles = s["angles"]
    if not angles:
        return
    hist = [0] * 18
    for a, _ in angles:
        hist[min(17, int(a // 10))] += 1
    print("  angle between neighbouring faces (degrees: edges):")
    print("   " + "  ".join(f"{10 * i}-{10 * i + 10}: {h}" for i, h in enumerate(hist)))
    total = len(angles)
    total_length = sum(l for _, l in angles) or 1.0
    print("  sharper than (share of shared edges / of their length / positions with every edge below it):")
    for t in THRESHOLDS:
        n = sum(1 for a, _ in angles if a > t)
        length = sum(l for a, l in angles if a > t)
        smooth = sum(1 for x in s["sharpest"] if x <= t)
        print(f"   {t:3d}: {n} ({100 * n / total:.1f}%) / {100 * length / total_length:.1f}% / smooth positions {smooth} of {len(s['sharpest'])} ({100 * smooth / len(s['sharpest']):.1f}%)")
    median = sorted(a for a, _ in angles)[total // 2]
    print(f"  median angle {median:.1f}")


def deformation(shapes):
    """The largest move of one position between a list's first shape and its others, over the
    part's size (the diagonal of its box in the first shape): 0 for a rigid part."""
    def places(m):
        return {c[0]: c[2] for _, corners in m["faces"] for c in corners}
    first = places(shapes[0])
    xs = list(first.values())
    size = norm(sub(tuple(max(p[i] for p in xs) for i in range(3)), tuple(min(p[i] for p in xs) for i in range(3)))) or 1.0
    largest = 0.0
    for m in shapes[1:]:
        for k, p in places(m).items():
            if k in first:
                largest = max(largest, norm(sub(p, first[k])))
    return largest / size


def main():
    if len(sys.argv) < 2:
        sys.exit(__doc__)
    meshes = parse(sys.argv[1])
    if "--list" in sys.argv:
        want = sys.argv[sys.argv.index("--list") + 1]
        meshes = {k: v for k, v in meshes.items() if k[0] == want}
        for (lst, shape), m in meshes.items():
            s = new_stats()
            analyse(m, s)
            print(f"list {lst} shape {shape}: {len(m['faces'])} faces; angles between neighbours (degrees):")
            print("  " + " ".join(f"{a:.0f}" for a, _ in sorted(s["angles"])))
            break
    lists = defaultdict(list)
    for (lst, _), m in meshes.items():
        lists[lst].append(m)
    changed = sum(1 for v in lists.values() if len(v) > 1)
    print(f"mesh lists {len(lists)}, shapes {len(meshes)}; lists that changed shape {changed}")
    moves = sorted(deformation(v) for v in lists.values() if len(v) > 1)
    if moves:
        print(f"  the changed lists: largest move of a position between shapes, as a share of the part's size: min {moves[0]:.3f}, median {moves[len(moves) // 2]:.3f}, max {moves[-1]:.3f}")
    firsts = [v[0] for v in lists.values() if v[0]["faces"]]
    objects = defaultdict(int)
    for m in firsts:
        if m["character"]:
            objects[m["obj"]] += 1
    if objects:
        parts = sorted(objects.values())
        print(f"character objects {len(objects)}; parts per character min {parts[0]}, median {parts[len(parts) // 2]}, max {parts[-1]}")
        for obj in sorted(objects):
            sizes = sorted((len(m["faces"]) for m in firsts if m["character"] and m["obj"] == obj), reverse=True)
            print(f"  {obj}: faces per part {sizes}")
    report("characters", [m for m in firsts if m["character"]])
    report("other objects", [m for m in firsts if not m["character"]])


if __name__ == "__main__":
    main()

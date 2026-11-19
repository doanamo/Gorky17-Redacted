#!/usr/bin/env python3
"""The shadow map study: how a Direct3D vertex's screen depth relates to the camera space the
game's shadow code uses (Source/Runtime/RESULTS.md, "Shadow maps: the study").

Reads a `--log-shadow` run's `shadow: pair` lines (studies.rs: per character draw, the vertex
nearest the caster's feet on screen, and the feet in camera space from `shadow_project_caster`'s
transform) and `shadow: camera` lines (the light in camera space per caster). Per perspective
mode, fits screen z = a * (-camera z) + b over the pairs within MAX_DIST screen pixels of the
feet, and prints the fit, its residual, and how far the screen x, y predicted from the camera
point lie from the vertex. Also the light's spread in camera space, and (`shadow: scenery` lines)
the scenery's depth in the Z-buffer under each caster's feet against the feet's camera depth.

Usage: python3 -I FitShadowDepth.py LOG [MAX_DIST (default 1.0)]
"""
import re
import sys

PAIR = re.compile(r"shadow: pair draw \d+ obj \S+ vertex (\S+) (\S+) (\S+) (\S+) dist (\S+) feet (\S+) (\S+) camera (\S+) (\S+) (\S+) perspective (\d+) k (\S+)")
SCENERY = re.compile(r"shadow: scenery draw \d+ obj (\S+) feet (\S+) (\S+) camera z (\S+) scenery z (\S+) perspective (\d+)")
CAMERA = re.compile(r"shadow: camera obj \S+ feet \S+ \S+ \S+ light (\S+) (\S+) (\S+) perspective (\d+)")


def fit(xs, ys):
    n = len(xs)
    mx, my = sum(xs) / n, sum(ys) / n
    sxx = sum((x - mx) ** 2 for x in xs)
    a = sum((x - mx) * (y - my) for x, y in zip(xs, ys)) / sxx if sxx else 0.0
    b = my - a * mx
    res = max(abs(y - (a * x + b)) for x, y in zip(xs, ys))
    return a, b, res


def main():
    log = sys.argv[1]
    max_dist = float(sys.argv[2]) if len(sys.argv) > 2 else 1.0
    pairs, lights, scenery = {}, {}, {}
    for line in open(log, errors="replace"):
        m = SCENERY.search(line)
        if m:
            x, y, cz, zs = (float(g) for g in m.groups()[1:5])
            if 0 <= x < 640 and 0 <= y < 480:
                scenery.setdefault(int(m.group(6)), {})[(m.group(1), round(x, 1), round(y, 1))] = (-cz, zs)
            continue
        m = PAIR.search(line)
        if m:
            v = [float(g) for g in m.groups()]
            if v[4] <= max_dist:
                pairs.setdefault(int(v[10]), []).append(v)
            continue
        m = CAMERA.search(line)
        if m:
            lights.setdefault(int(m.group(4)), []).append([float(g) for g in m.groups()[:3]])
    for mode in sorted(pairs):
        p = pairs[mode]
        zs, cz = [q[2] for q in p], [-q[9] for q in p]
        a, b, res = fit(cz, zs)
        rhw = max(abs(q[2] * q[3] - 1.0) for q in p)
        print(f"perspective {mode}: {len(p)} pairs within {max_dist} px; screen z = {a:.6f} * -camera z + {b:.6f}, largest residual {res:.6f}; |z * rhw - 1| at most {rhw:.6f}; k {p[0][11]}")
        print(f"perspective {mode}: camera z {min(cz):.4f}..{max(cz):.4f}, screen z {min(zs):.4f}..{max(zs):.4f}")
    for mode in sorted(scenery):
        pts = list(scenery[mode].values())
        a, b, res = fit([p[0] for p in pts], [p[1] for p in pts])
        diffs = sorted(p[1] - p[0] for p in pts)
        # Feet standing on visible ground: within 0.01 of the median difference (the rest are
        # feet hidden behind scenery, or over a step in the depth picture).
        med = diffs[len(diffs) // 2]
        ground = [p for p in pts if abs(p[1] - p[0] - med) < 0.01]
        ga, gb, gres = fit([p[0] for p in ground], [p[1] for p in ground])
        print(f"scenery, perspective {mode}: {len(ground)} feet on visible ground; scenery z = {ga:.6f} * -camera z + {gb:.6f}, largest residual {gres:.6f}")
        print(f"scenery, perspective {mode}: {len(pts)} distinct feet on screen; scenery z = {a:.6f} * -camera z + {b:.6f}, largest residual {res:.6f}; scenery z - (-camera z) median {diffs[len(diffs) // 2]:.5f}, {diffs[0]:.5f}..{diffs[-1]:.5f}")
    for mode in sorted(lights):
        ls = lights[mode]
        spread = [max(l[i] for l in ls) - min(l[i] for l in ls) for i in range(3)]
        mean = [sum(l[i] for l in ls) / len(ls) for i in range(3)]
        print(f"light, perspective {mode}: {len(ls)} casters, mean {mean[0]:.4f} {mean[1]:.4f} {mean[2]:.4f}, spread {spread[0]:.4f} {spread[1]:.4f} {spread[2]:.4f}")


if __name__ == "__main__":
    main()

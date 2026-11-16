#!/usr/bin/env python3 -I
"""Measures how far the picture scrolls between consecutive saved frames.

Usage: Tools/Analysis/Scripts/ScrollSteps.py FOLDER FIRST LAST

FOLDER holds frame_NNNNNN.bmp files saved by the runtime (--save-screens with --screens-every 1).
For each pair of frames FIRST..LAST, the shift (dx, dy) of the scenery is estimated from the
picture above the battle bar (rows 0-399): the column and row brightness profiles of the two
frames are compared at every shift up to 24 pixels, and the best match wins (whole pixels; the
characters moving on top add a little noise). Prints one line per frame and a summary:
"RESULT frames=N moving=M steps=<dx,dy>:<count>,...". A smooth camera has even steps; whole-pixel
steps that alternate (1, 2, 1, 2) are what looks like jitter.
"""
import collections
import os
import sys

MAX_SHIFT = 24
ROWS = 400  # above the battle bar


def profiles(path):
    with open(path, "rb") as f:
        data = f.read()
    offset = int.from_bytes(data[10:14], "little")
    width = int.from_bytes(data[18:22], "little")
    height = int.from_bytes(data[22:26], "little")
    row_bytes = (width * 3 + 3) & ~3
    columns = [0] * width
    rows = [0] * ROWS
    for y in range(ROWS):
        start = offset + (height - 1 - y) * row_bytes
        line = data[start:start + width * 3]
        total = 0
        for x in range(width):
            v = line[3 * x] + line[3 * x + 1] + line[3 * x + 2]
            columns[x] += v
            total += v
        rows[y] = total
    return columns, rows


def best_shift(a, b):
    """The shift s minimising the mean difference of a[i] and b[i - s] (b is a moved by s)."""
    best = None
    for s in range(-MAX_SHIFT, MAX_SHIFT + 1):
        pairs = [(a[i], b[i + s]) for i in range(MAX_SHIFT, len(a) - MAX_SHIFT)]
        diff = sum(abs(p - q) for p, q in pairs) / len(pairs)
        if best is None or diff < best[0]:
            best = (diff, s)
    return best[1]


def main():
    folder, first, last = sys.argv[1], int(sys.argv[2]), int(sys.argv[3])
    steps = collections.Counter()
    previous = None
    for n in range(first, last + 1):
        path = os.path.join(folder, f"frame_{n:06d}.bmp")
        if not os.path.exists(path):
            continue
        current = profiles(path)
        if previous is not None:
            # Content moving right on screen = the camera moving left.
            dx = best_shift(previous[0], current[0])
            dy = best_shift(previous[1], current[1])
            steps[(dx, dy)] += 1
            print(f"  frame {n}: scroll {dx:+d},{dy:+d}")
        previous = current
    moving = sum(c for s, c in steps.items() if s != (0, 0))
    listing = ",".join(f"{dx:+d}{dy:+d}:{c}" for (dx, dy), c in sorted(steps.items(), key=lambda kv: -kv[1]))
    print(f"RESULT frames={sum(steps.values())} moving={moving} steps={listing}")


if __name__ == "__main__":
    main()

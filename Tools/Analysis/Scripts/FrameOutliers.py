#!/usr/bin/env python3 -I
"""Finds single drawn frames that stand out from both neighbours in a region of the picture.

Usage: Tools/Analysis/Scripts/FrameOutliers.py FOLDER FIRST LAST X Y WIDTH HEIGHT

FOLDER holds frame_NNNNNN_full.bmp files saved by the runtime (--save-screens with
--screens-every 1, Direct3D path); X Y WIDTH HEIGHT is the region to compare, in that picture's
pixels (a character, the user's report 2026-11-25: Garcia drawn differently for one frame). For
each frame n between FIRST and LAST, d(a, b) is the mean difference of the region's colours
(every second pixel and row). A frame is an outlier when it is further from both neighbours
than they are from each other: d(n-1, n+1) < min(d(n-1, n), d(n, n+1)) and that minimum is
above 0.3 (a still picture is not an outlier). Motion through the frames passes: n lies between
its neighbours, so d(n-1, n+1) is about d(n-1, n) + d(n, n+1). A frame is held when it is the
same as the one before (d below 0.1) amid motion (the pairs before and after above 0.3): a stop
of the picture, such as a pose held for a tick. Prints one line per frame and
"RESULT frames=N outliers=<list> held=<list>".
"""
import os
import sys

STEP = 2


def region(path, x0, y0, w, h):
    with open(path, "rb") as f:
        data = f.read()
    offset = int.from_bytes(data[10:14], "little")
    width = int.from_bytes(data[18:22], "little", signed=True)
    height = int.from_bytes(data[22:26], "little", signed=True)
    bits = int.from_bytes(data[28:30], "little")
    if bits != 24:
        sys.exit(f"{path}: {bits}-bit BMP, only 24-bit is read")
    top_down = height < 0
    height = abs(height)
    row_bytes = (width * 3 + 3) & ~3
    out = []
    for y in range(y0, min(y0 + h, height), STEP):
        row = y if top_down else height - 1 - y
        start = offset + row * row_bytes
        out.append(data[start + 3 * x0:start + 3 * min(x0 + w, width)])
    return out


def distance(a, b):
    total = 0
    count = 0
    for la, lb in zip(a, b):
        for i in range(0, min(len(la), len(lb)) - 2, 3 * STEP):
            total += abs(la[i] - lb[i]) + abs(la[i + 1] - lb[i + 1]) + abs(la[i + 2] - lb[i + 2])
            count += 3
    return total / max(count, 1)


def main():
    if len(sys.argv) != 8:
        sys.exit(__doc__)
    folder = sys.argv[1]
    first, last, x, y, w, h = (int(v) for v in sys.argv[2:])
    frames = {}
    for n in range(first, last + 1):
        path = os.path.join(folder, f"frame_{n:06d}_full.bmp")
        if os.path.exists(path):
            frames[n] = region(path, x, y, w, h)
    step = {n: distance(frames[n - 1], frames[n]) for n in frames if n - 1 in frames}
    outliers = []
    held = []
    for n in sorted(frames):
        if n - 1 not in frames or n + 1 not in frames:
            continue
        before, after = step[n], step[n + 1]
        across = distance(frames[n - 1], frames[n + 1])
        near = min(before, after)
        odd = near > 0.3 and across < near
        if odd:
            outliers.append(n)
        still = n - 1 in step and before < 0.1 and step[n - 1] > 0.3 and after > 0.3
        if still:
            held.append(n)
        print(f"frame {n}: d(n-1,n) {before:.2f} d(n,n+1) {after:.2f} d(n-1,n+1) {across:.2f}{'  OUTLIER' if odd else ''}{'  HELD' if still else ''}")
    print(f"RESULT frames={len(frames)} outliers={','.join(map(str, outliers)) or 'none'} held={','.join(map(str, held)) or 'none'}")


main()

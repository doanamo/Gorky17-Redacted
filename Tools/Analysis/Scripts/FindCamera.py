#!/usr/bin/env python3 -I
"""Finds the game's camera position among its global variables, by how it moves.

Usage: Tools/Analysis/Scripts/FindCamera.py STEPS.txt GLOBALS_FOLDER

STEPS.txt is ScrollSteps.py's output for a walk (one "frame N: scroll dx,dy" line per frame);
GLOBALS_FOLDER holds the runtime's --save-globals snapshots (globals_NNNNNN.bin, the exe's .data
section from 0x51b000) for the same frames. The accumulated scroll gives where the camera should
be in each frame, relative to the first; every 32-bit integer, 32-bit float and 16-bit integer
whose value follows it (or its negative) within one pixel in every frame, and changes at all, is
a candidate. Prints "candidate <address> <type> x|y <sign> max error <e>" lines and
"RESULT x=<addresses> y=<addresses>". A float or fixed-point candidate keeps the camera finer
than whole pixels (the error then shows the fraction).
"""
import os
import re
import struct
import sys

BASE = 0x51B000


def main():
    steps = {}
    for line in open(sys.argv[1]):
        m = re.match(r"\s*frame (\d+): scroll ([+-]\d+),([+-]\d+)", line)
        if m:
            steps[int(m.group(1))] = (int(m.group(2)), int(m.group(3)))
    folder = sys.argv[2]
    frames = sorted(int(f[8:14]) for f in os.listdir(folder) if f.startswith("globals_"))
    frames = [n for n in frames if n == frames[0] or n in steps]
    snapshots = [open(os.path.join(folder, f"globals_{n:06d}.bin"), "rb").read() for n in frames]
    # Where the camera should be: content moving right on screen = camera moving left.
    x, y, cx, cy = 0, 0, [0], [0]
    for n in frames[1:]:
        dx, dy = steps[n]
        x, y = x - dx, y - dy
        cx.append(x)
        cy.append(y)
    size = len(snapshots[0])
    found = {"x": [], "y": []}
    kinds = [("int32", 4, "<i"), ("float32", 4, "<f"), ("int16", 2, "<h")]
    for kind, width, fmt in kinds:
        for offset in range(0, size - width + 1, width):
            values = [struct.unpack_from(fmt, s, offset)[0] for s in snapshots]
            if kind == "float32" and any(v != v or abs(v) > 1e7 for v in values):
                continue
            if all(v == values[0] for v in values):
                continue
            start = values[0]
            for axis, target in (("x", cx), ("y", cy)):
                if all(t == 0 for t in target):
                    continue
                for sign in (1, -1):
                    error = max(abs((v - start) - sign * t) for v, t in zip(values, target))
                    if error <= 1.0:
                        address = BASE + offset
                        found[axis].append(f"{address:#x}")
                        print(f"candidate {address:#x} {kind} {axis} {'+' if sign > 0 else '-'} max error {error:.3f}, from {start} to {values[-1]}")
    print(f"RESULT x={','.join(found['x']) or 'none'} y={','.join(found['y']) or 'none'}")


if __name__ == "__main__":
    main()

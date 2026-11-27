#!/usr/bin/env python3
"""Compares the pictures two runs of Source/Verify/Measure/StudyLockReads.sh left at their studied Unlocks.

Each run filled guest memory with one colour at the Lock (FILL_A, FILL_B) and saved, every 100th
frame, what the picture held at the Unlock (--study-lock-dump; raw 16-bit, `cols` × 480). Per
pixel:
  untouched    both still hold their fill: the game did not write there
  same         both hold the same value, not a fill: the game wrote it without reading
  blended      both written, different values: what the game wrote depends on what was
               under it (it read the pixel: blending, darkening, a shadow)
  fill-colour  one holds its fill, the other something else: the game wrote exactly that run's
               fill colour (it does not tell reading apart; counted on its own)
Usage: python3 -I CompareLockDumps.py DIR_A FILL_A DIR_B FILL_B
Prints a line per dump pair (the blended pixels' rectangle and the most common value pairs) and
RESULT lock-dumps pairs=N written=N blended=N fill-colour=N.
"""
import collections
import os
import struct
import sys


def pictures(directory):
    return sorted(f for f in os.listdir(directory) if f.endswith(".raw"))


def main():
    dir_a, fill_a, dir_b, fill_b = sys.argv[1], int(sys.argv[2], 16), sys.argv[3], int(sys.argv[4], 16)
    names = sorted(set(pictures(dir_a)) & set(pictures(dir_b)))
    totals = collections.Counter()
    for name in names:
        cols = int(name.rsplit("-", 1)[1].split(".")[0])
        with open(os.path.join(dir_a, name), "rb") as f:
            a = struct.unpack(f"<{cols * 480}H", f.read())
        with open(os.path.join(dir_b, name), "rb") as f:
            b = struct.unpack(f"<{cols * 480}H", f.read())
        counts = collections.Counter()
        rect = [cols, 480, 0, 0]
        pairs = collections.Counter()
        for i, (p, q) in enumerate(zip(a, b)):
            if p == fill_a and q == fill_b:
                kind = "untouched"
            elif p == fill_a or q == fill_b:
                kind = "fill-colour"
            elif p == q:
                kind = "same"
            else:
                kind = "blended"
                x, y = i % cols, i // cols
                rect = [min(rect[0], x), min(rect[1], y), max(rect[2], x + 1), max(rect[3], y + 1)]
                pairs[(p, q)] += 1
            counts[kind] += 1
        totals.update(counts)
        totals["pairs"] += 1
        common = ", ".join(f"{p:04x}/{q:04x}×{n}" for (p, q), n in pairs.most_common(3))
        where = f" in {rect[0]},{rect[1]},{rect[2]},{rect[3]} ({common})" if counts["blended"] else ""
        print(f"{name}: written same {counts['same']}, blended {counts['blended']}{where}, fill-colour {counts['fill-colour']}")
    written = totals["same"] + totals["blended"]
    print(f"RESULT lock-dumps pairs={totals['pairs']} written={written} blended={totals['blended']} fill-colour={totals['fill-colour']}")


if __name__ == "__main__":
    main()

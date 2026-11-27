#!/usr/bin/env python3
"""Compares two runs of Source/Verify/Measure/StudyLockReads.sh (logs with --study-lock-fill lines).

Each studied Lock/Unlock logs: frame, screen, surface, the pixels the game wrote (different from
the fill), their rectangle and a hash of their places and values. The runs are deterministic, so
their lines pair up in order. A pair with the same count and hash: the game only wrote there. A
pair that differs: what the game wrote depends on the fill, so it read the pixels under it (or
wrote exactly the fill colour somewhere, which changes the count by those pixels only).

Usage: python3 -I CompareLockStudy.py LOG_A LOG_B
Prints per screen: studied locks, how many match, and the first differing ones; then
RESULT lock-study pairs=N same=N differ=N.
"""
import re
import sys

LINE = re.compile(r"gorky17: study: frame (\d+) screen (\d+) surface (\S+) written (\d+) rect (\S+) hash (\S+)")


def read(path):
    with open(path, errors="replace") as f:
        return [m.groups() for m in map(LINE.search, f) if m]


def main():
    a, b = read(sys.argv[1]), read(sys.argv[2])
    if len(a) != len(b):
        print(f"note: {len(a)} and {len(b)} studied locks; comparing the first {min(len(a), len(b))}")
    screens = {}
    differ = []
    for x, y in zip(a, b):
        if x[:3] != y[:3]:
            print(f"runs part at frame {x[0]} / {y[0]}: not comparable from here")
            break
        s = screens.setdefault(x[1], [0, 0])
        s[0] += 1
        if x[3:] == y[3:]:
            s[1] += 1
        else:
            differ.append((x, y))
    for screen, (n, same) in sorted(screens.items()):
        print(f"screen {screen}: {n} studied locks, {same} the same in both runs, {n - same} differ")
    for x, y in differ[:10]:
        print(f"  differs: frame {x[0]} screen {x[1]} surface {x[2]}: written {x[3]} rect {x[4]} / written {y[3]} rect {y[4]}")
    pairs = sum(n for n, _ in screens.values())
    same = sum(s for _, s in screens.values())
    print(f"RESULT lock-study pairs={pairs} same={same} differ={pairs - same}")


if __name__ == "__main__":
    main()

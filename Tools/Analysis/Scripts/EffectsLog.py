#!/usr/bin/env python3 -I
"""Reads the runtime's --log-camera "effects:" lines (effects.rs) and measures how a flying
projectile moves on screen: for each object, the drawings where the position shown changed and
the mean change of its step per drawing (jerk).

Usage: Tools/Analysis/Scripts/EffectsLog.py LOG
Prints "RESULT drawings=N still=S moving=M jerk=J" for the object that moved most: "still" counts
drawings after the first where the position shown equalled the one before it while the object
was moving (not at its start or end).
"""
import collections
import re
import sys

LINE = re.compile(r"effects: tick (\d+) (\w+) obj (0x[0-9a-f]+) now \S+ shown (\S+),(\S+),(\S+)$")


def main():
    tracks = collections.defaultdict(list)
    for line in open(sys.argv[1], errors="replace"):
        m = LINE.search(line)
        if m:
            tracks[(m[2], m[3])].append(tuple(float(m[i]) for i in (4, 5, 6)))
    best = None
    for key, shown in tracks.items():
        steps = [sum((b[i] - a[i]) ** 2 for i in range(3)) ** 0.5 for a, b in zip(shown, shown[1:])]
        moves = [i for i, s in enumerate(steps) if s > 0]
        if not moves:
            continue
        inner = steps[moves[0]: moves[-1] + 1]
        score = len(moves)
        if best is None or score > best[0]:
            best = (score, key, shown, inner)
    if best is None:
        print("RESULT drawings=0 still=0 moving=0 jerk=0")
        return
    _, key, shown, inner = best
    still = sum(1 for s in inner if s == 0)
    jerk = sum(abs(b - a) for a, b in zip(inner, inner[1:])) / max(1, len(inner) - 1)
    print(f"{key[0]} {key[1]}: drawings {len(shown)}, steps on every drawing but {still} of {len(inner)}")
    print(f"RESULT drawings={len(shown)} still={still} moving={len(inner)} jerk={jerk:.2f}")


main()

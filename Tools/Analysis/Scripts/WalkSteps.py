#!/usr/bin/env python3
"""How evenly characters walk, from a run's log with --log-camera.

Per walk (a stretch of ticks on which a character moves): how far it moved each tick, by the game
(`now`) and as drawn (`shown`, at the drawings' moments, per tick of time).

Usage: python3 -I Tools/Analysis/Scripts/WalkSteps.py LOG [how many walks]
"""
import math
import re
import sys

LINE = re.compile(r"characters: tick (\d+) obj (\S+) now (\S+) shown (\S+)")


def steps(points):
    """The distance from each tick's point to the next's, ticks in a row only."""
    ticks = sorted(points)
    return [(b, math.dist(points[a], points[b])) for a, b in zip(ticks, ticks[1:]) if b == a + 1]


def main():
    most = int(sys.argv[2]) if len(sys.argv) > 2 else 6
    now, shown = {}, {}
    with open(sys.argv[1], errors="replace") as log:
        for line in log:
            found = LINE.search(line)
            if not found:
                continue
            tick, who = int(found[1]), found[2]
            place = [tuple(map(float, found[i].split(",")[:3])) for i in (3, 4)]
            now.setdefault(who, {})[tick] = place[0]
            shown.setdefault(who, {}).setdefault(tick, place[1])  # the tick's first drawing
    walks = 0
    for who, points in now.items():
        moved = dict(steps(points))
        drawn = dict(steps(shown[who]))
        start = None
        for tick in sorted(moved) + [None]:
            moving = tick is not None and (moved[tick] > 0.01 or drawn.get(tick, 0) > 0.01)
            if moving and start is None:
                start = tick
            elif not moving and start is not None:
                run = [t for t in range(start, last + 1) if t in moved]
                if len(run) >= 8 and walks < most:
                    walks += 1
                    print(f"{who} ticks {start}-{last}")
                    print("  game ", " ".join(f"{moved[t]:.1f}" for t in run))
                    print("  drawn", " ".join(f"{drawn.get(t, 0):.1f}" for t in run))
                start = None
            last = tick


main()

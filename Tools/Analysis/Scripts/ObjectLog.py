#!/usr/bin/env python3 -I
"""Reads the runtime's --log-objects lines (testing/studies.rs) and looks for fields that behave like a
position: 32-bit floats that change from one drawing to the next.

Usage: Tools/Analysis/Scripts/ObjectLog.py LOG [OBJECT | --positions]

For every object and field offset that changed at least twice, counts the changes on drawings
that followed a tick ("tick") and on drawings without one ("draw"), and shows the float values
seen. A field that changes only after ticks moves 30 times a second; one that changes on
drawings too is already updated per frame. With OBJECT (an address), every changed field of it.
With --positions: the characters' positions instead (the "pos x,y,z angle a" the study reads
through +0x330..+0x340): for each object whose position changed, the drawings where it did
("draw/tick:x,z"), and a summary "RESULT moving=N changes=C after_tick=T without_tick=W
step=<largest change of x or z in one tick>".
Prints one line per field: "obj vt offset tick=N draw=M first>last" and a summary
"RESULT objects=N fields=M tick_only=T per_draw=D".
"""
import collections
import re
import struct
import sys

HEAD = re.compile(r"objects: draw (\d+) tick (\d+)$")
OBJ = re.compile(r"objects: draw (\d+) obj (0x[0-9a-f]+) vt (0x[0-9a-f]+)(.*)$")
FIELD = re.compile(r" (0x[0-9a-f]+)=(0x[0-9a-f]+)>(0x[0-9a-f]+)\(")


def f(v):
    return struct.unpack("<f", struct.pack("<I", int(v, 16)))[0]


POS = re.compile(r"objects: draw (\d+) obj (0x[0-9a-f]+) vt (0x[0-9a-f]+).* pos (\S+),(\S+),(\S+) angle (\S+)")


def positions(path):
    ticks, seen = {}, {}
    with open(path, errors="replace") as fh:
        for line in fh:
            m = HEAD.search(line.rstrip("\n"))
            if m:
                ticks[int(m.group(1))] = int(m.group(2))
                continue
            m = POS.search(line)
            if m:
                v = tuple(float(m.group(i)) for i in (4, 5, 6, 7))
                seen.setdefault(m.group(2), []).append((int(m.group(1)), v))
    moving = changes = after = without = 0
    step = 0.0
    for obj, s in sorted(seen.items()):
        moved = []
        for (d0, a), (d1, b) in zip(s, s[1:]):
            if a != b:
                tick = ticks.get(d1) != ticks.get(d0)
                moved.append(f"{d1}/{ticks.get(d1)}:{b[0]:.1f},{b[2]:.1f}")
                changes += 1
                after += tick
                without += not tick
                step = max(step, abs(b[0] - a[0]), abs(b[2] - a[2]))
        if moved:
            moving += 1
            print(obj, " ".join(moved))
    print(f"RESULT moving={moving} changes={changes} after_tick={after} without_tick={without} step={step:.2f}")


def main():
    if len(sys.argv) > 2 and sys.argv[2] == "--positions":
        return positions(sys.argv[1])
    only = sys.argv[2] if len(sys.argv) > 2 else None
    ticks = {}
    changes = collections.defaultdict(list)  # (obj, vt, off) -> [(draw, before, after)]
    objects = set()
    with open(sys.argv[1], errors="replace") as fh:
        for line in fh:
            line = line.rstrip("\n")
            m = HEAD.search(line)
            if m:
                ticks[int(m.group(1))] = int(m.group(2))
                continue
            m = OBJ.search(line)
            if not m:
                continue
            draw, obj, vt = int(m.group(1)), m.group(2), m.group(3)
            objects.add(obj)
            for fm in FIELD.finditer(m.group(4)):
                changes[(obj, vt, fm.group(1))].append((draw, fm.group(2), fm.group(3)))
    tick_only = per_draw = 0
    for (obj, vt, off), seen in sorted(changes.items()):
        if only and obj != only:
            continue
        if not only and len(seen) < 2:
            continue
        t = sum(1 for d, _, _ in seen if ticks.get(d) != ticks.get(d - 1))
        d = len(seen) - t
        if d == 0:
            tick_only += 1
        else:
            per_draw += 1
        a, b = f(seen[0][1]), f(seen[-1][2])
        print(f"{obj} {vt} {off} tick={t} draw={d} {a:.6g}>{b:.6g}")
    print(f"RESULT objects={len(objects)} fields={tick_only + per_draw} tick_only={tick_only} per_draw={per_draw}")


if __name__ == "__main__":
    main()

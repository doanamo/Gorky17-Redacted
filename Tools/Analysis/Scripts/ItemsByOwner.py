#!/usr/bin/env python3 -I
"""Counts the item objects of `--dump-items` logs by owner and item id, side by side.

Usage: Tools/Analysis/Scripts/ItemsByOwner.py LOG[:FRAME] [LOG[:FRAME] ...]

Reads the first `gorky17: items frame N:` block of each log (or the block of FRAME) (testing/studies.rs,
dump_items), skips objects that are not items (kind unreadable) and deleted ones, and prints one
line per (owner, item id, kind) with the number of objects in each log, marking the lines that
differ. Owner names are compared without case ("Sullivan" and "sullivan" are one hero).
"""
import re
import sys
from collections import Counter

PATTERN = re.compile(r"item (0x[0-9a-f]+) id58=(0x[0-9a-f]+) owner=(\S*) kind=(0x[0-9a-f]+) count=(\d+) "
                     r"place=(0x[0-9a-f]+) deleted=(0x[0-9a-f]+) ammo=(0x[0-9a-f]+)")


def load(arg):
    path, _, frame = arg.partition(":")
    counts, on = Counter(), False
    for line in open(path, errors="replace"):
        if line.startswith("gorky17: items frame") and line.rstrip().endswith(":"):
            if on:
                break
            on = not frame or line.startswith(f"gorky17: items frame {frame}:")
            continue
        if line.startswith("gorky17: items frame"):
            if on:
                break
            continue
        m = PATTERN.search(line) if on else None
        if m and m.group(4) != "0xffffffff" and m.group(7) == "0x0":
            owner = m.group(3).lower() or "<none>"
            counts[(owner, int(m.group(2), 16), int(m.group(4), 16))] += 1
    return counts


def main():
    logs = [load(a) for a in sys.argv[1:]]
    keys = sorted(set().union(*logs))
    print("owner        id     kind  " + "  ".join(f"log{i + 1}" for i in range(len(logs))))
    for k in keys:
        row = [c[k] for c in logs]
        mark = "" if len(set(row)) == 1 else "   <-- differs"
        print(f"{k[0]:<12} {k[1]:#06x} {k[2]:#5x}  " + "  ".join(f"{n:4}" for n in row) + mark)


if __name__ == "__main__":
    main()

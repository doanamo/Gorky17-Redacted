#!/usr/bin/env python3 -I
"""Compares the item objects of two `--dump-items` logs, hero by hero.

Usage: Tools/Analysis/Scripts/CompareItems.py LOG_A FRAME_A LOG_B FRAME_B [HERO_NAME ...]

Reads the `gorky17: items frame N:` blocks (testing/studies.rs, dump_items) and prints, for each hero
(default: sullivan), every item id the hero owns in A and B with kind, count and place, and marks
the ids that only one of the two has.
"""
import re
import sys


def load(path, frame):
    items, on = [], False
    for line in open(path, errors="replace"):
        if line.startswith(f"gorky17: items frame {frame}:") and line.rstrip().endswith(":"):
            on = True
            continue
        if on and line.startswith("gorky17: items frame"):
            break
        if on:
            m = re.search(r"item (0x[0-9a-f]+) id58=(0x[0-9a-f]+) owner=(\S*) kind=(0x[0-9a-f]+) count=(\d+) place=(0x[0-9a-f]+) deleted=(0x[0-9a-f]+) ammo=(0x[0-9a-f]+)", line)
            if m:
                items.append(dict(zip(("addr", "id", "owner", "kind", "count", "place", "deleted", "ammo"), m.groups())))
    return items


def main():
    a_log, a_frame, b_log, b_frame, *heroes = sys.argv[1:]
    a, b = load(a_log, a_frame), load(b_log, b_frame)
    print(f"A: {len(a)} objects, B: {len(b)} objects")
    for hero in heroes or ["sullivan"]:
        ha = {i["id"]: i for i in a if i["owner"].lower() == hero}
        hb = {i["id"]: i for i in b if i["owner"].lower() == hero}
        print(f"== {hero}: A {len(ha)} items, B {len(hb)} items")
        for id_ in sorted(set(ha) | set(hb), key=lambda x: int(x, 16)):
            fa, fb = ha.get(id_), hb.get(id_)
            def d(i): return "-" if i is None else f"kind {i['kind']} count {i['count']} place {i['place']} ammo {i['ammo']}"
            mark = "ONLY A" if fb is None else "ONLY B" if fa is None else ""
            print(f"  {id_:>6}  A: {d(fa):55} B: {d(fb):55} {mark}")


main()

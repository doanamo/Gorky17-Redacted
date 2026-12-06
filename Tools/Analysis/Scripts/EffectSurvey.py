#!/usr/bin/env python3 -I
"""Reads a SurveyWeapon.sh log (the runtime's --log-objects lines) and lists the effect classes a
weapon creates: objects first seen after the first logged drawing, grouped by vtable, with the
class's draw entries (vtable +0x50 and +0x54, read from the exe) and the float triples (x, y, z at
consecutive offsets) that change together on at least MIN drawings: the candidates for
effects.rs's KINDS table.

Usage: Tools/Analysis/Scripts/EffectSurvey.py LOG [MIN (default 3)] [EXE (default: the game folder's)]
Prints one block per class: "class 0xVT: N objects, drawings A-B, entries +0x50 X +0x54 Y" and
a line per triple "  triple +0xOFF: changes N, first (x,y,z) last (x,y,z)".
"""
import collections
import re
import struct
import sys
import os
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from GameFolder import game_folder  # noqa: E402

OBJ = re.compile(r"objects: draw (\d+) obj (0x[0-9a-f]+) vt (0x[0-9a-f]+)(.*)$")
FIELD = re.compile(r" (0x[0-9a-f]+)=(0x[0-9a-f]+)>(0x[0-9a-f]+)\(")


def f(h):
    return struct.unpack("<f", struct.pack("<I", int(h, 16)))[0]


def entries(exe, vt):
    sys.path.insert(0, __file__.rsplit("/", 1)[0])
    from ReadPE32 import Image
    image = Image(exe)
    base = int(vt, 16)
    return [image.u32(base + o) for o in (0x50, 0x54)]


def main():
    log = sys.argv[1]
    low = int(sys.argv[2]) if len(sys.argv) > 2 else 3
    exe = sys.argv[3] if len(sys.argv) > 3 else game_folder("gorky17.exe")
    first_draw = None
    seen = {}
    for line in open(log, errors="replace"):
        m = OBJ.search(line)
        if not m:
            continue
        n, o, v, rest = int(m[1]), m[2], m[3], m[4]
        first_draw = n if first_draw is None else first_draw
        e = seen.setdefault(o, {"vt": v, "first": n, "last": n, "fields": collections.defaultdict(list)})
        e["last"] = n
        for fm in FIELD.finditer(rest):
            e["fields"][int(fm[1], 16)].append((n, f(fm[2]), f(fm[3])))
    classes = collections.defaultdict(list)
    for o, e in seen.items():
        if e["first"] > first_draw:
            classes[e["vt"]].append((o, e))
    for vt, objs in sorted(classes.items()):
        try:
            en = entries(exe, vt)
            ent = f"+0x50 {en[0]:#x} +0x54 {en[1]:#x}"
        except Exception as ex:  # noqa: BLE001
            ent = f"(entries unreadable: {ex})"
        print(f"class {vt}: {len(objs)} objects, drawings {min(e['first'] for _, e in objs)}-{max(e['last'] for _, e in objs)}, entries {ent}")
        o, e = max(objs, key=lambda p: len(p[1]["fields"]))
        offsets = sorted(k for k, v in e["fields"].items() if len(v) >= low)
        for k in offsets:
            if k + 4 in e["fields"] and k + 8 in e["fields"] and len(e["fields"][k + 4]) >= low and len(e["fields"][k + 8]) >= low:
                tr = [e["fields"][k + i] for i in (0, 4, 8)]
                first = tuple(round(t[0][1], 1) for t in tr)
                last = tuple(round(t[-1][2], 1) for t in tr)
                print(f"  {o} triple +{k:#x}: changes {len(tr[0])}, first {first} last {last}")
    print(f"RESULT classes={len(classes)}")


main()

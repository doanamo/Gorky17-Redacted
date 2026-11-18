#!/usr/bin/env python3
"""FindVTable.py: the vtables that hold a function (for finding a mode object's other functions).

Usage: python3 -I FindVTable.py ADDRESS [VTABLES_JSON]
Reads Tools/Analysis/Output/VTables.json (RebuildAnalysis.sh) and prints, for every vtable with
ADDRESS among its entries: its address, its entries (names from FunctionNames.txt) and the
instructions that refer to it (a constructor stores it in the object). Ends with
"RESULT vtables=N".
"""
import json
import os
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__)))))
want = int(sys.argv[1], 16)
path = sys.argv[2] if len(sys.argv) > 2 else os.path.join(ROOT, "Tools", "Analysis", "Output", "VTables.json")
names = {}
for line in open(os.path.join(ROOT, "Tools", "Analysis", "FunctionNames.txt")):
    p = line.split()
    if len(p) >= 2 and p[0].startswith("0x"):
        names[int(p[0], 16)] = p[1]
found = 0
for v in json.load(open(path)):
    targets = [int(e["target"], 16) for e in v["entries"]]
    if want not in targets:
        continue
    found += 1
    print(f"vtable {v['address']} ({v['length']} entries), referred to from {' '.join(v['refsFrom'])}")
    for i, t in enumerate(targets):
        print(f"    +{4 * i:#04x} {t:#010x} {names.get(t, '?')}")
print(f"RESULT vtables={found}")

"""Step 3 input: list every vtable entry that points to code without a function.

Reads the VTables.json written by FindVTables.java and writes one hex address per line
(entries of tables classified "vtable" whose target is "orphan" or "undefined").

Usage: python3 -I Tools/Analysis/Scripts/MakeVTableTargets.py <VTables.json> <VTableTargets.txt>
"""
import collections
import json
import sys


def main(vtables_path, out_path):
    targets = {}
    for table in json.load(open(vtables_path)):
        if table["kind"] != "vtable":
            continue
        for entry in table["entries"]:
            if entry["class"] in ("orphan", "undefined"):
                targets[entry["target"]] = entry["class"]
    with open(out_path, "w") as f:
        for address in sorted(targets, key=lambda a: int(a, 16)):
            f.write(address + "\n")
    aligned = sum(int(a, 16) % 16 == 0 for a in targets)
    print(f"{len(targets)} targets {dict(collections.Counter(targets.values()))}, "
          f"{aligned} on a 16-byte boundary -> {out_path}")


if __name__ == "__main__":
    main(*sys.argv[1:3])

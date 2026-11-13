"""Step 7: what are the "unreferenced" tables of code pointers from FindVTables.java?

For each table of kind "unreferenced" in VTables.json: is its address stored anywhere in
the raw file, and where do its entries point now (function start, inside a function,
undecoded code, other)? Groups the tables and prints "RESULT ..." lines.

Usage: python3 -I Tools/Analysis/Scripts/UnreferencedTables.py <gorky17.exe> <VTables.json> <Functions.json> <Undefined.json>
"""
import collections
import json
import struct
import sys

sys.path.insert(0, __file__.rsplit("/", 1)[0])
from FindReferences import Owners  # noqa: E402
from ReadPE32 import Image  # noqa: E402


def main(exe, vtables, functions, undefined):
    img = Image(exe)
    owners = Owners(functions, undefined)
    starts = {int(f["entry"], 16) for f in json.load(open(functions))}
    groups = collections.Counter()
    for t in json.load(open(vtables)):
        if t["kind"] != "unreferenced":
            continue
        a = int(t["address"], 16)
        stored = len(img.find_all(struct.pack("<I", a)))
        where = collections.Counter()
        for e in t["entries"]:
            x = int(e["target"], 16)
            o = owners.owner(x)
            where["function-start" if x in starts else "inside-function" if o.startswith("function") else o.replace(" ", "-")] += 1
        main_kind = where.most_common(1)[0][0]
        group = ("startup-table" if 0x51b000 <= a < 0x51bf40 else
                 "dead-class-vtable" if main_kind == "undecoded-code" else
                 "runtime-jump-table" if main_kind == "other" else main_kind)
        groups[group] += 1
        print(f"{a:#x} len {t['length']:3} stored {stored}  entries: {dict(where)}  -> {group}")
    print("RESULT " + " ".join(f"{k}={v}" for k, v in sorted(groups.items())))


if __name__ == "__main__":
    main(*sys.argv[1:5])

"""Who refers to an address? Searches the raw exe, independent of Ghidra.

For each address it reports:
  - where its value is stored as a 4-byte little-endian number (pointer tables, constants)
  - which relative `call`/`jmp` instructions (E8/E9 + rel32) target it
and for every referencing location, what is there: a function (from Functions.json),
undecoded code (from Undefined.json, if given), or something else.

Usage: python3 -I Tools/Analysis/Scripts/FindReferences.py <gorky17.exe> <Functions.json> [--undefined Undefined.json] ADDR [ADDR ...]
"""
import bisect
import json
import struct
import sys

sys.path.insert(0, __file__.rsplit("/", 1)[0])
from ReadPE32 import Image  # noqa: E402


class Owners:
    """Maps an address to the function or undecoded range containing it."""

    def __init__(self, functions_path, undefined_path=None):
        funcs = json.load(open(functions_path))
        self.ranges = sorted((int(r[0], 16), int(r[1], 16), f["entry"]) for f in funcs for r in f["ranges"])
        self.starts = [r[0] for r in self.ranges]
        self.undef = []
        if undefined_path:
            self.undef = sorted((int(u["start"], 16), int(u["end"], 16)) for u in json.load(open(undefined_path)))
        self.ustarts = [u[0] for u in self.undef]

    def owner(self, a):
        i = bisect.bisect_right(self.starts, a) - 1
        if i >= 0 and self.ranges[i][0] <= a <= self.ranges[i][1]:
            return "function " + self.ranges[i][2]
        j = bisect.bisect_right(self.ustarts, a) - 1
        if j >= 0 and self.undef[j][0] <= a <= self.undef[j][1]:
            return "undecoded code"
        return "other"


def references(img, target):
    """(stored_at, called_from) lists of addresses."""
    stored = img.find_all(struct.pack("<I", target))
    called = [site for site, t in img.rel32_targets() if t == target]
    return stored, called


def main(argv):
    undefined = None
    if "--undefined" in argv:
        i = argv.index("--undefined")
        undefined = argv[i + 1]
        argv = argv[:i] + argv[i + 2:]
    exe, functions, *addresses = argv
    img = Image(exe)
    owners = Owners(functions, undefined)
    for text in addresses:
        a = int(text, 16)
        stored, called = references(img, a)
        print(f"{a:#x}: stored as a value at {len(stored)} place(s), target of {len(called)} relative call/jmp")
        for s in stored[:10]:
            print(f"    stored at {s:#x} ({img.section_of(s)}, {owners.owner(s)})")
        for c in called[:10]:
            print(f"    call/jmp at {c:#x} ({owners.owner(c)})")


if __name__ == "__main__":
    main(sys.argv[1:])

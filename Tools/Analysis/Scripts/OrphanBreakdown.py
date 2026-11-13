"""Step 4: what the orphan code (decoded instructions outside any function) is.

Splits the ranges in Orphans.json (from ClassifyOrphans.java) into:
  - startup code for global C++ objects: ranges starting at an entry of MSVC's startup table
    in .data (0x51b000 on, null slots allowed) or at an address its stubs call/jump to
  - C++ exception handler stubs: "mov eax, imm32; jmp" (B8 .. .. .. .. E9)
  - unexplained, by ClassifyOrphans' category
Prints "RESULT <kind> ranges=<n> bytes=<n>" lines.

Usage: python3 -I Tools/Analysis/Scripts/OrphanBreakdown.py <gorky17.exe> <Orphans.json>
"""
import collections
import json
import sys

sys.path.insert(0, __file__.rsplit("/", 1)[0])
from MakeStartupTargets import startup_targets  # noqa: E402
from ReadPE32 import Image  # noqa: E402


def main(exe, orphans_path):
    img = Image(exe)
    entries, startup = startup_targets(img)
    count, size = collections.Counter(), collections.Counter()
    for o in json.load(open(orphans_path)):
        s = int(o["start"], 16)
        b = img.read(s, 6)
        if s in startup:
            kind = "startup"
        elif b and b[0] == 0xB8 and b[5] == 0xE9:
            kind = "exception-stubs"
        else:
            kind = "unexplained-" + o["category"]
        count[kind] += 1
        size[kind] += o["size"]
    print(f"startup table entries: {len(entries)}")
    for k in sorted(count, key=lambda k: -size[k]):
        print(f"RESULT {k} ranges={count[k]} bytes={size[k]}")


if __name__ == "__main__":
    main(*sys.argv[1:3])

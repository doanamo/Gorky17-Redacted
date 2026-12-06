#!/usr/bin/env python3 -I
"""Lists the classes of the game's world objects (the list at 0x63bcb8): every vtable in the exe
whose first two entries are the world object's (0x431d30, 0x431ee0), with the entries the
location's drawing and the tick use: +0x20 (set-up, called when the object is added), +0x24 (the
tick's update), +0x50 (the 3D pass, characters and items) and +0x54 (the late pass: effects).
The empty defaults are shown as "-" (+0x50 0x421300, +0x54 0x430ff0 or 0x421310).

Usage: Tools/Analysis/Scripts/ObjectClasses.py [EXE (default: the game folder's)] [--late]
--late: only the classes with their own +0x54 (the effects pass: effects.rs).
Prints one line per class: "0xVTABLE +0x20 X +0x24 Y +0x50 Z +0x54 W" and
"RESULT classes=N late=L".
"""
import sys

sys.path.insert(0, __file__.rsplit("/", 1)[0])
from ReadPE32 import Image  # noqa: E402
from GameFolder import game_folder  # noqa: E402

FIRST = (0x431D30, 0x431EE0)
EMPTY = {0x50: {0x421300}, 0x54: {0x430FF0, 0x421310}}


def main():
    args = [a for a in sys.argv[1:] if not a.startswith("--")]
    exe = args[0] if args else game_folder("gorky17.exe")
    late_only = "--late" in sys.argv
    image = Image(exe)
    found = []
    for name, start, end, *_ in image.sections:
        if name not in (".rdata", ".data"):
            continue
        for a in range(start, end - 0x58, 4):
            if image.u32(a) == FIRST[0] and image.u32(a + 4) == FIRST[1]:
                found.append(a)
    late = 0
    for v in found:
        e = {o: image.u32(v + o) for o in (0x20, 0x24, 0x50, 0x54)}
        own = e[0x54] not in EMPTY[0x54]
        late += own
        if late_only and not own:
            continue
        show = {o: ("-" if e[o] in EMPTY.get(o, ()) else f"{e[o]:#x}") for o in e}
        print(f"{v:#x} +0x20 {show[0x20]} +0x24 {show[0x24]} +0x50 {show[0x50]} +0x54 {show[0x54]}")
    print(f"RESULT classes={len(found)} late={late}")


main()

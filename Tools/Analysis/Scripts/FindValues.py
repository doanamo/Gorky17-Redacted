#!/usr/bin/env python3
"""FindValues.py: finds 32-bit values in a saved globals file (`--save-globals`, testing/studies.rs).

Usage: python3 -I FindValues.py GLOBALS.bin VALUE [VALUE...]
A VALUE is an integer (640, 0x280) or a float with a dot or an `f` (320.0, 427f). Prints each
4-byte-aligned address holding it (the file starts at testing/studies.rs GLOBALS' first address,
0x51b000) and a count per value. Used for widescreen: which globals still hold 640 or 320
after the game was given a wider screen.
"""
import struct
import sys

BASE = 0x51B000

data = open(sys.argv[1], "rb").read()
for text in sys.argv[2:]:
    if "." in text or text.endswith("f"):
        raw = struct.pack("<f", float(text.rstrip("f")))
    else:
        raw = struct.pack("<I", int(text, 0) & 0xFFFFFFFF)
    hits = [BASE + i for i in range(0, len(data) - 3, 4) if data[i:i + 4] == raw]
    print(f"{text}: {len(hits)}: " + " ".join(f"{a:#x}" for a in hits[:40]))

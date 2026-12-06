#!/usr/bin/env python3
"""BattleImages.py: the size of every battle's background picture (widescreen: can a battle be
shown wider than 640 without going past its scenery?).

Battle folders are dat/NN__* in the game folder (two underscores). Their sprite.dat is an archive: a 32-byte
header (the file count first), then 128 bytes per file (offset, size, 8 bytes of time, the name).
The background is `background\\<battle>.jpg` (with `<battle>.zbf` next to it, its depths). Prints
each battle's JPEG size (from the SOF marker, walking the segments from the start) and a summary;
with an output folder, also saves the JPEGs there (never into the game folder).
Usage: python3 -I BattleImages.py [OUT_DIR]
"""
import glob
import os
import struct
import sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from GameFolder import game_folder  # noqa: E402


def files(d):
    count = struct.unpack_from("<I", d, 0)[0]
    for i in range(count):
        e = 32 + 128 * i
        off, size = struct.unpack_from("<II", d, e)
        name = d[e + 16:e + 128].split(b"\0")[0].decode("latin-1")
        yield name, d[off:off + size]


def jpeg_size(j):
    i = 2
    while i + 9 < len(j):
        if j[i] != 0xFF:
            return None
        marker = j[i + 1]
        if marker in (0xC0, 0xC1, 0xC2):
            h, w = struct.unpack_from(">HH", j, i + 5)
            return w, h
        if marker == 0xD8 or 0xD0 <= marker <= 0xD7:
            i += 2
            continue
        i += 2 + struct.unpack_from(">H", j, i + 2)[0]
    return None


out = sys.argv[1] if len(sys.argv) > 1 else None
sizes = {}
battles = sorted(glob.glob(game_folder("dat", "*__*")))
for folder in battles:
    battle = os.path.basename(folder)
    d = open(os.path.join(folder, "sprite.dat"), "rb").read()
    found = None
    for name, data in files(d):
        if name.lower().endswith(".jpg") and name.lower().startswith("background"):
            found = jpeg_size(data)
            if out:
                os.makedirs(out, exist_ok=True)
                open(os.path.join(out, battle + ".jpg"), "wb").write(data)
    w, h = found if found else (0, 0)
    print(f"{battle} {w}x{h}{'' if w > 640 else '  (no room beyond 640)'}")
    sizes[(w, h)] = sizes.get((w, h), 0) + 1
wide = sum(n for (w, h), n in sizes.items() if w > 640)
print(f"RESULT battles={len(battles)} wider-than-640={wide} exactly-640={sum(n for (w, h), n in sizes.items() if w == 640)} unknown={sizes.get((0, 0), 0)}")

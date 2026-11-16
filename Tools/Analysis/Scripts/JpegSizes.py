#!/usr/bin/env python3 -I
"""Lists the JPEG images stored inside game data files and their sizes in pixels.

Usage: Tools/Analysis/Scripts/JpegSizes.py FILE...

For each file: one line per JPEG found (offset, width x height, from its SOF marker), then
"RESULT <file>: <count> JPEGs, sizes <size>:<count>,...". Reads only; the game files are opened
read-only. Used to find out at what resolution the scenery is stored (Phase 4b, filtering).
"""
import collections
import sys

SOF = {0xC0, 0xC1, 0xC2, 0xC3, 0xC5, 0xC6, 0xC7, 0xC9, 0xCA, 0xCB, 0xCD, 0xCE, 0xCF}


def jpeg_size(data, start):
    """Width and height from the first SOF marker after a JPEG's start, or None."""
    i = start + 2
    while i + 9 < len(data):
        if data[i] != 0xFF:
            return None
        marker = data[i + 1]
        if marker == 0xFF:
            i += 1
            continue
        length = int.from_bytes(data[i + 2:i + 4], "big")
        if marker in SOF:
            height = int.from_bytes(data[i + 5:i + 7], "big")
            width = int.from_bytes(data[i + 7:i + 9], "big")
            return width, height
        if marker == 0xDA or length < 2:  # start of scan before any SOF: give up
            return None
        i += 2 + length
    return None


def main():
    for path in sys.argv[1:]:
        with open(path, "rb") as f:
            data = f.read()
        sizes = collections.Counter()
        at = data.find(b"\xff\xd8\xff")
        while at >= 0:
            size = jpeg_size(data, at)
            if size:
                sizes[size] += 1
                print(f"  {path}: JPEG at {at:#x}: {size[0]}x{size[1]}")
            at = data.find(b"\xff\xd8\xff", at + 3)
        listing = ",".join(f"{w}x{h}:{n}" for (w, h), n in sorted(sizes.items(), key=lambda kv: -kv[1]))
        print(f"RESULT {path}: {sum(sizes.values())} JPEGs, sizes {listing}")


if __name__ == "__main__":
    main()

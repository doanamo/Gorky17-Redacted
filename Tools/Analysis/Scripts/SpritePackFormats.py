#!/usr/bin/env python3
"""The pixel format of every sprite pack (dat/<folder>/sprite.dat): the pack's entry `1.bin`
(160 bytes), which the location loader (location_data_load, f_0041dca0) compares with the
screen's to decide whether the pack needs converting. Prints each pack's format (an MD5 prefix),
the entry's size, the pack's size and its folder, then the number of packs and of formats.

A pack starts with a directory of entries: offset, size, 8 more bytes, then the name. The
directory's `1.bin` is found by its name in the pack's first MB.

Usage: SpritePackFormats.py [GAME_FOLDER]   (default: the game folder chosen in the launcher)"""
import glob
import hashlib
import os
import struct
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from GameFolder import game_folder  # noqa: E402


def main():
    game = sys.argv[1] if len(sys.argv) > 1 else game_folder()
    formats = set()
    packs = sorted(glob.glob(os.path.join(game, "dat", "*", "sprite.dat")))
    for path in packs:
        with open(path, "rb") as f:
            head = f.read(1 << 20)
            at = head.find(b"1.bin\0")
            if at < 16:
                print(f"no 1.bin: {path}")
                continue
            offset, size = struct.unpack_from("<II", head, at - 16)
            f.seek(offset)
            fmt = hashlib.md5(f.read(size)).hexdigest()[:12]
        formats.add(fmt)
        print(fmt, size, os.path.getsize(path), os.path.basename(os.path.dirname(path)))
    print(f"{len(packs)} packs, formats: {len(formats)}")


if __name__ == "__main__":
    main()

#!/usr/bin/env python3 -I
"""Prints the game's tuning variables as shipped in the game folder's adjust.kdt (read only).

The first console variable registration loads them (DATAMINE.md, "The developer console"): the
file is a list of records, each a 32-bit length and that many bytes, each byte XORed with its
index x 0x65 + the length x 0x1f (low byte); a record is a line "name value".

Usage: python3 -I Tools/Analysis/Scripts/ReadAdjust.py [PATTERN] [--file ADJUST (default: the game folder's adjust.kdt)]
  PATTERN  a regular expression matched against each line (default: all)
"""
import os
import re
import struct
import sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from GameFolder import game_folder  # noqa: E402

ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "..")


def records(data):
    at = 0
    while at + 4 <= len(data):
        (n,) = struct.unpack_from("<I", data, at)
        at += 4
        raw = data[at:at + n]
        at += n
        yield bytes(b ^ ((i * 0x65 + n * 0x1F) & 0xFF) for i, b in enumerate(raw)).decode("latin1")


def main():
    args = sys.argv[1:]
    path = game_folder("adjust.kdt")
    if "--file" in args:
        i = args.index("--file")
        path = args[i + 1]
        del args[i:i + 2]
    pattern = re.compile(args[0] if args else "", re.I)
    with open(path, "rb") as f:
        data = f.read()
    for line in records(data):
        line = line.rstrip("\0\r\n")
        if pattern.search(line):
            print(line)


if __name__ == "__main__":
    main()

#!/usr/bin/env python3 -I
"""Prints the entries of a vtable in gorky17.exe (read from the file's sections, read-only).

Usage: Tools/Analysis/Scripts/ReadVtable.py ADDRESS [COUNT (default 32)] [EXE (default: the game folder's)]
Prints "+0xOFF 0xTARGET" per entry.
"""
import struct
import sys
import os
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from GameFolder import game_folder  # noqa: E402


def main():
    addr = int(sys.argv[1], 16)
    count = int(sys.argv[2]) if len(sys.argv) > 2 else 32
    exe = sys.argv[3] if len(sys.argv) > 3 else game_folder("gorky17.exe")
    with open(exe, "rb") as f:
        data = f.read()
    pe = struct.unpack_from("<I", data, 0x3c)[0]
    sections = struct.unpack_from("<H", data, pe + 6)[0]
    opt = struct.unpack_from("<H", data, pe + 20)[0]
    base = struct.unpack_from("<I", data, pe + 24 + 28)[0]
    table = pe + 24 + opt
    for i in range(sections):
        s = table + 40 * i
        vsize, vaddr, rsize, raw = struct.unpack_from("<IIII", data, s + 8)
        if base + vaddr <= addr < base + vaddr + max(vsize, rsize):
            off = raw + addr - base - vaddr
            for k in range(count):
                print(f"+{4 * k:#x} {struct.unpack_from('<I', data, off + 4 * k)[0]:#x}")
            return
    sys.exit("address not in a section")


if __name__ == "__main__":
    main()

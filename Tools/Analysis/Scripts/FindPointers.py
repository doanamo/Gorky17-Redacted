#!/usr/bin/env python3
"""FindPointers.py: where gorky17.exe holds a 32-bit pointer to each given address (vtables).

Usage: python3 -I FindPointers.py ADDRESS... [--exe Game/gorky17.exe]
Reads the exe's sections (read-only) and prints, per ADDRESS (hex), every 4-byte-aligned place
in initialized data that holds it, as a virtual address. Ends with "RESULT addresses=N found=M".
"""
import struct
import sys

args = sys.argv[1:]
exe = "Game/gorky17.exe"
if "--exe" in args:
    i = args.index("--exe")
    exe = args[i + 1]
    del args[i:i + 2]
data = open(exe, "rb").read()
pe = struct.unpack_from("<I", data, 0x3c)[0]
count = struct.unpack_from("<H", data, pe + 6)[0]
opt = struct.unpack_from("<H", data, pe + 20)[0]
base = struct.unpack_from("<I", data, pe + 24 + 28)[0]
sections = []
for k in range(count):
    s = pe + 24 + opt + 40 * k
    va, raw_size, raw = struct.unpack_from("<I", data, s + 12)[0], struct.unpack_from("<I", data, s + 16)[0], struct.unpack_from("<I", data, s + 20)[0]
    sections.append((base + va, data[raw:raw + raw_size]))
found = 0
for text in args:
    want = struct.pack("<I", int(text, 16))
    hits = [va + i for va, body in sections for i in range(0, len(body) - 3, 4) if body[i:i + 4] == want]
    found += len(hits)
    print(f"{int(text, 16):#010x}: " + " ".join(f"{h:#x}" for h in hits))
print(f"RESULT addresses={len(args)} found={found}")

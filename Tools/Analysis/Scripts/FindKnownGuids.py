"""Finds known COM GUIDs (interface and class IDs) stored in the exe's data sections.

Uses the GUID name lists that ship with Ghidra (iids.txt, guids.txt). Every 16-byte value in
.rdata/.data that matches a known GUID is reported with its name and address, and with the
code addresses that refer to it (raw 4-byte references in .text).

Usage: python3 -I Tools/Analysis/Scripts/FindKnownGuids.py <gorky17.exe> [ghidra_typeinfo_dir]
"""
import re
import struct
import sys

IMAGE_BASE = 0x400000
DEFAULT_DIR = "/opt/homebrew/opt/ghidra/libexec/Ghidra/Features/Base/data/typeinfo/win32/msvcrt"


def guid_bytes(text):
    a, b, c, d, e = text.split("-")
    return struct.pack("<IHH", int(a, 16), int(b, 16), int(c, 16)) + bytes.fromhex(d + e)


def main(exe, typeinfo=DEFAULT_DIR):
    known = {}
    for name in ("iids.txt", "guids.txt"):
        for line in open(f"{typeinfo}/{name}", errors="replace"):
            m = re.match(r"([0-9A-Fa-f]{8}-[0-9A-Fa-f]{4}-[0-9A-Fa-f]{4}-[0-9A-Fa-f]{4}-[0-9A-Fa-f]{12})\s+(\S+)", line)
            if m:
                known.setdefault(guid_bytes(m.group(1)), m.group(2))
    data = open(exe, "rb").read()
    pe = struct.unpack_from("<I", data, 0x3c)[0]
    first = pe + 24 + struct.unpack_from("<H", data, pe + 20)[0]
    secs = []
    for i in range(struct.unpack_from("<H", data, pe + 6)[0]):
        s = first + i * 40
        name = data[s:s + 8].rstrip(b"\0").decode()
        vs, va, rs, ro = struct.unpack_from("<IIII", data, s + 8)
        secs.append((name, IMAGE_BASE + va, ro, rs))
    text = next(s for s in secs if s[0] == ".text")
    code = data[text[2]:text[2] + text[3]]
    for name, va, ro, rs in secs:
        if name not in (".rdata", ".data", ".data1"):
            continue
        for off in range(0, rs - 15, 4):
            g = data[ro + off:ro + off + 16]
            if g in known:
                addr = va + off
                refs, i = [], code.find(struct.pack("<I", addr))
                while i != -1:
                    refs.append(hex(text[1] + i))
                    i = code.find(struct.pack("<I", addr), i + 1)
                print(f"{addr:#x} {name:6} {known[g]:32} referenced from code at: {', '.join(refs[:6]) or '-'}")


if __name__ == "__main__":
    main(*sys.argv[1:3])

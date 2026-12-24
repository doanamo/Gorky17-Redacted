#!/usr/bin/env python3
"""The object classes drawn as characters (smooth models, Runtime/Models.md, "Which parts are
smoothed"): every vtable whose draw entry (+0x50) is character_draw (f_0042a2e0),
the function that stores it (its constructor or a factory), and the strings that function and the
functions it calls push (push imm32 of an address inside a data section holding text): class
and model names.

Usage: python3 -I Tools/Analysis/Scripts/CharacterClasses.py [VTABLES_JSON]
Reads Tools/Analysis/Output/VTables.json and Functions.json (RebuildAnalysis.sh) and
the game folder's gorky17.exe (read only). Ends with "RESULT classes=N".
"""
import json
import os
import struct
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__)))))
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from ReadPE32 import Image  # noqa: E402
from GameFolder import game_folder  # noqa: E402

CHARACTER_DRAW = 0x0042A2E0
OUT = os.path.join(ROOT, "Tools", "Analysis", "Output")


def text_at(img, address):
    """The C string at address, if it looks like text (4+ printable bytes), else None."""
    try:
        raw = img.read(address, 64)
    except Exception:
        return None
    if raw is None:
        return None
    end = raw.find(b"\0")
    if end < 4:
        return None
    s = raw[:end]
    if all(32 <= b < 127 for b in s):
        return s.decode()
    return None


def main():
    vtables = json.load(open(sys.argv[1] if len(sys.argv) > 1 else os.path.join(OUT, "VTables.json")))
    functions = json.load(open(os.path.join(OUT, "Functions.json")))
    starts = sorted((int(f["entry"], 16), int(f.get("size", 0))) for f in functions)
    img = Image(game_folder("gorky17.exe"))

    def function_of(address):
        best = None
        for s, n in starts:
            if s <= address:
                best = (s, n)
            else:
                break
        return best

    def strings_in(start, size):
        """Strings pushed in [start, start + size): push imm32 (0x68)."""
        out = []
        code = img.read(start, size)
        for i in range(len(code) - 4):
            if code[i] == 0x68:
                t = text_at(img, struct.unpack_from("<I", code, i + 1)[0])
                if t and t not in out:
                    out.append(t)
        return out

    found = 0
    for v in vtables:
        entries = [int(e["target"], 16) for e in v["entries"]]
        if len(entries) <= 0x50 // 4 or entries[0x50 // 4] != CHARACTER_DRAW:
            continue
        found += 1
        address = int(v["address"], 16)
        refs = [int(r, 16) for r in v.get("refsFrom", [])]
        name18 = entries[0x18 // 4] if len(entries) > 6 else 0
        print(f"class vtable {address:#010x}: entries {len(entries)}, name method (+0x18) {name18:#010x}")
        for r in refs:
            f = function_of(r)
            if f is None:
                continue
            s = strings_in(f[0], f[1])
            print(f"  stored at {r:#010x} in {f[0]:#010x} ({f[1]} bytes): strings {s[:12]}")
    print(f"RESULT classes={found}")


if __name__ == "__main__":
    main()

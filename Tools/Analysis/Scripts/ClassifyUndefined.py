"""Classifies the undefined ranges of .text exported by ExportUndefined.java.

Usage: python3 -I Tools/Analysis/Scripts/ClassifyUndefined.py GAME_FOLDER/gorky17.exe Tools/Analysis/Output/Undefined.json Tools/Analysis/Output/UndefinedClassified.json

For each range: trim 0x90/0xCC padding from both ends, then classify the remaining "core"
by its bytes. Read-only on the exe; writes one JSON file.
"""
import collections
import json
import struct
import sys

IMAGE_BASE = 0x400000
TEXT_START, CODE_END = 0x401000, 0x507442      # real end of code (virtual size of .text)
PAD = (0x90, 0xCC)

# Typical MSVC function openings (byte prefixes)
PROLOGUES = [
    b"\x55\x8b\xec",            # push ebp; mov ebp, esp
    b"\x6a\xff\x68",            # push -1; push <handler>  (C++ exception setup)
    b"\x64\xa1\x00\x00\x00\x00",  # mov eax, fs:[0]
    b"\x83\xec", b"\x81\xec",   # sub esp, N
    b"\x8b\x44\x24", b"\x8b\x4c\x24", b"\x8b\x54\x24",  # mov reg, [esp+N]  (first argument)
    b"\x56\x8b\xf1", b"\x53\x8b\xd9", b"\x57\x8b\xf9",  # push reg; mov reg, ecx  (save `this`)
    b"\x8b\xc1", b"\x8b\x01",   # mov eax, ecx / mov eax, [ecx]
    b"\x53\x56", b"\x56\x57", b"\x51\x56", b"\x55\x56",  # pushes of callee-saved registers
    b"\xa1", b"\x8b\x0d", b"\x8b\x15",  # load of a global
    b"\x33\xc0", b"\xb8",       # xor eax, eax / mov eax, imm
    b"\xc2", b"\xc3",           # ret (tiny stub)
]


def main(exe_path, undefined_path, out_path):
    data = open(exe_path, "rb").read()
    byte = lambda a: data[a - IMAGE_BASE]
    dword = lambda a: struct.unpack_from("<I", data, a - IMAGE_BASE)[0]
    ranges = json.load(open(undefined_path))

    results = []
    for r in ranges:
        s, e = int(r["start"], 16), int(r["end"], 16)
        if s >= CODE_END:
            kind, cs, ce = "section tail (after the code)", s, e
        else:
            e = min(e, CODE_END - 1)
            cs, ce = s, e
            while cs <= ce and byte(cs) in PAD:
                cs += 1
            while ce >= cs and byte(ce) in PAD:
                ce -= 1
            if cs > ce:
                kind = "padding (90/CC only)"
            else:
                core = data[cs - IMAGE_BASE:ce - IMAGE_BASE + 1]
                n_dwords = len(core) // 4
                ptrs = sum(TEXT_START <= dword(cs + 4 * i) < CODE_END for i in range(n_dwords))
                if n_dwords >= 2 and ptrs >= 0.9 * n_dwords:
                    kind = "pointer table (switch jump table?)"
                elif len(core) >= 4 and max(core) < 64:
                    kind = "index table (small byte values)"
                elif all(x == 0 for x in core):
                    kind = "zeros"
                elif cs % 16 == 0 and any(core.startswith(p) for p in PROLOGUES):
                    kind = "function-like (aligned + typical opening)"
                elif r["refs"]:
                    kind = "referenced, other"
                else:
                    kind = "other"
        results.append({"start": r["start"], "end": r["end"], "size": r["size"],
                        "coreStart": hex(cs), "coreSize": max(0, ce - cs + 1),
                        "kind": kind, "refs": r["refs"]})

    json.dump(results, open(out_path, "w"), indent=1)
    count, size, core = collections.Counter(), collections.Counter(), collections.Counter()
    for x in results:
        count[x["kind"]] += 1
        size[x["kind"]] += x["size"]
        core[x["kind"]] += x["coreSize"]
    total = sum(size.values())
    print(f"{'kind':44} {'ranges':>6} {'bytes':>7} {'share':>6} {'core bytes':>10}")
    for k in sorted(count, key=lambda k: -size[k]):
        print(f"{k:44} {count[k]:6} {size[k]:7} {100 * size[k] / total:5.1f}% {core[k]:10}")
    print(f"total {total} bytes")
    for k in count:
        if k.startswith(("padding", "section")):
            continue
        ex = sorted((x for x in results if x["kind"] == k), key=lambda x: -x["coreSize"])[:4]
        print(f"  {k}: " + ", ".join(f"{x['coreStart']} ({x['coreSize']} B)" for x in ex))


if __name__ == "__main__":
    main(*sys.argv[1:4])

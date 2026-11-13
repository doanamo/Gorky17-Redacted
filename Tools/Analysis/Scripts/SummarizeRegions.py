"""Summarizes the parts of .text (game code, libraries, C runtime) and which imported
Windows functions each part calls.

Regions are given as name=start_hex pairs in address order; each runs to the next start.
Functions named Unwind@/Catch@ (exception pieces of game functions) are counted as "game"
wherever they sit.

Calls made *by* import thunks (tiny `jmp [import]` functions the linker places at the end of
.text) are skipped: they would credit the thunk's location instead of the real caller.
With the exe given, imports that are never called directly are listed too.

Usage: python3 -I Tools/Analysis/Scripts/SummarizeRegions.py <Functions.json> <CallGraph.json> <gorky17.exe> \
           game=0x401000 libjpeg=0x4e4ce0 crt=0x4f6163
"""
import collections
import json
import struct
import sys


def pe_imports(path):
    """All imported functions of a PE file, as 'dll!name'."""
    d = open(path, 'rb').read()
    pe = struct.unpack_from('<I', d, 0x3c)[0]
    opt = pe + 24
    first = opt + struct.unpack_from('<H', d, pe + 20)[0]
    secs = [struct.unpack_from('<IIII', d, first + i * 40 + 8) for i in range(struct.unpack_from('<H', d, pe + 6)[0])]
    def off(rva):
        for vs, va, rs, ro in secs:
            if va <= rva < va + max(vs, rs):
                return rva - va + ro
    out, p = [], off(struct.unpack_from('<I', d, opt + 104)[0])
    while True:
        ilt, _, _, name, iat = struct.unpack_from('<IIIII', d, p)
        p += 20
        if not name:
            return out
        dll = d[off(name):].split(b'\0')[0].decode()
        q = off(ilt or iat)
        while True:
            e = struct.unpack_from('<I', d, q)[0]
            q += 4
            if not e:
                break
            fn = '#%d' % (e & 0xffff) if e & 0x80000000 else d[off(e) + 2:].split(b'\0')[0].decode()
            out.append(f'{dll}!{fn}')


def main(functions_path, callgraph_path, exe_path, *region_args):
    regions = [(name, int(start, 16)) for name, start in (a.split("=") for a in region_args)]
    funcs = json.load(open(functions_path))
    calls = json.load(open(callgraph_path))
    pieces = {f["entry"] for f in funcs if f["name"].startswith(("Unwind@", "Catch@"))}
    thunks = {f["entry"] for f in funcs if f["thunk"]}

    def region_of(entry):
        if entry in pieces:
            return regions[0][0]
        a = int(entry, 16)
        name = regions[0][0]
        for n, start in regions:
            if a >= start:
                name = n
        return name

    count, size, named = collections.Counter(), collections.Counter(), collections.Counter()
    for f in funcs:
        r = region_of(f["entry"])
        count[r] += 1
        size[r] += f["size"]
        if f["source"] != "DEFAULT" and f["entry"] not in pieces:
            named[r] += 1
    print(f"{'region':10} {'functions':>9} {'bytes':>8} {'named':>6}")
    for n, _ in regions:
        print(f"{n:10} {count[n]:9} {size[n]:8} {named[n]:6}")

    used = collections.defaultdict(collections.Counter)    # import -> region -> call sites
    for c in calls:
        if "import" in c and c["caller"] not in thunks:
            used[c["import"]][region_of(c["caller"])] += 1
    by_set = collections.defaultdict(list)
    for imp, regs in used.items():
        by_set[" + ".join(sorted(regs))].append(imp)
    print(f"\n{len(used)} imported functions are called; by which parts:")
    for key in sorted(by_set, key=lambda k: -len(by_set[k])):
        imps = sorted(by_set[key])
        print(f"  {key} ({len(imps)}): " + ", ".join(i.split("!")[1] for i in imps))
    all_imports = pe_imports(exe_path)
    called = {i.split("!")[1].lower() for i in used}
    never = [i for i in all_imports if i.split("!")[1].lower() not in called]
    print(f"\n{len(all_imports)} imports in the exe; never called directly ({len(never)}): " + ", ".join(never))


if __name__ == "__main__":
    main(*sys.argv[1:])

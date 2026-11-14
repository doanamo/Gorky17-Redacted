"""Shows the arguments pushed before every call to given imported functions or game functions.

For each call site (from CallGraph.json), the instructions just before the call are
disassembled with macOS's objdump, and every pushed / loaded address constant is resolved:
to a string if it points at text, to a GUID if 16 bytes look like one.

Usage: python3 -I Tools/Analysis/Scripts/ShowCallArguments.py <gorky17.exe> <CallGraph.json> Import1 [Import2 ...]
       (import names as in CallGraph.json, e.g. LoadLibraryA GetProcAddress CoCreateInstance,
       or game function addresses, e.g. 0x417130: every direct call to that function)
"""
import json
import re
import struct
import subprocess
import sys

IMAGE_BASE = 0x400000


def sections(data):
    pe = struct.unpack_from("<I", data, 0x3c)[0]
    first = pe + 24 + struct.unpack_from("<H", data, pe + 20)[0]
    out = []
    for i in range(struct.unpack_from("<H", data, pe + 6)[0]):
        s = first + i * 40
        vs, va, rs, ro = struct.unpack_from("<IIII", data, s + 8)
        out.append((IMAGE_BASE + va, IMAGE_BASE + va + max(vs, rs), ro, rs))
    return out


def read(data, secs, addr, n):
    for start, end, ro, rs in secs:
        if start <= addr < end and addr - start + n <= rs:
            return data[ro + addr - start: ro + addr - start + n]
    return None


def describe(data, secs, addr):
    if secs[0][0] <= addr < secs[0][1]:
        return None  # constants pointing into the code section are not data arguments
    raw = read(data, secs, addr, 64)
    if raw is None:
        return None
    text = raw.split(b"\0")[0]
    if len(text) >= 3 and all(32 <= b < 127 for b in text):
        return '"' + text.decode() + '"'
    g = read(data, secs, addr, 16)
    if g and any(g) and len(set(g)) > 4:
        a, b, c = struct.unpack_from("<IHH", g)
        return "GUID {%08X-%04X-%04X-%s-%s}" % (a, b, c, g[8:10].hex().upper(), g[10:16].hex().upper())
    return None


def main(exe, callgraph, *imports):
    data = open(exe, "rb").read()
    secs = sections(data)
    addrs = {int(i, 16) for i in imports if i.startswith("0x")}

    def name(c):
        return c["import"].split("!")[1] if "import" in c else f"FUN_{int(c['callee'], 16):08x}"

    calls = [c for c in json.load(open(callgraph))
             if ("import" in c and name(c) in imports) or (c["callee"] != "external" and int(c["callee"], 16) in addrs)]
    for c in sorted(calls, key=lambda c: (name(c), int(c["site"], 16))):
        site = int(c["site"], 16)
        out = subprocess.run(["objdump", "-d", "--x86-asm-syntax=intel", f"--start-address={site - 40:#x}",
                              f"--stop-address={site:#x}", exe], capture_output=True, text=True).stdout
        lines = [l for l in out.splitlines() if re.match(r"^\s*[0-9a-f]+:", l)]
        found = []
        for l in lines[-8:]:
            for m in re.finditer(r"0x([0-9a-f]{6,8})", l.split("\t", 2)[-1]):
                d = describe(data, secs, int(m.group(1), 16))
                if d:
                    found.append(d)
        print(f"{name(c):18} at {c['site']} (in {c['caller']}): {', '.join(found) or '(no constant arguments)'}")


if __name__ == "__main__":
    main(*sys.argv[1:])

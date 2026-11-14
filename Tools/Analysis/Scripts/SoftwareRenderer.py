"""Is "Software Renderer" the game's own rasterizer? Corrects Phase 1 step 12.

Step 12 saw that the device list gets one extra entry named "Software Renderer" and that the game
sets up Direct3D in every mode, and concluded the option was Direct3D's own software device.
This follows the drawing code instead, from raw bytes:

1. name:   which code copies the "Software Renderer" string, and into which device entry
           (the `mov edi, imm32` that is the destination of the next `rep movsd`).
2. flag:   where the game compares the chosen device with that entry
           (`cmp reg, entry; sete al; ...; mov [flag], eax`).
3. triangles: the functions that call the given rasterizer functions (the ones that hand the
           span routines to the drawing functions). For each: does it read the flag, and how
           many Direct3D draw calls does it contain: `call [reg+0x70]` (DrawPrimitive) or
           `call [reg+0x74]` (DrawIndexedPrimitive), methods 28 and 29 of IDirect3DDevice3,
           whose arguments start with `push <primitive type>; push [vertex format]` (the
           format is a global: the script prints its address, the same at every site).

Prints "RESULT ..." lines.

Usage: python3 -I Tools/Analysis/Scripts/SoftwareRenderer.py <gorky17.exe> <Functions.json>
           <CallGraph.json> RASTERIZER [RASTERIZER ...]
"""
import json
import struct
import sys

sys.path.insert(0, __file__.rsplit("/", 1)[0])
from ReadPE32 import Image  # noqa: E402

NAME = b"Software Renderer\0"


def load_functions(path):
    out = []
    for f in json.load(open(path)):
        out.append((int(f["entry"], 16), [(int(a, 16), int(b, 16)) for a, b in f["ranges"]]))
    return out


def owner(functions, addr):
    for entry, ranges in functions:
        if any(a <= addr <= b for a, b in ranges):
            return entry
    return None


def function_bytes(img, functions, entry):
    """(start, bytes) for each range of the function."""
    ranges = next(r for e, r in functions if e == entry)
    return [(a, img.read(a, b - a + 1)) for a, b in ranges]


METHODS = {0x70: "DrawPrimitive", 0x74: "DrawIndexedPrimitive"}
PRIMITIVES = {4: "triangle list", 5: "triangle strip", 6: "triangle fan"}


def draw_call(code, i):
    """For the vtable call at code[i]: (primitive type, vertex format global) if the bytes just
    before push a triangle primitive type and then the global vertex format (the last two
    arguments pushed before `this`), else None."""
    before = code[max(0, i - 0x20):i]
    prim = None
    for j in range(len(before) - 1):
        if before[j] == 0x6A and before[j + 1] in PRIMITIVES:
            prim = PRIMITIVES[before[j + 1]]                            # the last push imm8
    fmt = None
    for j in range(len(before) - 5):
        if before[j] == 0xA1:                                           # mov eax, [abs32]
            fmt = struct.unpack_from("<I", before, j + 1)[0]
        elif before[j] == 0x8B and before[j + 1] in (0x0D, 0x15, 0x1D, 0x35, 0x3D):
            fmt = struct.unpack_from("<I", before, j + 2)[0]            # mov reg, [abs32]
    return (prim, fmt) if prim and fmt else None


def main(argv):
    img = Image(argv[0])
    functions = load_functions(argv[1])
    graph = json.load(open(argv[2]))
    rasterizers = [int(a, 16) for a in argv[3:]]

    # 1. The name and the entry it is copied into.
    names = img.find_all(NAME)
    print(f"string \"Software Renderer\" at: {', '.join(f'{a:#x}' for a in names)}")
    if len(names) != 1:
        print("RESULT software-entry=none")
        return
    name = names[0]
    entry = None
    for site in img.find_all(b"\xbf" + struct.pack("<I", name)):        # mov edi, name
        if not img.is_code(site):
            continue
        func = owner(functions, site)
        # The copy destination: the last `mov edi, imm32` before a `rep movsd`, searched
        # backwards and forwards around the string load (the copy is split by the compiler).
        window = img.read(site - 0x40, 0x80)
        rep = window.find(b"\xf3\xa5", 0x40)
        dests = [window[i + 1:i + 5] for i in range(rep - 5, 0, -1) if window[i] == 0xBF]
        dests = [struct.unpack("<I", d)[0] for d in dests]
        dests = [d for d in dests if d != name and img.section_of(d) != ".text"]
        print(f"name loaded at {site:#x} in {func:#x}; copied into entry {dests[0]:#x}")
        entry = dests[0]
    print(f"RESULT software-entry={entry:#x}")

    # 2. The flag: chosen device == software entry.
    flag = None
    for op in (b"\x81\xf9", b"\x81\xfa", b"\x81\xfb", b"\x81\xfe", b"\x81\xff", b"\x3d"):
        for site in img.find_all(op + struct.pack("<I", entry)):
            if not img.is_code(site):
                continue
            after = img.read(site, 32)
            if b"\x0f\x94\xc0" not in after[:12]:                      # sete al
                continue
            store = after.find(b"\xa3")                                 # mov [flag], eax
            flag = struct.unpack("<I", after[store + 1:store + 5])[0]
            print(f"compare with the entry at {site:#x} in {owner(functions, site):#x}: "
                  f"sete al, stored to {flag:#x}")
    print(f"RESULT software-flag={flag:#x}" if flag else "RESULT software-flag=none")

    # 3. Triangle functions: callers of the rasterizers.
    callers = sorted({int(e["caller"], 16) for e in graph
                      if e["callee"] != "external" and int(e["callee"], 16) in rasterizers})
    flag_bytes = struct.pack("<I", flag)
    both = readers = 0
    formats = set()
    for func in callers:
        reads = draws = 0
        for start, code in function_bytes(img, functions, func):
            i = code.find(flag_bytes)
            while i != -1:
                reads += 1
                i = code.find(flag_bytes, i + 1)
            for i in range(len(code) - 2):
                if not (code[i] == 0xFF and 0x50 <= code[i + 1] <= 0x57 and code[i + 1] != 0x54
                        and code[i + 2] in (0x70, 0x74)):
                    continue
                draw = draw_call(code, i)
                if draw:
                    draws += 1
                    formats.add(draw[1])
                    print(f"  {start + i:#x}: {METHODS[code[i + 2]]}, primitive type {draw[0]}, "
                          f"vertex format read from {draw[1]:#x}")
        calls = [e["site"] for e in graph if e["caller"] == f"0x{func:08x}"
                 and e["callee"] != "external" and int(e["callee"], 16) in rasterizers]
        print(f"triangles {func:#x}: rasterizer calls at {', '.join(calls)}; "
              f"flag read {reads}x; Direct3D draw calls {draws}")
        if reads:
            readers += 1
        if reads and draws:
            both += 1
    print(f"RESULT triangle-functions={len(callers)} reading-flag={readers} with-flag-and-direct3d={both}")
    print(f"RESULT vertex-format-globals={','.join(f'{f:#x}' for f in sorted(formats))}")


if __name__ == "__main__":
    main(sys.argv[1:])

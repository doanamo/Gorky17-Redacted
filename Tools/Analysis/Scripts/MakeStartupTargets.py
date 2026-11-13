"""Step 5 input: startup code for global C++ objects + C++ exception handler stubs.

Reads the raw exe (read-only) and writes one hex address per line:
  1. every code pointer in MSVC's startup table in .data (0x51b000 onwards; null slots are
     allowed, the table ends at the first value that is neither 0 nor a code address),
     plus every address its stubs `call`/`jmp` to (followed through stub chains of the
     shapes "call X; jmp Y", "jmp X" and "mov ecx, imm32; jmp X")
  2. every exception handler stub, found from function prologues "push -1; push <stub>"
     (bytes 6A FF 68 <addr>) where the stub is "mov eax, imm32; jmp" (B8 .. .. .. .. E9)

Usage: python3 -I Tools/Analysis/Scripts/MakeStartupTargets.py <gorky17.exe> <Step5Targets.txt>
"""
import struct
import sys

sys.path.insert(0, __file__.rsplit("/", 1)[0])
from ReadPE32 import Image  # noqa: E402

STARTUP_TABLE = 0x51B000


def startup_targets(img):
    """(table entries, all addresses reached from them through stub chains)."""
    entries, address = [], STARTUP_TABLE
    while True:
        value = img.u32(address)
        if value is not None and img.is_code(value):
            entries.append(value)
        elif value != 0:
            break
        address += 4

    def stub_targets(a):
        out = []
        b = img.read(a, 16)
        i = 0
        if b[i] == 0xE8:                                  # call rel32
            out.append(a + 5 + struct.unpack_from("<i", b, 1)[0])
            i = 5
        if b[i] == 0xB9:                                  # mov ecx, imm32
            i += 5
        if b[i] == 0xE9:                                  # jmp rel32
            out.append(a + i + 5 + struct.unpack_from("<i", b, i + 1)[0])
        return [t for t in out if img.is_code(t)]

    reached, todo = set(), list(entries)
    while todo:
        a = todo.pop()
        if a not in reached:
            reached.add(a)
            todo += stub_targets(a)
    return entries, reached


def exception_stubs(img):
    o = img.offset(img.text_start)
    code = img.data[o:o + (img.code_end - img.text_start)]
    stubs, i = set(), code.find(b"\x6a\xff\x68")
    while i != -1:
        t = struct.unpack_from("<I", code, i + 3)[0]
        b = img.read(t, 6) if img.is_code(t) else None
        if b and b[0] == 0xB8 and b[5] == 0xE9:
            stubs.add(t)
        i = code.find(b"\x6a\xff\x68", i + 1)
    return stubs


def main(exe_path, out_path):
    img = Image(exe_path)
    entries, startup = startup_targets(img)
    stubs = exception_stubs(img)
    targets = startup | stubs
    with open(out_path, "w") as f:
        for t in sorted(targets):
            f.write(hex(t) + "\n")
    print(f"startup entries {len(entries)}, with chain targets {len(startup)}; "
          f"exception stubs {len(stubs)}; total {len(targets)} -> {out_path}")


if __name__ == "__main__":
    main(*sys.argv[1:3])

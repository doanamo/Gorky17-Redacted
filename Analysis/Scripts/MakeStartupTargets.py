"""Step 5 input: startup code for global C++ objects + C++ exception handler stubs.

Reads the raw exe (read-only) and writes one hex address per line:
  1. every code pointer in MSVC's startup table in .data (0x51b000 onwards; null slots are
     allowed, the table ends at the first value that is neither 0 nor a code address),
     plus every address its stubs `call`/`jmp` to (followed through stub chains of the
     shapes "call X; jmp Y", "jmp X" and "mov ecx, imm32; jmp X")
  2. every exception handler stub, found from function prologues "push -1; push <stub>"
     (bytes 6A FF 68 <addr>) where the stub is "mov eax, imm32; jmp" (B8 .. .. .. .. E9)

Usage: python3 -I Analysis/Scripts/MakeStartupTargets.py <gorky17.exe> <Step5Targets.txt>
"""
import struct
import sys

IMAGE_BASE = 0x400000
TEXT_START, CODE_END = 0x401000, 0x507442
TEXT_FILE_OFFSET, TEXT_SIZE = 0x1000, 0x106442
STARTUP_TABLE = 0x51B000


def main(exe_path, out_path):
    data = open(exe_path, "rb").read()
    byte = lambda a: data[a - IMAGE_BASE]
    u32 = lambda a: struct.unpack_from("<I", data, a - IMAGE_BASE)[0]
    i32 = lambda a: struct.unpack_from("<i", data, a - IMAGE_BASE)[0]
    is_code = lambda v: TEXT_START <= v < CODE_END

    # 1. Startup table, then follow the stubs
    entries, address = [], STARTUP_TABLE
    while True:
        value = u32(address)
        if is_code(value):
            entries.append(value)
        elif value != 0:
            break
        address += 4

    def stub_targets(a):
        out = []
        if byte(a) == 0xE8:                 # call rel32
            out.append(a + 5 + i32(a + 1))
            a += 5
        if byte(a) == 0xB9:                 # mov ecx, imm32
            a += 5
        if byte(a) == 0xE9:                 # jmp rel32
            out.append(a + 5 + i32(a + 1))
        return [t for t in out if is_code(t)]

    startup, todo = set(), list(entries)
    while todo:
        a = todo.pop()
        if a not in startup:
            startup.add(a)
            todo += stub_targets(a)

    # 2. Exception handler stubs referenced from prologues
    text = data[TEXT_FILE_OFFSET:TEXT_FILE_OFFSET + TEXT_SIZE]
    stubs, i = set(), text.find(b"\x6a\xff\x68")
    while i != -1:
        t = struct.unpack_from("<I", text, i + 3)[0]
        if is_code(t) and byte(t) == 0xB8 and byte(t + 5) == 0xE9:
            stubs.add(t)
        i = text.find(b"\x6a\xff\x68", i + 1)

    targets = startup | stubs
    with open(out_path, "w") as f:
        for t in sorted(targets):
            f.write(hex(t) + "\n")
    print(f"startup entries {len(entries)} (table ends {hex(address)}), with chain targets {len(startup)}; "
          f"exception stubs {len(stubs)}; total {len(targets)} -> {out_path}")


if __name__ == "__main__":
    main(*sys.argv[1:3])

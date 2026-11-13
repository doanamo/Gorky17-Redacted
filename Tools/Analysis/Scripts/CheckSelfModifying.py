"""Step 10: can the exe modify its own code?

Checks the section permissions (is .text writable?) and whether any function that changes
memory protection or writes into code is imported or named as a string (for GetProcAddress).
Prints "RESULT ..." lines.

Usage: python3 -I Tools/Analysis/Scripts/CheckSelfModifying.py <gorky17.exe>
"""
import sys

sys.path.insert(0, __file__.rsplit("/", 1)[0])
from ReadPE32 import Image  # noqa: E402

DANGEROUS = (b"VirtualProtect", b"VirtualProtectEx", b"WriteProcessMemory", b"FlushInstructionCache")


def main(exe):
    img = Image(exe)
    for name, start, end, roff, rsize, flags, vsize in img.sections:
        perms = "".join(p for p, bit in (("R", 0x40000000), ("W", 0x80000000), ("X", 0x20000000)) if flags & bit)
        print(f"{name:7} {start:#x}-{start + vsize:#x} {perms}")
    text_flags = img.section(".text")[5]
    found = [n.decode() for n in DANGEROUS if n + b"\0" in img.data]
    print(f"RESULT text-writable={'yes' if text_flags & 0x80000000 else 'no'}")
    print(f"RESULT protection-functions-named={','.join(found) if found else 'none'}")


if __name__ == "__main__":
    main(sys.argv[1])

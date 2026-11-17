"""What does the exe hold at an address? Prints the 4 bytes there as hex, a signed integer and a float.

Usage: python3 -I Tools/Analysis/Scripts/ReadValue.py <gorky17.exe> ADDR [ADDR ...]
"""
import struct
import sys

sys.path.insert(0, __file__.rsplit("/", 1)[0])
from ReadPE32 import Image  # noqa: E402


def main():
    image = Image(sys.argv[1])
    for text in sys.argv[2:]:
        addr = int(text, 16)
        raw = image.read(addr, 4)
        if raw is None or len(raw) < 4:
            print(f"0x{addr:08x}: not in the file")
            continue
        u, = struct.unpack("<I", raw)
        i, = struct.unpack("<i", raw)
        f, = struct.unpack("<f", raw)
        print(f"0x{addr:08x}: 0x{u:08x} int {i} float {f:g}")


if __name__ == "__main__":
    main()

"""Where is a string in the exe, and which code refers to it?

Prints the address of every occurrence of each string (as a NUL-terminated byte string),
then the functions that use that address (FindReferences.py).

Usage: python3 -I Tools/Analysis/Scripts/FindString.py <gorky17.exe> <Functions.json> TEXT [TEXT ...]
"""
import subprocess
import sys

sys.path.insert(0, __file__.rsplit("/", 1)[0])
from ReadPE32 import Image  # noqa: E402


def main():
    exe, functions, texts = sys.argv[1], sys.argv[2], sys.argv[3:]
    image = Image(exe)
    for text in texts:
        addresses = [a for a in image.find_all(text.encode() + b"\0")]
        print(f"{text}: " + (" ".join(f"0x{a:08x}" for a in addresses) or "not found"))
        if addresses:
            here = __file__.rsplit("/", 1)[0]
            subprocess.run([sys.executable, "-I", f"{here}/FindReferences.py", exe, functions]
                           + [f"0x{a:08x}" for a in addresses], check=False)


if __name__ == "__main__":
    main()

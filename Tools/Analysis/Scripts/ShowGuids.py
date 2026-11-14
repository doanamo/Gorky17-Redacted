"""Prints the GUID stored at each given address of the exe (16 bytes: Data1..Data3 little-endian,
then Data4), in the usual text form, and its name when it is one we know: the DirectShow
multimedia-stream GUIDs the video player uses, which Ghidra's GUID lists (FindKnownGuids.py)
don't have. Names from Microsoft's headers (mmstream.h, amstream.h, ddstream.h).

Usage: python3 -I Tools/Analysis/Scripts/ShowGuids.py <gorky17.exe> ADDRESS [ADDRESS ...]
Prints "RESULT <address> <guid> <name or ?>" per address.
"""
import sys
import uuid

sys.path.insert(0, __file__.rsplit("/", 1)[0])
from ReadPE32 import Image  # noqa: E402

KNOWN = {
    "49c47ce5-9ba4-11d0-8212-00c04fc32c45": "CLSID_AMMultiMediaStream",
    "bebe595c-9a6f-11d0-8fde-00c04fd9189d": "IID_IAMMultiMediaStream",
    "a35ff56a-9fda-11d0-8fdf-00c04fd9189d": "MSPID_PrimaryVideo",
    "a35ff56b-9fda-11d0-8fdf-00c04fd9189d": "MSPID_PrimaryAudio",
    "f4104fce-9a70-11d0-8fde-00c04fd9189d": "IID_IDirectDrawMediaStream",
    "f4104fcf-9a70-11d0-8fde-00c04fd9189d": "IID_IDirectDrawStreamSample",
}


def main(args):
    if len(args) < 2:
        sys.exit(__doc__)
    image = Image(args[0])
    for a in args[1:]:
        g = str(uuid.UUID(bytes_le=image.read(int(a, 16), 16)))
        print(f"RESULT {a} {g} {KNOWN.get(g, '?')}")


if __name__ == "__main__":
    main(sys.argv[1:])

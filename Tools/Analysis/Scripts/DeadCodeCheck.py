"""Step 6: is the undecoded code dead? (the "unreachable island" test)

For every undefined range classified as code ("function-like" or "other" in
UndefinedClassified.json, from ClassifyUndefined.py), check whether its first instruction
is ever referenced: as a stored 4-byte value anywhere in the file, or as the target of a
relative call/jmp. For the call/jmp targets, check where the calling instructions are:
if all of them are in undecoded code too, nothing known leads into the region.
Prints "RESULT ..." lines.

Usage: python3 -I Tools/Analysis/Scripts/DeadCodeCheck.py <gorky17.exe> <Functions.json> <Undefined.json> <UndefinedClassified.json>
"""
import collections
import json
import struct
import sys

sys.path.insert(0, __file__.rsplit("/", 1)[0])
from FindReferences import Owners  # noqa: E402
from ReadPE32 import Image  # noqa: E402

CODE_KINDS = ("function-like (aligned + typical opening)", "other")


def main(exe, functions, undefined, classified):
    img = Image(exe)
    owners = Owners(functions, undefined)
    values = collections.Counter()
    d = img.data
    for i in range(len(d) - 3):
        values[struct.unpack_from("<I", d, i)[0]] += 1
    callers = collections.defaultdict(list)
    for site, target in img.rel32_targets():
        callers[target].append(site)

    ranges = [u for u in json.load(open(classified)) if u["kind"] in CODE_KINDS]
    kinds, size = collections.Counter(), collections.Counter()
    sites = collections.Counter()
    for u in ranges:
        a = int(u["coreStart"], 16)
        if a in callers:
            k = "called-or-jumped-to"
            for s in callers[a]:
                sites[owners.owner(s).split(" ")[0]] += 1
        elif values[a]:
            k = "address-stored-somewhere"
        else:
            k = "never-referenced"
        kinds[k] += 1
        size[k] += u["coreSize"]
    print(f"RESULT code-ranges={len(ranges)} bytes={sum(u['coreSize'] for u in ranges)}")
    for k in sorted(kinds):
        print(f"RESULT {k} ranges={kinds[k]} bytes={size[k]}")
    print("RESULT call-sites-into-undecoded-code " + " ".join(f"{k}={v}" for k, v in sorted(sites.items())))


if __name__ == "__main__":
    main(*sys.argv[1:5])

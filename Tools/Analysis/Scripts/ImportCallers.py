"""Which functions call the given Windows functions, and are they game code or library code?

For every import whose name contains one of the given words, lists the functions that call it
(from the call graph), each marked "game" (below the libjpeg/C runtime boundary 0x4e4ce0, Step 9)
or "library".

Prints one line per import and "RESULT game-callers=N library-callers=M" (distinct functions).

Usage: python3 -I Tools/Analysis/Scripts/ImportCallers.py <CallGraph.json> WORD [WORD ...]
"""
import json
import sys

LIBRARY_START = 0x4E4CE0  # libjpeg 6b, then the MSVC C runtime, up to the end of .text (Step 9)


def main(argv):
    graph = json.load(open(argv[0]))
    words = argv[1:]
    callers = {}
    for e in graph:
        if e["callee"] == "external" and any(w in e["import"] for w in words):
            callers.setdefault(e["import"], set()).add(int(e["caller"], 16))
    game, library = set(), set()
    for name in sorted(callers):
        fs = sorted(callers[name])
        game |= {f for f in fs if f < LIBRARY_START}
        library |= {f for f in fs if f >= LIBRARY_START}
        print(f"{name}: " + ", ".join(f"{f:#x} ({'game' if f < LIBRARY_START else 'library'})" for f in fs))
    print(f"RESULT imports={len(callers)} game-callers={len(game)} library-callers={len(library)}")


if __name__ == "__main__":
    main(sys.argv[1:])

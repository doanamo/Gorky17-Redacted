"""Who calls these functions? Reads Ghidra's call graph (ExportCallGraph.java -> CallGraph.json)
and prints, for each given function, every direct call to it: the calling function and the call
site. Also prints what each given function calls, in address order of the call sites.

Usage: python3 -I Tools/Analysis/Scripts/Callers.py <CallGraph.json> ADDRESS [ADDRESS ...]
Prints "RESULT <address> callers: ..." and "RESULT <address> calls: ..." lines.
"""
import json
import sys


def norm(a):
    # Calls to imported Windows functions have the callee "external".
    return f"{int(a, 16):#010x}" if a.startswith("0x") else a


def main(args):
    if len(args) < 2:
        sys.exit(__doc__)
    edges = json.load(open(args[0]))
    for a in map(norm, args[1:]):
        into = sorted((e["caller"], e["site"]) for e in edges if norm(e["callee"]) == a)
        out = sorted((e["site"], e["callee"]) for e in edges if norm(e["caller"]) == a)
        print(f"RESULT {a} callers: " + (", ".join(f"{c} at {s}" for c, s in into) or "none"))
        print(f"RESULT {a} calls: " + (", ".join(f"{c} at {s}" for s, c in out) or "none"))


if __name__ == "__main__":
    main(sys.argv[1:])

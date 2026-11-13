"""Before WinMain: what runs between the program's entry point and WinMain (milestone M7).

Two kinds of code run first:
  1. The C runtime's startup, from the PE entry point (mainCRTStartup), which calls WinMain
     (FUN_004012a0, Step 14) at the end.
  2. The static initializers: constructors of global C++ objects, listed in MSVC's startup
     table (MakeStartupTargets.startup_targets); the C runtime calls them one by one before
     WinMain.
Follows the call graph (direct calls and jumps, CallGraph.json) from both, without entering
WinMain, and lists the Windows functions reached. A static estimate: calls through pointers
(virtual methods inside constructors) are not in the call graph; running the program shows
the rest.

Usage: python3 -I Tools/Analysis/Scripts/StartupPath.py <gorky17.exe> <Functions.json> <CallGraph.json>
Prints the imports per group and "RESULT ..." lines.
"""
import collections
import json
import struct
import sys

sys.path.insert(0, __file__.rsplit("/", 1)[0])
from MakeStartupTargets import startup_targets  # noqa: E402
from ReadPE32 import Image  # noqa: E402

WINMAIN = 0x4012A0


def main(exe, functions_path, callgraph_path):
    img = Image(exe)
    entry = img.base + struct.unpack_from("<I", img.data, img.opt + 16)[0]
    owner = {}
    for f in json.load(open(functions_path)):
        owner[int(f["entry"], 16)] = f["name"]
    calls = collections.defaultdict(list)
    for e in json.load(open(callgraph_path)):
        caller = int(e["caller"], 16)
        calls[caller].append(e["import"] if e["callee"] == "external" else int(e["callee"], 16))

    def reach(roots):
        seen, imports, todo = set(), collections.Counter(), list(roots)
        while todo:
            f = todo.pop()
            if f in seen or f == WINMAIN:
                continue
            seen.add(f)
            for c in calls.get(f, []):
                if isinstance(c, str):
                    imports[c] += 1
                else:
                    todo.append(c)
        return seen, imports

    table, _ = startup_targets(img)
    groups = [("C runtime startup", [entry]), ("static initializers", table)]
    print(f"entry point {entry:#x} ({owner.get(entry, '?')}); WinMain {WINMAIN:#x} is called from it: "
          f"{WINMAIN in {c for f in reach([entry])[0] for c in calls.get(f, []) if not isinstance(c, str)}}")
    all_imports = set()
    for name, roots in groups:
        seen, imports = reach(roots)
        all_imports |= set(imports)
        print(f"== {name}: {len(roots)} roots, {len(seen)} functions, {len(imports)} Windows functions")
        by_dll = collections.defaultdict(list)
        for imp in sorted(imports):
            dll, fn = imp.split("!")
            by_dll[dll].append(fn)
        for dll, fns in sorted(by_dll.items()):
            print(f"  {dll} ({len(fns)}): {', '.join(fns)}")
        key = "crt" if name.startswith("C") else "initializers"
        print(f"RESULT {key} functions={len(seen)} imports={len(imports)}")
    print(f"RESULT before-winmain imports={len(all_imports)}")


if __name__ == "__main__":
    main(*sys.argv[1:4])

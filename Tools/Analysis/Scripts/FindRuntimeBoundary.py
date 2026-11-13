"""Finds where the statically linked C runtime starts in .text, using the call graph.

Idea: the linker puts library code after the program's own code. Game code calls the
runtime, but the runtime (almost) never calls game code. So for a candidate boundary B,
count call sites in functions at/after B that call functions before B ("back calls").
The real boundary is the lowest B where that count stays near zero.

Functions that belong to game code but sit at the end of .text are ignored on the runtime
side: exception cleanup pieces (Unwind@/Catch@) and exception handler stubs.

Usage: python3 -I Tools/Analysis/Scripts/FindRuntimeBoundary.py <Functions.json> <CallGraph.json> [scan_from_hex]
"""
import json
import sys


def main(functions_path, callgraph_path, scan_from="0x4e0000"):
    funcs = sorted(json.load(open(functions_path)), key=lambda f: int(f["entry"], 16))
    calls = json.load(open(callgraph_path))
    is_game_piece = {f["entry"] for f in funcs if f["name"].startswith(("Unwind@", "Catch@"))}
    entries = [int(f["entry"], 16) for f in funcs]
    name = {int(f["entry"], 16): f["name"] for f in funcs}

    internal = [(int(c["caller"], 16), int(c["callee"], 16)) for c in calls
                if c["callee"] != "external" and c["caller"] not in is_game_piece]
    lo = int(scan_from, 16)
    candidates = [e for e in entries if e >= lo]

    # back[B] = number of call sites from functions >= B to functions < B
    rows = []
    for b in candidates:
        back = [(src, dst) for src, dst in internal if src >= b and dst < b]
        fwd = sum(1 for src, dst in internal if src < b and dst >= b)
        rows.append((b, len(back), fwd, back))

    # lowest boundary with at most `tolerance` back calls
    for tolerance in (0, 1, 2):
        best = min((b for b, n, _, _ in rows if n <= tolerance), default=None)
        if best is not None:
            b, n, fwd, back = next(r for r in rows if r[0] == best)
            print(f"lowest boundary with <= {tolerance} back calls: 0x{b:x} ({name[b]}), "
                  f"back calls {n}, calls from code below into it {fwd}")
            for src, dst in back:
                print(f"    back call: {name.get(src, hex(src))} (0x{src:x}) -> {name.get(dst, hex(dst))} (0x{dst:x})")

    # show how the count behaves around the best boundary
    best = min(b for b, n, _, _ in rows if n <= 1)
    idx = [r[0] for r in rows].index(best)
    print("around it (boundary, back calls, calls into it):")
    for b, n, fwd, _ in rows[max(0, idx - 6):idx + 4]:
        print(f"    0x{b:x} {name[b]:24} back {n:4}  in {fwd:5}")


if __name__ == "__main__":
    main(*sys.argv[1:4])

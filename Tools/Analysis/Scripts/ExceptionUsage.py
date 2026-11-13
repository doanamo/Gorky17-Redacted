"""Step 14: how the exe really uses C++ exceptions.

1. Throw sites: every call to __CxxThrowException@8 (from CallGraph.json). The pushed
   ThrowInfo is found from "push imm32" just before the call; it leads to the thrown types'
   decorated names (ThrowInfo -> CatchableTypeArray -> CatchableType -> TypeDescriptor).
   ThrowInfo 0 means a rethrow ("throw;").
2. Try blocks: every exception handler stub "mov eax, <FuncInfo>; jmp __CxxFrameHandler"
   (MakeStartupTargets.exception_stubs) whose FuncInfo (magic 0x19930520) has try blocks.
   For each catch handler: the caught type (or "..." for catch(...)) and what the handler
   calls (from CallGraph.json). A handler that calls __CxxThrowException@8 passes the error
   on ("throws-on"); the others end the catch and resume after the try ("resumes").
Prints "RESULT ..." lines.

Usage: python3 -I Tools/Analysis/Scripts/ExceptionUsage.py <gorky17.exe> <Functions.json> <CallGraph.json>
"""
import collections
import json
import sys

sys.path.insert(0, __file__.rsplit("/", 1)[0])
from MakeStartupTargets import exception_stubs  # noqa: E402
from ReadPE32 import Image  # noqa: E402

FUNCINFO_MAGIC = 0x19930520


def type_name(img, td):
    """Decorated name stored at TypeDescriptor+8, e.g. '.?AVCMyError@@'."""
    if not td:
        return "..."
    b = img.read(td + 8, 128) or b""
    return b.split(b"\0", 1)[0].decode("latin-1")


def thrown_types(img, throw_info):
    cta = img.u32(throw_info + 12)
    n = img.u32(cta)
    return [type_name(img, img.u32(img.u32(cta + 4 + 4 * i) + 4)) for i in range(n)]


def main(exe, functions, callgraph):
    img = Image(exe)
    names = {int(f["entry"], 16): f["name"] for f in json.load(open(functions))}
    throw_fn = next(a for a, n in names.items() if n == "__CxxThrowException@8")
    edges = json.load(open(callgraph))
    callees = collections.defaultdict(list)
    for e in edges:
        callees[int(e["caller"], 16)].append(e.get("import") or int(e["callee"], 16))
    edges = [e for e in edges if e["callee"] != "external"]

    def name(a):
        return a if isinstance(a, str) else names.get(a, f"{a:#x}")

    print("== throw sites ==")
    kinds = collections.Counter()
    for e in edges:
        if int(e["callee"], 16) != throw_fn:
            continue
        site = int(e["site"], 16)
        before = img.read(site - 16, 16)
        info = None
        if before.endswith(b"\x6a\x00\x6a\x00"):
            info = 0
        else:
            i = before.rfind(b"\x68")
            if i != -1 and i + 5 <= len(before):
                info = int.from_bytes(before[i + 1:i + 5], "little")
        if info == 0:
            what, kind = "rethrow (throw;)", "rethrow"
        elif info is None:
            what, kind = "ThrowInfo not found", "unknown"
        else:
            types = thrown_types(img, info)
            what, kind = f"ThrowInfo {info:#x} types {types}", types[0]
        kinds[kind] += 1
        print(f"site {site:#x} in {name(int(e['caller'], 16))}: {what}")

    print("== try blocks and catch handlers ==")
    funcs_with_try, catches, caught = 0, 0, collections.Counter()
    outcome = collections.Counter()
    for stub in sorted(exception_stubs(img)):
        fi = img.u32(stub + 1)
        if img.u32(fi) != FUNCINFO_MAGIC:
            continue
        n_try, try_map = img.u32(fi + 12), img.u32(fi + 16)
        if not n_try:
            continue
        funcs_with_try += 1
        for t in range(n_try):
            entry = try_map + 20 * t
            n_catch, handlers = img.u32(entry + 12), img.u32(entry + 16)
            for h in range(n_catch):
                ht = handlers + 16 * h
                ctype, handler = type_name(img, img.u32(ht + 4)), img.u32(ht + 12)
                catches += 1
                caught[ctype] += 1
                calls = ", ".join(name(c) for c in callees.get(handler, [])) or "nothing"
                outcome["throws-on" if throw_fn in callees.get(handler, []) else "resumes"] += 1
                print(f"stub {stub:#x} try {t}: catch({ctype}) handler {name(handler)} calls: {calls}")

    print(f"RESULT throw-sites={sum(kinds.values())} " + " ".join(f"{k}={v}" for k, v in sorted(kinds.items())))
    print(f"RESULT functions-with-try={funcs_with_try} catch-handlers={catches} "
          + " ".join(f"catch({k})={v}" for k, v in sorted(caught.items())))
    print("RESULT handlers " + " ".join(f"{k}={v}" for k, v in sorted(outcome.items())))


if __name__ == "__main__":
    main(*sys.argv[1:4])

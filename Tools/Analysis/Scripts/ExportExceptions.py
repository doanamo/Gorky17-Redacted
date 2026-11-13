"""Exceptions.json for the recompiler (milestone M5, Tools/Recompiler/Design.md section 9).

A C++ catch ends by continuing in the function that owns the try block, which may be several
calls up. In the recompiled C, that function needs a resume point, and the C runtime's final
jump to the continuation needs to become a jump back to it. This script finds both in the
exe's own exception tables:

1. Functions with try blocks: every exception handler stub "mov eax, <FuncInfo>; jmp
   __CxxFrameHandler" whose FuncInfo (magic 0x19930520) has try blocks (as in Step 14). The
   function that owns it registers it in its prologue: "push -1; push <stub>; mov eax, fs:[0]"
   (6A FF 68 <stub> 64 A1 00 00 00 00). For each: its catch handlers ("funclets", separate
   functions that return the address to continue at; the recompiler decodes those).
2. Cleanup actions ("unwind map"): every FuncInfo, with or without try blocks, lists one entry
   per state, {toState, action}: a small piece of code that destroys the local objects of that
   state when an exception unwinds the function. The C runtime calls them (call eax), so
   nothing in the code calls them directly and Ghidra may not know them. Each is reported as a
   function entry, inside another function, or in no function; the recompiler adds the ones
   that aren't entries as functions of their own.
3. The continuation jump: the C runtime's _JumpToContinuation ends with
   "mov esp, [ebx-4]; mov ebp, [ebp-4]; jmp eax" (8B 63 FC 8B 6D FC FF E0): restore the
   catching function's stack and frame, then jump. The address of its "jmp eax".

Writes the JSON and prints "RESULT ..." lines.

Usage: python3 -I Tools/Analysis/Scripts/ExportExceptions.py <gorky17.exe> <Functions.json> <Out.json>
"""
import json
import sys

sys.path.insert(0, __file__.rsplit("/", 1)[0])
from MakeStartupTargets import exception_stubs  # noqa: E402
from ReadPE32 import Image  # noqa: E402

FUNCINFO_MAGIC = 0x19930520
CONTINUATION_JUMP = bytes.fromhex("8b63fc8b6dfcffe0")  # mov esp,[ebx-4]; mov ebp,[ebp-4]; jmp eax


def main(exe, functions_path, out_path):
    img = Image(exe)
    functions = json.load(open(functions_path))

    def owner(addr):
        """Entry of the function whose ranges contain addr."""
        hits = [int(f["entry"], 16) for f in functions
                for s, e in f["ranges"] if int(s, 16) <= addr <= int(e, 16)]
        return hits[0] if len(hits) == 1 else None

    try_functions, problems = [], 0
    for stub in sorted(exception_stubs(img)):
        fi = img.u32(stub + 1)
        if img.u32(fi) != FUNCINFO_MAGIC or not img.u32(fi + 12):
            continue
        n_try, try_map = img.u32(fi + 12), img.u32(fi + 16)
        handlers = []
        for t in range(n_try):
            n_catch, table = img.u32(try_map + 20 * t + 12), img.u32(try_map + 20 * t + 16)
            handlers += [img.u32(table + 16 * h + 12) for h in range(n_catch)]
        sites = [a for a in img.find_all(b"\x6a\xff\x68" + stub.to_bytes(4, "little") + b"\x64\xa1\x00\x00\x00\x00")
                 if img.is_code(a)]
        entries = sorted({owner(a) for a in sites})
        if len(entries) != 1 or entries[0] is None:
            print(f"stub {stub:#x}: registered at {[hex(a) for a in sites]}, owners {entries}")
            problems += 1
            continue
        try_functions.append({"entry": f"{entries[0]:#010x}", "stub": f"{stub:#010x}",
                              "handlers": [f"{h:#010x}" for h in handlers]})
        print(f"function {entries[0]:#x}: stub {stub:#x}, catch handlers {', '.join(f'{h:#x}' for h in handlers)}")

    # Cleanup actions from every FuncInfo's unwind map (FuncInfo +4: number of states, +8: map).
    entries = {int(f["entry"], 16) for f in functions}
    infos = {img.u32(stub + 1) for stub in exception_stubs(img)}
    infos = {fi for fi in infos if img.u32(fi) == FUNCINFO_MAGIC}
    magic = [a for a in img.find_all(FUNCINFO_MAGIC.to_bytes(4, "little")) if not img.is_code(a)]
    actions = set()
    for fi in sorted(infos):
        n_states, unwind_map = img.u32(fi + 4), img.u32(fi + 8)
        actions |= {img.u32(unwind_map + 8 * s + 4) for s in range(n_states)} - {0}
    kinds = {"entry": [], "inside": [], "none": []}
    for a in sorted(actions):
        kind = "entry" if a in entries else "inside" if owner(a) is not None or any(
            int(s, 16) <= a <= int(e, 16) for f in functions for s, e in f["ranges"]) else "none"
        kinds[kind].append(a)
    for kind in ("inside", "none"):
        for a in kinds[kind]:
            print(f"cleanup action {a:#x}: {kind}")
    unwind_actions = [f"{a:#010x}" for a in sorted(kinds["inside"] + kinds["none"])]

    jumps = [a for a in img.find_all(CONTINUATION_JUMP) if img.is_code(a)]
    jump_sites = [f"{a + 6:#010x}" for a in jumps]  # the jmp eax after the two movs
    print(f"continuation jump: {', '.join(jump_sites)}")

    json.dump({"tryFunctions": try_functions, "continuationJumps": jump_sites,
               "unwindActions": unwind_actions}, open(out_path, "w"), indent=1)
    print(f"RESULT try-functions={len(try_functions)} catch-handlers={sum(len(f['handlers']) for f in try_functions)} "
          f"problems={problems}")
    print(f"RESULT funcinfos={len(infos)} magic-in-data={len(magic)} cleanup-actions={len(actions)} "
          f"entries={len(kinds['entry'])} inside={len(kinds['inside'])} none={len(kinds['none'])}")
    print(f"RESULT continuation-jumps={','.join(jump_sites)}")


if __name__ == "__main__":
    main(*sys.argv[1:4])

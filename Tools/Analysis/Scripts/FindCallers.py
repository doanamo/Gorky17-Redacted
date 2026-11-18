#!/usr/bin/env python3
"""FindCallers.py: which game function holds an instruction, and who calls a function.

Usage: python3 -I FindCallers.py ADDRESS... [--dir GENERATED_DIR]
For each ADDRESS (hex): the function whose generated C holds the instruction at it, and every
direct `call` of that function (caller function and call address), with names from
Tools/Analysis/FunctionNames.txt. Ends with "RESULT addresses=N".
"""
import glob
import os
import re
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__)))))
args = sys.argv[1:]
gen = os.path.join(ROOT, "Build", "Generated")
if "--dir" in args:
    i = args.index("--dir")
    gen = args[i + 1]
    del args[i:i + 2]
names = {}
for line in open(os.path.join(ROOT, "Tools", "Analysis", "FunctionNames.txt")):
    p = line.split()
    if len(p) >= 2 and p[0].startswith("0x"):
        names[int(p[0], 16)] = p[1]
FUNC = re.compile(r"^(?:static )?void f_([0-9a-f]{8})\(Cpu \*c\)")
INSN = re.compile(r"/\* ([0-9a-f]{8}): (.*?) \*/")
holder, calls = {}, []
for path in sorted(glob.glob(os.path.join(gen, "code_*.c"))):
    cur = None
    for line in open(path, errors="replace"):
        m = FUNC.match(line)
        if m:
            cur = int(m.group(1), 16)
            continue
        m = INSN.search(line)
        if m and cur is not None:
            a = int(m.group(1), 16)
            holder.setdefault(a, cur)
            t = re.match(r"call ([0-9A-F]+)h$", m.group(2))
            if t:
                calls.append((int(t.group(1), 16), cur, a))
name = lambda f: f"f_{f:08x} {names.get(f, '?')}"
for text in args:
    a = int(text, 16)
    f = holder.get(a, a)
    print(f"{a:#010x} in {name(f)}")
    for target, caller, at in calls:
        if target == f:
            print(f"    called by {name(caller)} at {at:#010x}")
print(f"RESULT addresses={len(args)}")

#!/usr/bin/env python3
"""ListCalls.py: the calls a game function makes, in order, with known names.

Usage: python3 -I ListCalls.py FUNCTION_ADDRESS [GENERATED_DIR]
Reads the recompiler's output (Build/Generated/code_*.c, whose comments keep each x86
instruction) and prints each `call` of the function (address: target name), names from
Tools/Analysis/FunctionNames.txt. Ends with "RESULT calls=N".
"""
import glob
import os
import re
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__)))))
fn = sys.argv[1].lower().replace("0x", "").rjust(8, "0")
gen = sys.argv[2] if len(sys.argv) > 2 else os.path.join(ROOT, "Build", "Generated")
names = {}
for line in open(os.path.join(ROOT, "Tools", "Analysis", "FunctionNames.txt")):
    p = line.split()
    if len(p) >= 2 and p[0].startswith("0x"):
        names[int(p[0], 16)] = p[1]
head = re.compile(r"^(?:static )?void f_" + fn + r"\(Cpu \*c\)")
n = 0
for path in sorted(glob.glob(os.path.join(gen, "code_*.c"))):
    inside = False
    for line in open(path, errors="replace"):
        if head.match(line):
            inside = True
            continue
        if inside and line.startswith("}"):
            break
        if inside:
            m = re.search(r"/\* ([0-9a-f]{8}): (call [^*]*?) \*/", line)
            if m:
                n += 1
                t = re.search(r"call ([0-9A-F]+)h", m.group(2))
                name = names.get(int(t.group(1), 16), "?") if t else ""
                print(f"{m.group(1)}: {m.group(2)}  {name}")
    if inside:
        break
print(f"RESULT calls={n}")

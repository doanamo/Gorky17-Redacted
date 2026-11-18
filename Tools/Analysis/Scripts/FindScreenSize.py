#!/usr/bin/env python3
"""FindScreenSize.py: where the game's code knows the screen is 640x480 (for widescreen).

Reads the recompiler's output (Build/Generated/code_*.c, whose comments keep each x86
instruction) and lists, per game function, the instructions that
  - use the immediates 640 (280h), 639 (27Fh), 480 (1E0h), 479 (1DFh), 320 (140h), 240 (F0h),
    or the float constants 640.0 / 480.0 / 320.0 / 240.0 as raw bits;
  - read or write the screen-size globals the camera uses (0x53d52c/0x53d530: the
    surface size; 0x51cbc0/0x51cbc4: the projection's size; 0x53d664/0x53d668).
Immediates like 240 and 320 are common for other reasons, so only functions that also use 640
or 480 (or a global) are listed. Names from Tools/Analysis/FunctionNames.txt are shown.

Usage: python3 -I FindScreenSize.py [GENERATED_DIR] [OUT_FILE]
Prints a summary line: functions with hits, instructions with hits.
"""
import glob
import os
import re
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__)))))
gen = sys.argv[1] if len(sys.argv) > 1 else os.path.join(ROOT, "Build", "Generated")
out = sys.argv[2] if len(sys.argv) > 2 else None

STRONG = re.compile(r"\b(280h|27Fh|1E0h|1DFh|44200000h|43F00000h)\b", re.I)  # 640, 639, 480, 479, 640.0f, 480.0f
WEAK = re.compile(r"\b(140h|0F0h|F0h|43A00000h|43700000h)\b", re.I)  # 320, 240, 320.0f, 240.0f
GLOBALS = re.compile(r"\[(53D52Ch|53D530h|51CBC0h|51CBC4h|53D664h|53D668h)\]", re.I)
FUNC = re.compile(r"^(?:static )?void (f_[0-9a-f]{8})\(Cpu \*c\)")
INSN = re.compile(r"/\* ([0-9a-f]{8}): (.*?) \*/")

names = {}
names_file = os.path.join(ROOT, "Tools", "Analysis", "FunctionNames.txt")
if os.path.exists(names_file):
    for line in open(names_file):
        p = line.split()
        if len(p) >= 2 and p[0].startswith("0x"):
            names["f_" + p[0][2:].lower()] = p[1]

funcs = {}
order = []
for path in sorted(glob.glob(os.path.join(gen, "code_*.c"))):
    cur = None
    for line in open(path, errors="replace"):
        m = FUNC.match(line)
        if m:
            cur = m.group(1)
            if cur not in funcs:
                funcs[cur] = {"strong": [], "weak": [], "glob": []}
                order.append(cur)
            continue
        if cur is None:
            continue
        m = INSN.search(line)
        if not m:
            continue
        addr, text = m.groups()
        if GLOBALS.search(text):
            funcs[cur]["glob"].append((addr, text))
        elif STRONG.search(text):
            funcs[cur]["strong"].append((addr, text))
        elif WEAK.search(text):
            funcs[cur]["weak"].append((addr, text))

def _func_lines(path):
    """(function, instruction comment) pairs of one generated file."""
    cur = None
    for line in open(path, errors="replace"):
        m = FUNC.match(line)
        if m:
            cur = m.group(1)
            continue
        m = INSN.search(line)
        if m and cur:
            yield cur, m.group(2)


# The renderer object (pointer at 0x54b138): its +8/+0xc hold the mode's 640x480. List the
# instructions that read them: a load of [54B138h] into a register, then [reg+8] or [reg+0Ch]
# within the next 8 instructions of the same function (before the register is reloaded).
RENDERER = re.compile(r"mov (e[a-z]x),\[54B138h\]", re.I)
renderer_reads = []
for path in sorted(glob.glob(os.path.join(gen, "code_*.c"))):
    cur, reg, left = None, None, 0
    for line in open(path, errors="replace"):
        m = FUNC.match(line)
        if m:
            cur, reg, left = m.group(1), None, 0
            continue
        m = INSN.search(line)
        if not m or cur is None:
            continue
        addr, text = m.groups()
        r = RENDERER.search(text)
        if r:
            reg, left = r.group(1).lower(), 8
            continue
        if reg and left > 0:
            left -= 1
            if re.search(r"\[" + reg + r"\+(8|0Ch)\]", text, re.I):
                renderer_reads.append((cur, addr, text))
            if re.match(r"(mov|lea|pop|xor) " + reg + r",", text, re.I):
                reg = None

lines = []
nfunc = ninsn = 0
for f in sorted(order):
    h = funcs[f]
    if not h["strong"] and not h["glob"]:
        continue
    nfunc += 1
    hits = sorted(set(h["strong"] + h["glob"] + h["weak"]))
    ninsn += len(hits)
    lines.append(f"{f} {names.get(f, '?')} strong {len(h['strong'])} globals {len(h['glob'])} weak {len(h['weak'])}")
    for a, t in hits:
        lines.append(f"    {a}: {t}")

# The 3D picture's centre x (0x545688, width x 0.5): the functions that write it (the render
# APIs' view set-ups, which work it out from the renderer's width).
centre_writers = sorted({f for path in sorted(glob.glob(os.path.join(gen, "code_*.c")))
                         for f, line in _func_lines(path) if re.search(r"fstp dword ptr \[545688h\]", line, re.I)})
lines.append("view centre writers ([545688h]): " + " ".join(centre_writers))
# Camera code that centres with 320/240: functions that touch the camera's position
# (0x54c158/0x54c15c, or camera_move_to 0x430200) and use 320 or 240 (140h, 0F0h).
CAMERA_USE = re.compile(r"\[54C15[8C]h\]|430200h", re.I)
CENTRE = re.compile(r"\b(140h|0F0h)\b", re.I)
centring = []
for path in sorted(glob.glob(os.path.join(gen, "code_*.c"))):
    per = {}
    for f, line in _func_lines(path):
        c, k = per.setdefault(f, [0, []])
        if CAMERA_USE.search(line):
            per[f][0] += 1
        if CENTRE.search(line) and not line.startswith(("sub esp", "add esp")) and "esp" not in line:
            per[f][1].append(line)
    centring += [(f, v[1]) for f, v in per.items() if v[0] and v[1]]
lines.append("camera code with 320/240 (centring?):")
for f, ins in sorted(centring):
    lines.append(f"    {f} {names.get(f, '?')}: " + " | ".join(ins[:4]))
lines.append("renderer size reads ([54B138h]+8 / +0Ch):")
for f, a, t in renderer_reads:
    lines.append(f"    {f} {names.get(f, '?')} {a}: {t}")
text = "\n".join(lines) + "\n"
if out:
    with open(out, "w") as fh:
        fh.write(text)
else:
    sys.stdout.write(text)
print(f"RESULT functions={nfunc} instructions={ninsn} view-centre-writers={len(centre_writers)} renderer-size-reads={len(renderer_reads)} renderer-size-functions={len(set(f for f, _, _ in renderer_reads))} camera-centring={len(centring)}")

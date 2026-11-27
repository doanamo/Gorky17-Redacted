#!/usr/bin/env python3
"""FunctionNames.py: our names for the game's functions, read from the bridge's declarations.

Every game function we know (or can guess) the purpose of has a `game_functions!` entry in one of
the bridge's area modules (Source/Bridge/src/*.rs, not tests.rs; the format is in macros.rs; each
`game_functions! {` starts a line and its block ends at the first line starting with `}`): one or more `///`
lines, the first saying in one line what the function does, then on one line `sure|guess ADDRESS`
and either a typed signature (`cdecl fn name(...) -> T;`) or `untyped name;`.
  sure   its purpose is established (decompiled and read, or seen in a run)
  guess  a good guess from its calls, strings or callers; confirm or rename later

As a module (the other scripts add this folder to sys.path and import it):
  entries(src=None)  -> [Entry], in file and line order (src: default Source/Bridge/src)
  names(src=None)    -> {address: name}
  read(src=None)     -> ([Entry], [problem]): also the lines that break the format
Usage: python3 -I Tools/Analysis/Scripts/FunctionNames.py [SRC_DIR]
Prints one line per function (address name sure|guess module: description) and
"RESULT names=N".
"""
import collections
import glob
import os
import re
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__)))))
SRC = os.path.join(ROOT, "Source", "Bridge", "src")

Entry = collections.namedtuple("Entry", "address name kind description module path line")

START = re.compile(r"^game_functions!\s*\{\s*$")
HEADER = re.compile(
    r"^\s*(sure|guess)\s+(0x[0-9a-f]{4}_[0-9a-f]{4})\s+"
    r"(?:untyped\s+([A-Za-z_]\w*)\s*;|(?:cdecl|stdcall|thiscall|fastcall)\s+fn\s+([A-Za-z_]\w*)\s*\(.*\)\s*(?:->.*)?;)\s*$"
)
LOOKS_LIKE_HEADER = re.compile(r"^\s*(sure|guess)\b")
DOC = re.compile(r"^\s*///\s?(.*)$")


def read(src=None):
    """The entries of every module in src, and the problems with the format."""
    entries, problems = [], []
    for path in sorted(glob.glob(os.path.join(src or SRC, "*.rs"))):
        module = os.path.splitext(os.path.basename(path))[0]
        if module == "tests":
            continue  # the bridge's unit tests declare fake functions of their own
        inside, doc = False, []
        for n, raw in enumerate(open(path, encoding="utf-8"), 1):
            line = raw.rstrip("\n")
            where = f"{os.path.basename(path)}:{n}"
            if not inside:
                inside = bool(START.match(line))
                if not inside and re.search(r"game_functions!\s*\{", line) and not line.lstrip().startswith("//"):
                    problems.append(f"{where}: a game_functions! block not at the start of a line, which this reader skips")
                continue
            if line.startswith("}"):
                if doc:
                    problems.append(f"{where}: doc comment without an entry at the end of game_functions!")
                inside, doc = False, []
                continue
            d = DOC.match(line)
            if d:
                doc.append(d.group(1).strip())
                continue
            m = HEADER.match(line)
            if m:
                kind, address, untyped, typed = m.groups()
                if not doc or not doc[0]:
                    problems.append(f"{where}: {untyped or typed} has no one-line description (/// before it)")
                entries.append(Entry(int(address.replace("_", ""), 16), untyped or typed, kind,
                                     doc[0] if doc else "", module, path, n))
                doc = []
            elif LOOKS_LIKE_HEADER.match(line):
                problems.append(f"{where}: not 'sure|guess 0xXXXX_XXXX untyped NAME;' or a typed signature: {line.strip()}")
                doc = []
            elif line.strip():
                problems.append(f"{where}: not an entry line: {line.strip()}")
                doc = []
    return entries, problems


def entries(src=None):
    return read(src)[0]


def names(src=None):
    return {e.address: e.name for e in entries(src)}


def main(args):
    found = entries(args[0] if args else None)
    for e in found:
        print(f"{e.address:#010x} {e.name} {e.kind} {e.module}: {e.description}")
    print(f"RESULT names={len(found)}")


if __name__ == "__main__":
    main(sys.argv[1:])

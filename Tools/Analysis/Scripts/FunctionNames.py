#!/usr/bin/env python3
"""FunctionNames.py: our names for the game's functions, read from the bridge's declarations.

Every game function we know (or can guess) the purpose of has a `#[game_function]` declaration in
one of the bridge's area modules (Source/Bridge/src/*.rs, not tests.rs; the format is in
Source/Bridge/macros/src/lib.rs), each at the start of its lines: one or more `///` lines, the
first saying in one line what the function does, then `#[game_function(ADDRESS, CONVENTION,
sure|guess)]` on one line (CONVENTION: cdecl, stdcall, thiscall, fastcall or untyped; a hooked
function ends with `, hook = replace` or `, hook = entry`), then the `pub fn NAME(...)` line.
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

Entry = collections.namedtuple("Entry", "address name kind description module path line hook")

ATTRIBUTE = re.compile(
    r"^#\[game_function\((0x[0-9a-f]{4}_[0-9a-f]{4}), (cdecl|stdcall|thiscall|fastcall|untyped), (sure|guess)"
    r"(?:, hook = (replace|entry))?\)\]$"
)
LOOKS_LIKE_ATTRIBUTE = re.compile(r"game_function\b")
FUNCTION = re.compile(r"^pub fn ([A-Za-z_]\w*)\(")
DOC = re.compile(r"^///\s?(.*)$")


def read(src=None):
    """The entries of every module in src, and the problems with the format."""
    entries, problems = [], []
    for path in sorted(glob.glob(os.path.join(src or SRC, "*.rs"))):
        module = os.path.splitext(os.path.basename(path))[0]
        if module == "tests":
            continue  # the bridge's unit tests declare fake functions of their own
        doc, pending = [], None  # pending: the attribute just read, waiting for its `pub fn` line
        for n, raw in enumerate(open(path, encoding="utf-8"), 1):
            line = raw.rstrip("\n")
            where = f"{os.path.basename(path)}:{n}"
            if pending:
                address, kind, attr_line, hook = pending
                pending = None
                m = FUNCTION.match(line)
                if not m:
                    problems.append(f"{where}: the line after #[game_function] is not `pub fn NAME(`: {line.strip()}")
                    doc = []
                    continue
                if not doc or not doc[0]:
                    problems.append(f"{where}: {m.group(1)} has no one-line description (/// before it)")
                entries.append(Entry(int(address.replace("_", ""), 16), m.group(1), kind, doc[0] if doc else "", module, path, attr_line, hook))
                doc = []
                continue
            d = DOC.match(line)
            if d:
                doc.append(d.group(1).strip())
                continue
            m = ATTRIBUTE.match(line)
            if m:
                pending = (m.group(1), m.group(3), n, m.group(4))
                continue
            if LOOKS_LIKE_ATTRIBUTE.search(line) and line.lstrip().startswith("#["):
                problems.append(f"{where}: not '#[game_function(0xXXXX_XXXX, CONVENTION, sure|guess[, hook = replace|entry])]' at the start of a line: {line.strip()}")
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

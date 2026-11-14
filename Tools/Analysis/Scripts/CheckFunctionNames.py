"""Checks Tools/Analysis/FunctionNames.txt, our names for the game's functions: every line has an
address, a name, sure|guess and a description; every address is a function entry in
Functions.json; names are unique, lowercase_with_underscores and valid C and Rust identifiers
(not keywords); the lines are sorted by address.

Usage: python3 -I Tools/Analysis/Scripts/CheckFunctionNames.py <FunctionNames.txt> <Functions.json>
Prints each problem and "RESULT names=N sure=N guess=N problems=N".
"""
import json
import re
import sys

KEYWORDS = {
    # C
    "auto", "break", "case", "char", "const", "continue", "default", "do", "double", "else", "enum",
    "extern", "float", "for", "goto", "if", "inline", "int", "long", "register", "restrict",
    "return", "short", "signed", "sizeof", "static", "struct", "switch", "typedef", "union",
    "unsigned", "void", "volatile", "while",
    # Rust
    "as", "async", "await", "crate", "dyn", "false", "fn", "impl", "in", "let", "loop", "match",
    "mod", "move", "mut", "pub", "ref", "self", "super", "trait", "true", "type", "unsafe", "use",
    "where", "yield",
}
LINE = re.compile(r"^(0x[0-9a-f]{8})\s+([a-z][a-z0-9_]*)\s+(sure|guess)\s+(\S.*)$")


def main(args):
    if len(args) != 2:
        sys.exit(__doc__)
    entries = {int(f["entry"], 16) for f in json.load(open(args[1]))}
    problems, names, counts, last = [], set(), {"sure": 0, "guess": 0}, -1
    for n, raw in enumerate(open(args[0]), 1):
        line = raw.rstrip("\n")
        if not line.strip() or line.startswith("#"):
            continue
        m = LINE.match(line)
        if not m:
            problems.append(f"line {n}: not 'address name sure|guess description': {line}")
            continue
        addr, name, kind, _ = m.groups()
        a = int(addr, 16)
        if a not in entries:
            problems.append(f"line {n}: {addr} is not a function entry")
        if name in names:
            problems.append(f"line {n}: name {name} used twice")
        if name in KEYWORDS:
            problems.append(f"line {n}: name {name} is a C or Rust keyword")
        if a <= last:
            problems.append(f"line {n}: {addr} not in address order")
        names.add(name)
        counts[kind] += 1
        last = a
    for p in problems:
        print(p)
    print(f"RESULT names={len(names)} sure={counts['sure']} guess={counts['guess']} problems={len(problems)}")


if __name__ == "__main__":
    main(sys.argv[1:])

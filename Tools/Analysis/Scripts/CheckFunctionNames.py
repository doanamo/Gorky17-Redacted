"""Checks our names for the game's functions, the bridge's #[game_function] declarations
(Source/Bridge/src/*.rs, read by FunctionNames.py): every entry has the format (a one-line
description, sure|guess, the address, a name); every address is a function entry in
Functions.json; names are unique, lowercase_with_underscores and valid C and Rust identifiers
(not keywords); addresses are unique; within a module the entries are sorted by address.

Usage: python3 -I Tools/Analysis/Scripts/CheckFunctionNames.py <Source/Bridge/src> <Functions.json>
Prints each problem and "RESULT names=N sure=N guess=N problems=N".
"""
import json
import os
import re
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import FunctionNames  # noqa: E402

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
NAME = re.compile(r"^[a-z][a-z0-9_]*$")


def main(args):
    if len(args) != 2:
        sys.exit(__doc__)
    found, problems = FunctionNames.read(args[0])
    functions = {int(f["entry"], 16) for f in json.load(open(args[1]))}
    names, addresses, counts, last = {}, {}, {"sure": 0, "guess": 0}, {}
    for e in found:
        where = f"{os.path.basename(e.path)}:{e.line}"
        if not NAME.match(e.name):
            problems.append(f"{where}: name {e.name} is not lowercase_with_underscores")
        if e.name in KEYWORDS:
            problems.append(f"{where}: name {e.name} is a C or Rust keyword")
        if e.name in names:
            problems.append(f"{where}: name {e.name} used twice (also {names[e.name]})")
        if e.address in addresses:
            problems.append(f"{where}: {e.address:#010x} declared twice (also {addresses[e.address]})")
        if e.address not in functions:
            problems.append(f"{where}: {e.address:#010x} is not a function entry")
        if e.address <= last.get(e.module, -1):
            problems.append(f"{where}: {e.address:#010x} not in address order in {e.module}")
        names.setdefault(e.name, where)
        addresses.setdefault(e.address, where)
        last[e.module] = e.address
        counts[e.kind] += 1
    for p in problems:
        print(p)
    print(f"RESULT names={len(found)} sure={counts['sure']} guess={counts['guess']} problems={len(problems)}")


if __name__ == "__main__":
    main(sys.argv[1:])

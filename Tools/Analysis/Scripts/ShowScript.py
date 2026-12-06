#!/usr/bin/env python3
"""Print script files of one location's other.dat (read only).

Usage: python3 -I Tools/Analysis/Scripts/ShowScript.py LOCATION [PATTERN] [--names]
  LOCATION  a folder of the game folder's dat/ (03_museum_observator, common, ...)
  PATTERN   a regular expression matched against each file's name and text (default: all files)
  --names   print only the matching files' names, with the line numbers that match

The archive format is described in Docs/DATAMINE.md; the reader is GameContent.py's.
"""
import os
import re
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from GameContent import archive  # noqa: E402
from GameFolder import game_folder  # noqa: E402

ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "..")


def main():
    args = [a for a in sys.argv[1:] if not a.startswith("--")]
    names_only = "--names" in sys.argv
    if not args:
        sys.exit(__doc__)
    path = game_folder("dat", args[0], "other.dat")
    pattern = re.compile(args[1] if len(args) > 1 else "", re.I)
    for name, data in sorted(archive(path).items()):
        text = data.decode("latin1")
        lines = [i + 1 for i, line in enumerate(text.splitlines()) if pattern.search(line)]
        if not pattern.search(name) and not lines:
            continue
        if names_only:
            print(name, ", ".join(map(str, lines)))
        else:
            print(f"===== {name}")
            print(text.replace("\r\n", "\n").rstrip())


if __name__ == "__main__":
    main()

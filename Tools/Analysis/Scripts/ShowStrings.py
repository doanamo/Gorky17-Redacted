#!/usr/bin/env python3
"""Print the installed release's texts from lang.dat in UTF-8:
`ShowStrings.py [GAME] [--file NAME | --all] [PATTERN]`. Without `--file`, the language table
(string.tab, one `id=text` line each); `--file NAME` prints another file of the archive
(`items.inf`, a dialogue `*.dlg`); `--all` prints every text file, each after a `### NAME` line.
GAME defaults to `Game`; PATTERN (a regular expression, case-insensitive) keeps only the lines it
matches. The texts are read in the release's code page: Windows-1250 for Polish, 1251 for Russian,
1252 for the others (GOG's goggame-1207658744.info names the language). Read only.
"""
import os
import re
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from GameContent import archive  # noqa: E402
from GameFolder import game_folder  # noqa: E402

CODE_PAGES = {"pl": "cp1250", "ru": "cp1251"}
# Files of lang.dat that are not the game's texts (Visual SourceSafe's bookkeeping).
NOT_TEXT = {"vssver.scc"}


def language(game):
    try:
        info = open(os.path.join(game, "goggame-1207658744.info"), encoding="utf-8").read()
    except OSError:
        return "en"
    m = re.search(r'"languages"\s*:\s*\[\s*"([a-zA-Z]{2})', info)
    return m.group(1).lower() if m else "en"


def main():
    args = sys.argv[1:]
    names = ["string.tab"]
    show_all = "--all" in args
    if show_all:
        args.remove("--all")
    if "--file" in args:
        at = args.index("--file")
        names = [args[at + 1]]
        del args[at:at + 2]
    game = args[0] if args else game_folder()
    pattern = re.compile(args[1], re.I) if len(args) > 1 else None
    lang = archive(os.path.join(game, "dat", "common", "lang.dat"))
    if show_all:
        names = sorted(n for n in lang if n not in NOT_TEXT)
    code_page = CODE_PAGES.get(language(game), "cp1252")
    for name in names:
        if show_all:
            print(f"### {name}")
        for line in lang[name].decode(code_page).splitlines():
            if pattern is None or pattern.search(line):
                print(line)


if __name__ == "__main__":
    main()

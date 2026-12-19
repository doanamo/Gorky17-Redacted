#!/usr/bin/env python3
"""Where text_localization.txt's corrections of the game's texts apply: `CheckCorrections.py [GAME]`.

The runtime (texts.rs) replaces each `correction` line's wrong text with its right one in every
line the game reads with its line reader (game_file_read_line): lang.dat's texts, but also the
scripts. So a wrong text must be found only where it is meant. For each correction of the
installed release's language, this prints every line of every text archive (lang.dat and each
location's other.dat) that holds the wrong text, as `archive file: line`, and a correction found
nowhere as `NOT FOUND`. Read only. GAME defaults to `Game`.
"""
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from GameContent import archive  # noqa: E402
from ShowStrings import CODE_PAGES, NOT_TEXT, language  # noqa: E402
from GameFolder import game_folder  # noqa: E402

TEXTS = os.path.join(os.path.dirname(os.path.abspath(__file__)), "../../../Data/text_localization.txt")
ARROW = " → "


def corrections(lang):
    found = []
    for line in open(TEXTS, encoding="utf-8"):
        parts = line.strip().split(None, 2)
        if len(parts) == 3 and parts[0] == "correction" and parts[1] == lang:
            wrong, right = parts[2].split(ARROW)
            found.append((wrong, right))
    return found


def main():
    game = sys.argv[1] if len(sys.argv) > 1 else game_folder()
    lang = language(game)
    code_page = CODE_PAGES.get(lang, "cp1252")
    base = os.path.join(game, "dat")
    archives = {"common/lang.dat": archive(os.path.join(base, "common", "lang.dat"))}
    for location in sorted(os.listdir(base)):
        path = os.path.join(base, location, "other.dat")
        if os.path.isfile(path):
            archives[f"{location}/other.dat"] = archive(path)
    for wrong, right in corrections(lang):
        print(f"{wrong}{ARROW}{right}")
        needle = wrong.encode(code_page)
        hits = 0
        for name, files in archives.items():
            for file, data in sorted(files.items()):
                if file in NOT_TEXT:
                    continue
                for line in data.split(b"\n"):
                    if needle in line:
                        hits += 1
                        print(f"  {name} {file}: {line.decode(code_page).strip()}")
        if not hits:
            print("  NOT FOUND")


if __name__ == "__main__":
    main()

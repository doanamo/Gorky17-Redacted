#!/usr/bin/env python3
"""The healing items (kind 0x14) and the heroes' ids, for the walk heal button (Runtime/Items.md,
"Healing items").

Usage: python3 -I Tools/Analysis/Scripts/HealingItems.py [Game folder]
Reads (read only) every dat/<location>/other.dat of the game folder. Prints one line per `classes\\ci_*.s` template that
sets `type = 20` (0x14): its item id (`nameID`), healing value (`hp`) and file; then one line per
hero file (`*.hro` in any location) with its id and `max_hp`.
"""
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from GameContent import archive, num  # noqa: E402
from GameFolder import game_folder  # noqa: E402


def main():
    game = sys.argv[1] if len(sys.argv) > 1 else game_folder()
    files = archive(os.path.join(game, "dat", "common", "other.dat"))
    for name, text in sorted(files.items()):
        base = name.split("\\")[-1]
        if base.startswith("ci_") and num(text, "type") == 20:
            print(f"item id={num(text, 'nameID')} hp={num(text, 'hp')} {base}")
    folder = os.path.join(game, "dat")
    for location in sorted(os.listdir(folder)):
        path = os.path.join(folder, location, "other.dat")
        if not os.path.exists(path):
            continue
        for name, text in sorted(archive(path).items()):
            if name.endswith(".hro"):
                print(f"hero id={num(text, 'nameID')} max_hp={num(text, 'max_hp')} {location}/{name}")


if __name__ == "__main__":
    main()

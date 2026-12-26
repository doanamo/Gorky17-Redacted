#!/usr/bin/env python3
"""Each weapon's and enemy attack's class (`classType`, the bridge's `Item::attack_kind`), from the
templates in common/other.dat (`classes\\cw_*.s`, `classes\\wp_*.s*`): what the runtime tells
attacks apart by (render/mist/attacks.rs: how each moves the ground mist).

Usage: python3 -I Tools/Analysis/Scripts/AttackKinds.py [GAME_DIR (default: the game folder chosen)]
Prints one line per class, `<classType> <template> ...`, then "RESULT templates=N classes=M".
"""
import os
import sys
from collections import defaultdict
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from GameContent import archive, num, game_folder


def main():
    game = sys.argv[1] if len(sys.argv) > 1 else game_folder()
    common = archive(os.path.join(game, "dat", "common", "other.dat"))
    kinds = defaultdict(list)
    for name, text in sorted(common.items()):
        file = name.lower().rsplit("\\", 1)[-1]
        if file.startswith(("cw_", "wp_")) and file.endswith((".s", ".ss")):
            kinds[num(text, "classType")].append(file)
    for kind in sorted(kinds, key=lambda k: (k is None, k)):
        print(kind, " ".join(kinds[kind]))
    print(f"RESULT templates={sum(len(v) for v in kinds.values())} classes={len(kinds)}")


if __name__ == "__main__":
    main()

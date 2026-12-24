#!/usr/bin/env python3
"""The enemies' health in a normal battle, by part of the game: what dynamic_loot.rs measures the
party's stock against (Runtime/Items.md, "Dynamic loot").

Usage: python3 -I Tools/Analysis/Scripts/BattleHealth.py [Game folder]
Reads (read only) every dat/<battle>/other.dat of the game folder. For each battle (a folder
`NN__name`) it adds up the health (`hp`, of the file or the `ft_*.ss` template it includes) of its
fighters (`.ftr`), without the allies among them, and leaves out the battles marked as boss fights
(`bossmonsterLevel = 1`). Prints one line per battle, then "RESULT NN battles N average A" per part.
"""
import os
import re
import sys
from collections import defaultdict

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from GameContent import archive  # noqa: E402
from GameFolder import game_folder  # noqa: E402

# Fighters on the party's side, by battle and template: the Singing Mutant on the barge, Medusa in
# the corner battle and the wounded Lamare of the last battle.
ALLIES = {("01__port_barge", "ft_msm.ss"), ("03__museum_corner", "ft_medusa.ss"), ("05__lab_thelastbattle", "ft_c_lamare.ss")}


def health(text):
    """The last `hp` a script text sets, or None."""
    found = re.findall(r"^[^/\n]*\bhp\s*=\s*(\d+)", text, re.M)
    return int(found[-1]) if found else None


def main():
    game = sys.argv[1] if len(sys.argv) > 1 else game_folder()
    folder = os.path.join(game, "dat")
    templates = {name.split("\\")[-1].lower(): text.decode("latin1")
                 for name, text in archive(os.path.join(folder, "common", "other.dat")).items()}
    parts = defaultdict(list)
    for battle in sorted(os.listdir(folder)):
        path = os.path.join(folder, battle, "other.dat")
        if "__" not in battle or not os.path.exists(path):
            continue
        files = {name: text.decode("latin1") for name, text in archive(path).items()}
        boss = any(re.search(r"bossmonsterLevel\s*=\s*1", text) for text in files.values())
        total, count = 0, 0
        for name, text in files.items():
            template = re.search(r"#include\s+\"?(ft_\w+\.ss)", text)
            if not name.lower().endswith(".ftr") or not template:
                continue
            template = template.group(1).lower()
            if (battle, template) in ALLIES:
                continue
            total += health(text) or health(templates.get(template, "")) or 0
            count += 1
        print(f"{battle}: {count} enemies, health {total}{' (boss)' if boss else ''}")
        if count and not boss:
            parts[battle[:2]].append(total)
    for part, totals in sorted(parts.items()):
        print(f"RESULT {part} battles {len(totals)} average {sum(totals) / len(totals):.0f}")


if __name__ == "__main__":
    main()

#!/usr/bin/env python3
"""Whether every chest row the dynamic loot (dynamic_loot.rs) can make fits a line of a save
(Runtime/Items.md, "Dynamic loot").

Usage: python3 -I Tools/Analysis/Scripts/ChestLists.py [Game folder]
Reads (read only) every dat/<location>/other.dat: the rows (`itm_N = "name,name,..."`) of all containers
(chests, the port chief's safe `.are`, the battle boxes `.obs_i`). For each row and every number of items a
difficulty can give it, it puts the list together as dynamic_loot.rs does (`kept`, `short_names` again, with the
limits read from it) and measures `itm_N=...,`. It also checks that the made items' names are no other row's
and no object's of the game, and that an overlong row's items can be made again (`TEMPLATES`).
Prints the originals' rows that are too long themselves, every problem, then
"RESULT rows N longest L problems P".
"""
import math
import os
import re
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from GameContent import archive  # noqa: E402
from GameFolder import game_folder  # noqa: E402

ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "../../..")
RUST = open(os.path.join(ROOT, "Source/Runtime/src/game/items/dynamic_loot.rs"), encoding="utf-8").read()
LONGEST_LINE, SHORT_NAME, MOST_ITEMS = (int(re.search(name + r": \w+ = (\d+);", RUST)[1]) for name in ("LONGEST_LINE", "SHORT_NAME", "MOST_ITEMS"))
MOST = max(float(m) for m in re.findall(r"battles: [\d.]+, healing: [\d.]+, most: ([\d.]+)", RUST))
MADE = {script for script in re.findall(r'\(\d+, "(c[iw]_\w+\.s)"\)', RUST)}  # what can be added
DIGITS = "0123456789abcdefghijklmnopqrstuvwxyz"


def short_stem(first):
    value = 0x811C9DC5
    for byte in first.lower().encode("latin1"):
        value = (value ^ byte) * 0x01000193 % 2**32
    return "m" + "".join(DIGITS[value // 36**place % 36] for place in (3, 2, 1, 0))


def kept(variable, names, given):
    for count in range(min(len(names), given), -1, -1):
        if len(variable) + 1 + sum(len(n) + 1 for n in names[:count]) + (given - count) * (SHORT_NAME + 1) <= LONGEST_LINE:
            return count
    return 0


def main():
    folder = os.path.join(sys.argv[1] if len(sys.argv) > 1 else game_folder(), "dat")
    rows, made, objects = [], {}, set()
    for location in sorted(os.listdir(folder)):
        path = os.path.join(folder, location, "other.dat")
        if not os.path.exists(path):
            continue
        for name, text in archive(path).items():
            text = text.decode("latin1")
            objects.add(re.split(r"[\\/]", name)[-1].split(".")[0].lower())
            for item, script in re.findall(r'\b(?:Item|Weapon)_New\s*\(\s*"([^"]+)"\s*,\s*"([^"]+)"', text):
                made[item.lower()] = script.lower()
                objects.add(item.lower())
            if "cnt_itm" in text:
                for variable, items in re.findall(r'^[^/\n]*\b(itm_\d+)\s*=\s*"([^"]*)"', text, re.M):
                    rows.append((f"{location} {name}", variable, items))
    longest, problems, stems = 0, [], {}
    for where, variable, text in rows:
        names = [name for name in text.split(",") if name]
        if not names:
            continue
        original = len(variable) + 1 + len(text)
        changes = made.get(names[0].lower()) in MADE
        if original > LONGEST_LINE:
            print(f"{where}: {variable} has {len(names)} items and is {original} long in the original")
        if not changes:
            longest = max(longest, original + 1)
            if original + 1 > LONGEST_LINE:
                problems.append(f"{where}: {variable} is too long and can't be made shorter")
            continue
        for given in range(1, max(len(names), min(math.floor(len(names) * MOST), MOST_ITEMS)) + 1):
            count = kept(variable, names, given)
            line = len(variable) + 1 + sum(len(n) + 1 for n in names[:count]) + (given - count) * (SHORT_NAME + 1)
            longest = max(longest, line)
            if line > LONGEST_LINE:
                problems.append(f"{where}: {variable} with {given} items is {line} long")
        stem = short_stem(names[0])
        if stem in stems or any(o.startswith(stem) and len(o) == SHORT_NAME for o in objects):
            problems.append(f"{where}: {variable}'s short names {stem}? are taken ({stems.get(stem)})")
        stems[stem] = f"{where} {variable}"
    for problem in problems:
        print("PROBLEM", problem)
    print(f"RESULT rows {len(rows)} longest {longest} problems {len(problems)}")


if __name__ == "__main__":
    main()

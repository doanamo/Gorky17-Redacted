#!/usr/bin/env python3
"""What the dynamic loot (dynamic_loot.rs) would do over a whole game: a simple campaign played
from the game's data by a thrifty, a typical and a wasteful player (Runtime/Items.md, "Dynamic loot").

Usage: python3 -I Tools/Analysis/Scripts/LootBalance.py [--chests] [Game folder]
Reads (read only) every dat/<location>/other.dat: the containers' items, those that lie on the ground, and the
battles' enemies. The difficulties and constants come from dynamic_loot.rs itself; the rule
(`amounts`) is its `amounts` again. The campaign goes through the parts of the game in order; in
each, all battles are fought in name order with the containers opened evenly between them.
A player takes a share of the enemies' health (the original's) with ammo and throwables, the rest
by other means (melee, weapons with charges, the rare heavy ones), and uses healing worth a share
of it. TYPICAL's shares were chosen to end with what the user's saves hold in the city and the
laboratory. Ammo is spent from the sort the party has most of, but by the lopsided player, who is
wasteful and always fires the strongest gun that has rounds.
The rounds a chest adds for dry guns (spare_ammo.rs, its odds read from there) are random: a result
is the average of CAMPAIGNS campaigns.
Prints per difficulty and player: the ammo and throwables, and the healing, the containers gave
(percent of the original's), the stock after each part, the battles begun with less than
they use, the guns (sorts of ammo, not the heavy weapons) empty as a battle begins, and the spare rounds. With --chests also every container as the typical player finds it: original > easy/normal/hard.
"RESULT ..." lines sum it up for RunReports.sh.
"""
import os
import random
import re
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from BattleHealth import ALLIES, health  # noqa: E402
from GameContent import archive  # noqa: E402
from GameFolder import game_folder  # noqa: E402

ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "../../..")
RUST = open(os.path.join(ROOT, "Source/Runtime/src/game/items/dynamic_loot.rs"), encoding="utf-8").read()
HIT_SHARE = float(re.search(r"HIT_SHARE: f32 = ([\d.]+)", RUST)[1])
THROWABLES = [int(i) for i in re.search(r"THROWABLES: \[u32; \d+\] = \[([^]]+)\]", RUST)[1].split(",")]
DIFFICULTIES = [dict(name=m[0], battles=float(m[1]), healing=float(m[2]), most=float(m[3]), least=float(m[4])) for m in re.findall(
    r'Difficulty \{ name: "(\w+)", battles: ([\d.]+), healing: ([\d.]+), most: ([\d.]+), least: ([\d.]+) \}', RUST)]
SPARE_RUST = open(os.path.join(ROOT, "Source/Runtime/src/game/items/spare_ammo.rs"), encoding="utf-8").read()
# Per ammo id: the chance, the fewest and the most rounds.
SPARES = {int(m[0]): (int(m[1]) / 100, int(m[2]), int(m[3]))
          for m in re.findall(r'\((\d+), "ca_\w+\.s", (\d+), (\d+), (\d+)\)', SPARE_RUST)}
MOST_ROWS, ROWS_SHOWN = (int(re.search(name + r": \w+ = (\d+)", SPARE_RUST)[1]) for name in ("MOST_ROWS", "ROWS_SHOWN"))
CAMPAIGNS = 40
BATTLE = {1: 225, 2: 225, 3: 350, 4: 400, 5: 400}
# Shares of the enemies' health: dealt with ammo and throwables, healed.
PLAYERS = {"thrifty": (0.25, 0.20), "typical": (0.35, 0.30), "wasteful": (0.50, 0.42), "lopsided": (0.50, 0.42)}
HEALTH = {1: 400, 2: 400, 3: 450, 4: 500, 5: 450}  # the party's full health, as in the saves


def number(text, key):
    found = re.findall(r"^[^/\n]*\b" + key + r"\s*=\s*(-?\d+)", text, re.M)
    return int(found[-1]) if found else 0


def read(game):
    """The game's parts: [(part, [enemy health per battle], [container: (its name, None for an item on the ground, rows)])]."""
    folder = os.path.join(game, "dat")
    templates = {n.split("\\")[-1].lower(): t.decode("latin1") for n, t in archive(os.path.join(folder, "common", "other.dat")).items()}
    parts = {part: ([], []) for part in BATTLE}
    for location in sorted(os.listdir(folder)):
        path = os.path.join(folder, location, "other.dat")
        if not location[:2].isdigit() or not os.path.exists(path):
            continue
        battles, containers = parts[int(location[:2])]
        total = 0
        for name, text in archive(path).items():
            text, kind = text.decode("latin1"), name.lower()[-4:]
            if kind == ".ftr":
                template = re.search(r"#include\s+\"?(ft_\w+\.ss)", text)
                if template and (location, template[1].lower()) not in ALLIES:
                    total += health(text) or health(templates.get(template[1].lower(), "")) or 0
            rows = {}
            if kind in (".wpn", ".itm") and "__" not in location and not re.search(r'\bOwner\s*=\s*"\w', text):
                loose = re.search(r"^\s*#include\s+\"?(c[aw]_\w+\.s)", text, re.M)  # lies on the ground
                if loose:
                    rows[loose[1].lower()] = [number(templates.get(loose[1].lower(), ""), "counter") or 1]
            if kind in (".ftr", ".hro"):
                continue
            for item, rest in re.findall(r'^[^/\n]*(?:Item|Weapon)_New\s*\(\s*"[^"]+"\s*,\s*"([^"]+)"([^)]*)\)', text, re.M):
                count = re.search(r"\d+", rest)
                template = templates.get(item.lower(), "")
                rows.setdefault(item.lower(), []).append(int(count[0]) if count else number(template, "counter") or 1)
            if rows:
                containers.append((f"{location} {name}" if "cnt_itm" in text else None, [(templates[item], sum(n)) for item, n in rows.items() if item in templates]))
        if "__" in location and total:
            battles.append(total)
    return [(part, *parts[part]) for part in sorted(parts)], templates


class Party:
    def __init__(self, templates, lopsided=False):
        self.lopsided = lopsided
        self.damage = {}  # ammo id: damage of its gun
        self.guns = {}    # ammo id: how many
        self.rounds = {}  # ammo id: rounds
        self.throwables = 0.0
        self.healing = 3 * (30 + 20 + 4 * 35)
        for gun, rounds in (("cw_pistol.s", 36), ("cw_riffle.s", 36)):
            for _ in range(3):
                self.add_gun(templates[gun])
            self.rounds[number(templates[gun], "ammoUsed")] = rounds

    def add_gun(self, text):
        ammo = number(text, "ammoUsed")
        self.damage[ammo] = number(text, "max_damage")
        self.guns[ammo] = self.guns.get(ammo, 0) + 1

    def worth(self, sort):
        if sort == "throwable":
            return self.throwables
        if sort == "healing":
            return self.healing
        return self.rounds.get(sort, 0) * self.damage[sort] * HIT_SHARE

    def firepower(self):
        return sum(self.worth(ammo) for ammo in self.guns) + self.throwables

    def spend(self, damage):
        """Spends ammo and throwables worth `damage`; returns what could not be."""
        while damage > 0:
            sorts = [*self.guns, "throwable"]
            if self.lopsided:  # a throwable between the rifle and the pistol
                loaded = [sort for sort in sorts if self.worth(sort) > 0.01] or sorts
                most = max(loaded, key=lambda sort: self.damage.get(sort, 24))
            else:
                most = max(sorts, key=self.worth)
            step = min(damage, self.worth(most), 10.0)
            if step <= 0.01:
                return damage
            if most == "throwable":
                self.throwables -= step
            else:
                self.rounds[most] -= step / (self.damage[most] * HIT_SHARE)
            damage -= step
        return 0


def sorted_row(party, text, amount):
    """(sort, amount, worth, least) of a container's row, as dynamic_loot.rs's `row`."""
    item, kind = number(text, "nameID"), number(text, "type")
    if kind == 10:
        if item in party.guns:
            return item, amount, party.damage[item] * HIT_SHARE, 2 * party.guns[item]
    elif item in THROWABLES:
        return "throwable", amount, number(text, "max_damage") * HIT_SHARE, 1
    elif kind == 20 and item != 1047 and number(text, "hp") > 0:
        return "healing", amount, number(text, "hp"), 1
    return None, amount, 0, amount


def amounts(rows, party, level, part):
    firepower, healing = level["battles"] * BATTLE[part], level["healing"] * HEALTH[part]
    share = 2 / (max(len(party.guns), 2) + 2)
    given = [n if sort is None else min(max(least, int(-(-n * level["least"] // 1))), n) for sort, n, _, least in rows]

    def added(test):
        return sum(g * worth for g, (sort, _, worth, _) in zip(given, rows) if test(sort))
    while True:
        armed = party.firepower() + added(lambda s: s not in (None, "healing"))
        best = None
        for i, (sort, amount, worth, _) in enumerate(rows):
            if sort is None or given[i] >= int(amount * level["most"]):
                continue
            target = healing if sort == "healing" else firepower * share
            has = party.worth(sort) + added(lambda s, sort=sort: s == sort)
            if has + worth <= target and (sort == "healing" or armed + worth <= firepower):
                key = (has / target, given[i] / amount)
                best = min(best or (key, i), (key, i))
        if best is None:
            return given
        given[best[1]] += 1


def spares(party, held, luck):
    """The rounds a chest adds, by ammo id, as spare_ammo.rs's `roll`."""
    dry = [ammo for ammo in party.guns if ammo in SPARES and ammo not in held and int(party.rounds.get(ammo, 0)) < max(party.guns[ammo], 2)]
    luck.shuffle(dry)
    room, given = min(max(ROWS_SHOWN - len(held), 0), MOST_ROWS), {}
    for ammo in dry:
        chance, fewest, most = SPARES[ammo]
        if len(given) < room and luck.random() < chance:
            given[ammo] = luck.randint(fewest, most)
    return given


def play(parts, templates, level, shares, lopsided=False, luck=None):
    """`luck`: a random.Random for the spare rounds, None for a game without them."""
    party, short, stocks, chests = Party(templates, lopsided), 0, [], []
    empty, guns, spare_rounds = 0, 0, 0
    totals = {"arms": [0, 0], "healing": [0, 0]}
    for part, battles, containers in parts:
        events = sorted([((i + 0.5) / len(battles), 1, total) for i, total in enumerate(battles)]
                        + [((i + 0.5) / len(containers), 0, i) for i in range(len(containers))])
        for _, is_battle, value in events:
            if is_battle:
                guns += sum(ammo in SPARES for ammo in party.guns)
                empty += sum(ammo in SPARES and party.rounds.get(ammo, 0) < 1 for ammo in party.guns)
                short += party.spend(value * shares[0]) > 1
                party.healing = max(party.healing - value * shares[1], 0)
                continue
            is_chest, items = containers[value]
            rows = [sorted_row(party, *item) for item in items]
            given = amounts(rows, party, level, part) if level and is_chest else [row[1] for row in rows]
            if is_chest and luck:
                for ammo, got in spares(party, [number(item[0], "nameID") for item in items], luck).items():
                    party.rounds[ammo] = party.rounds.get(ammo, 0) + got
                    totals["arms"][0] += got * party.damage[ammo] * HIT_SHARE
                    spare_rounds += got
            if is_chest:
                chests.append((is_chest, [(items[i][0], rows[i][1], given[i]) for i in range(len(rows)) if rows[i][0] is not None]))
            for (text, _), (sort, amount, worth, _), got in zip(items, rows, given):
                ammo = number(text, "ammoUsed")
                if number(text, "type") == 10:
                    party.rounds[number(text, "nameID")] = party.rounds.get(number(text, "nameID"), 0) + got
                elif sort == "throwable":
                    party.throwables += got * worth
                elif sort == "healing":
                    party.healing += got * worth
                elif ammo > 0 and number(text, "max_damage") > 0:
                    party.add_gun(text)
                if sort is not None and is_chest:
                    total = totals["healing" if sort == "healing" else "arms"]
                    total[0] += got * worth
                    total[1] += amount * worth
        stocks.append((party.firepower(), party.healing))
    return [100 * got / all_ for got, all_ in totals.values()], stocks, short, chests, 100 * empty / guns, spare_rounds


def main():
    args = [arg for arg in sys.argv[1:] if arg != "--chests"]
    parts, templates = read(args[0] if args else game_folder())
    print("after each part: port, sewers, museum, city, laboratory")
    for level in [None, *DIFFICULTIES]:
        for player, shares in PLAYERS.items():
            lucks = [random.Random(n) for n in range(CAMPAIGNS)] if level else [None]
            played = [play(parts, templates, level, shares, player == "lopsided", luck) for luck in lucks]

            def average(of, played=played):
                return sum(of(game) for game in played) / len(played)
            arms, healing = (average(lambda game, i=i: game[0][i]) for i in range(2))
            stocks = [[average(lambda game, p=p, i=i: game[1][p][i]) for i in range(2)] for p in range(len(parts))]
            short, empty, rounds = (average(lambda game, i=i: game[i]) for i in (2, 4, 5))
            name = level["name"] if level else "original"
            print(f"{name:9} {player:9} gives arms {arms:3.0f}% healing {healing:3.0f}%  firepower "
                  + " ".join(f"{f:5.0f}" for f, _ in stocks) + "  healing " + " ".join(f"{h:5.0f}" for _, h in stocks) + f"  short in {short:.1f} battles, {empty:.0f}% of guns empty, {rounds:.0f} spare rounds")
            print(f"RESULT {name} {player} {arms:.0f}/{healing:.0f}")
    if "--chests" in sys.argv:
        names = {text: name[3:-2] for name, text in templates.items()}
        played = [play(parts, templates, level, PLAYERS["typical"])[3] for level in DIFFICULTIES]
        for same in zip(*played):
            rows = [f"{names[row[0][0]]} {row[0][1]} > {'/'.join(str(r[2]) for r in row)}" for row in zip(*(rows for _, rows in same))]
            print(f"{same[0][0]}: {', '.join(rows)}")


if __name__ == "__main__":
    main()

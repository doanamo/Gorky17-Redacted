#!/usr/bin/env python3
"""Idle animations the scripts register that the character's model does not have.

`character_pick_animation` picks one of them by weight; a name the model lacks starts nothing, so the
animation before goes on to its end: a walk on the spot (Runtime/Motion.md, "Steps on the spot after a walk").

Reads (read only) every dat/<location>/other.dat of the game folder (`archive`, GameContent.py). An
`.ani` file is a count and that many clips: name (length first), first and last frame, speed, and its
sounds (name, frame, volume).

Usage: python3 -I Tools/Analysis/Scripts/MissingIdles.py
Prints a line per script with a name missing: the script, its model, each idle with its weight
(missing ones marked !) and the share of picks that start nothing; then a RESULT line. The enemies'
own scripts (`ft_*.ss`) include the `act_*.ss` listed.
"""
import glob
import os
import re
import struct
import sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from GameContent import archive  # noqa: E402
from GameFolder import game_folder  # noqa: E402

IDLE = re.compile(rb'^[ \t]*RegisterIdleAnimation\s*\(\s*(\d+)\s*,\s*"([^"]*)"\s*,\s*(\d+)', re.M)
MESH = re.compile(rb'^[ \t]*meshFile\s*=\s*"([^"]*)"', re.M)


def clips(data):
    at = 0

    def take(form):
        nonlocal at
        values = struct.unpack_from("<" + form, data, at)
        at += struct.calcsize("<" + form)
        return values

    def text():
        nonlocal at
        (length,) = take("I")
        at += length
        return data[at - length:at].decode("latin1").lower()

    found = []
    for _ in range(take("I")[0]):
        found.append(text())
        sounds = take("IIfI")[3]
        for _ in range(sounds):
            text()
            take("IB")
    return found


def main():
    models, scripts = {}, {}
    for path in sorted(glob.glob(os.path.join(str(game_folder()), "dat", "*", "other.dat"))):
        place = os.path.basename(os.path.dirname(path))
        for name, data in archive(path).items():
            low = name.lower()
            if low.endswith(".ani"):
                models.setdefault(re.split(r"[\\/]", low)[-1][:-4], clips(data))
            elif IDLE.search(data):
                scripts.setdefault((low, data), place)
    short = set()
    for (name, data), place in sorted(scripts.items(), key=lambda s: (s[0][0], s[1])):
        mesh = MESH.search(data)
        model = mesh and mesh.group(1).decode("latin1").lower()
        if model not in models:
            print(f"{place}: {name}: model {model} not found")
            continue
        sets = {}
        for kind, idle, weight in IDLE.findall(data):
            sets.setdefault(int(kind), []).append((idle.decode("latin1"), int(weight)))
        for kind, idles in sorted(sets.items()):
            gone = sum(w for idle, w in idles if idle.lower() not in models[model])
            if not gone:
                continue
            told = ", ".join(f"{'' if idle.lower() in models[model] else '!'}{idle} {w}" for idle, w in idles)
            print(f"{place}: {name}: {model} set {kind}: {told}: {100 * gone // max(1, sum(w for _, w in idles))}% start nothing")
            short.add(re.split(r"[\\/]", name)[-1])
    print(f"RESULT scripts={len(scripts)} short={len(short)} names=" + ",".join(sorted(short)))


main()

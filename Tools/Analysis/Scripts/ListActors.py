#!/usr/bin/env python3
"""The game's animated scenery (.act objects, class 0x50868c, actor_create f_00421cf0), for the
smooth models' list of actors to round (Runtime/Models.md, "Which parts are smoothed").

Each location's dat/<location>/other.dat in the game folder (read only) holds its files uncompressed: a list
of names (`singingmutant.act`, ...) and the files' text. An actor's script begins with
`#include actor.s` (or `Actor.s`) and sets, in its init, `meshFile="<model>"` (the model `object_draw` draws:
its name is what the runtime sees) and often `spriteFile`, a scale, and animations
(RegisterAnimation / RegisterIdleAnimation: creatures and people move, props mostly don't).

Prints, per model: the locations, the .act names of those locations (not matched to models: the
names list and the scripts are separate), how many animations and whether one is a death, and the
scripts' nameID. Ends with "RESULT actors=N models=M".

Usage: python3 -I Tools/Analysis/Scripts/ListActors.py [GAME_DIR (default Game)]
"""
import os
import re
import sys
from collections import defaultdict
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from GameFolder import game_folder  # noqa: E402

MESH = re.compile(rb'meshFile\s*=\s*"([^"]*)"')
NAME_ID = re.compile(rb"nameID\s*=\s*(\d+)")
ANIM = re.compile(rb'Register(?:Idle)?Animation\s*\(\s*\d+\s*,\s*"([^"]*)"')
ACT_NAME = re.compile(rb"([0-9A-Za-z_]+)\.act\b")


def main():
    game = sys.argv[1] if len(sys.argv) > 1 else game_folder()
    base = os.path.join(game, "dat")
    models = defaultdict(lambda: {"locations": set(), "anims": set(), "ids": set(), "death": False})
    act_names = defaultdict(set)
    actors = 0
    for location in sorted(os.listdir(base)):
        path = os.path.join(base, location, "other.dat")
        if not os.path.isfile(path):
            continue
        data = open(path, "rb").read()
        for m in ACT_NAME.finditer(data):
            act_names[location].add(m.group(1).decode(errors="replace"))
        blocks = re.split(rb"#include [Aa]ctor\.s", data)[1:]
        for block in blocks:
            # The block runs to the next script's #include.
            block = block.split(b"#include ")[0]
            mesh = MESH.search(block)
            if not mesh:
                continue
            actors += 1
            m = models[mesh.group(1).decode(errors="replace")]
            m["locations"].add(location)
            anims = [a.decode(errors="replace") for a in ANIM.findall(block)]
            m["anims"].update(anims)
            m["death"] |= any(a.lower() == "death" for a in anims)
            m["ids"].update(i.decode() for i in NAME_ID.findall(block))
    for name in sorted(models, key=str.lower):
        m = models[name]
        anims = sorted(m["anims"])
        print(f"{name}: animations {len(anims)}{' (death)' if m['death'] else ''} {anims[:6]}; locations {sorted(m['locations'])}")
    print("\n.act names per location:")
    for location in sorted(act_names):
        print(f"  {location}: {sorted(act_names[location])}")
    print(f"RESULT actors={actors} models={len(models)}")


if __name__ == "__main__":
    main()

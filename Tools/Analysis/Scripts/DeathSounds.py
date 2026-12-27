#!/usr/bin/env python3
"""The sounds of each fighter's death animation and the frames they play at, from common/other.dat:
the animation an actor template (`classes\\act_*.ss`) registers as "death", in its model's
`gfx_3d\\<mesh>.ani` (Datamine.md, "Animations"). The sound of a fall tells when the body hits the
ground (render/mist/falls.rs; Runtime/Mist.md, "Falling bodies").

Usage: python3 -I Tools/Analysis/Scripts/DeathSounds.py [GAME_DIR (default: the game folder chosen)]
Prints `<mesh> <animation> frames=N fall=FRAME|none <sound>@<frame> ...` per animation (frames from
its first), then "RESULT deaths=N with-fall=N silent=<mesh>,...".
"""
import os
import re
import struct
import sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from GameContent import archive, game_folder

FALLS = ("upadek", "fall")  # as falls.rs


def animations(data):
    """name -> (first frame, last frame, [(sound, frame)]) of an .ani file."""
    at, found = 4, {}

    def text():
        nonlocal at
        size, = struct.unpack_from("<I", data, at)
        at += 4 + size
        return data[at - size:at].decode("latin1")

    for _ in range(struct.unpack_from("<I", data, 0)[0]):
        name = text()
        first, last, _, count = struct.unpack_from("<iifi", data, at)
        at += 16
        sounds = []
        for _ in range(count):
            sound = text()
            sounds.append((sound, struct.unpack_from("<i", data, at)[0] - first))
            at += 5  # the frame and a volume byte
        found[name.lower()] = (first, last, sounds)
    return found


def main():
    game = sys.argv[1] if len(sys.argv) > 1 else game_folder()
    files = {k.lower(): v for k, v in archive(os.path.join(game, "dat", "common", "other.dat")).items()}
    deaths = set()
    for name, data in files.items():
        if re.fullmatch(r"classes\\act_.*\.ss", name):
            text = data.decode("latin1")
            mesh = re.search(r'meshFile\s*=\s*"([^"]+)"', text)
            for animation in re.findall(r'RegisterAnimation\(\s*\d+\s*,\s*"death"\s*,\s*"([^"]+)"', text):
                deaths.add((mesh.group(1).lower(), animation.lower()))
    silent, total, falls = [], 0, 0
    for mesh, animation in sorted(deaths):
        known = animations(files[f"gfx_3d\\{mesh}.ani"]).get(animation)
        if known is None:
            print(f"{mesh} {animation} missing")
            continue
        first, last, sounds = known
        fall = next((frame for sound, frame in sounds if any(f in sound.lower() for f in FALLS)), None)
        total += 1
        if fall is None:
            silent.append(mesh)
        else:
            falls += 1
        print(f"{mesh} {animation} frames={last - first} fall={'none' if fall is None else fall}", " ".join(f"{s}@{f}" for s, f in sounds))
    print(f"RESULT deaths={total} with-fall={falls} silent={','.join(silent)}")


if __name__ == "__main__":
    main()

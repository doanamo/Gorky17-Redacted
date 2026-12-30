#!/usr/bin/env python3
"""The models' skins: which textures (.3df) each model (.msh) in dat/common/other.dat names, and with
--pictures FOLDER each skin as a picture, to choose their materials
from (render/materials.rs, Runtime/Models.md, "Materials").

Usage: python3 -I Tools/Analysis/Scripts/ListSkins.py [--pictures FOLDER] [NAME...]
NAME: only skins whose name has one of these in it. Reads the game folder (read only); the pictures
are the game's, so FOLDER belongs under Build/. Ends with "RESULT models=N skins=N".
"""
import os
import re
import struct
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from GameContent import archive  # noqa: E402
from GameFolder import game_folder  # noqa: E402
from SpriteFrames import png  # noqa: E402


def base(name):
    return name.replace("/", "\\").rsplit("\\", 1)[-1].lower()


def texels(data):
    """A solid .3df's size and its colours (r, g, b), as every_picture.rs's `solid_texture` reads it; None for others."""
    lines, rest = [], data
    for _ in range(4):
        line, _, rest = rest.partition(b"\n")
        lines.append(line.decode("latin1").strip())
    largest, ratio = int(lines[2].split()[-1]), [int(n) for n in lines[3].split() if n.isdigit()]
    across, down = ratio[-2], ratio[-1]
    w, h = largest * across // max(across, down), largest * down // max(across, down)
    if lines[1] == "p8":
        palette = [tuple(rest[4 * i + 1:4 * i + 4]) for i in range(256)]
        rest = rest[1024:]
    elif lines[1] == "yiq":
        n = struct.unpack(">40h", rest[:80])
        palette = [tuple(min(max(n[t >> 4] + n[16 + (t >> 2 & 3) * 3 + c] + n[28 + (t & 3) * 3 + c], 0), 255) for c in range(3)) for t in range(256)]
        rest = rest[80:]
    else:
        return None
    return w, h, [palette[t] for t in rest[:w * h]]


def main():
    args = sys.argv[1:]
    folder = None
    if "--pictures" in args:
        i = args.index("--pictures")
        folder = args[i + 1]
        del args[i:i + 2]
    files = archive(game_folder("dat", "common", "other.dat"))
    models = {}
    for name, data in files.items():
        if name.lower().endswith(".msh"):
            models[base(name)[:-4]] = sorted({base(m.decode("latin1")) for m in re.findall(rb"[\x20-\x7e]+?\.3df", data, re.I)})
    skins = {}
    for model in sorted(models):
        for t in models[model]:
            skins.setdefault(t, []).append(model)
    skins = {t: m for t, m in skins.items() if not args or any(a.lower() in t for a in args)}
    named = {base(n): n for n in files if n.lower().endswith(".3df")}
    if folder:
        os.makedirs(folder, exist_ok=True)
    for t in sorted(skins):
        picture = texels(files[named[t]]) if t in named else None
        print(f"{t}: {'%d x %d' % picture[:2] if picture else 'not solid' if t in named else 'missing'}; models {', '.join(skins[t])}")
        if folder and picture:
            w, h, colours = picture
            png(os.path.join(folder, t[:-4] + ".png"), w, h, b"".join(bytes((r, g, b, 255)) for r, g, b in colours))
    print(f"RESULT models={len(models)} skins={len(skins)}")


if __name__ == "__main__":
    main()

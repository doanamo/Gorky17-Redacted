#!/usr/bin/env python3
"""Which item and weapon templates the game never creates (RUNTIME.md, "Items the game never hands out").

Every item in the game is made from a template script in Game/dat/common/other.dat (read only):
`classes\\cw_*.s` weapons, `classes\\ca_*.s` ammo, `classes\\ci_*.s` other items. Each sets a
`nameID` (its name in lang.dat's string.tab). A location's or hero's script makes an instance with
`Weapon_New("instance", "cw_x.s"[, "Owner"])` or `Item_New(...)` (chests in their init, heroes'
starting gear in common's gamestart\\*.hro), or a location holds a file that does `#include cw_x.s`
(the engine creates every script file in the location's other.dat).

Prints each template with its id, its name, the number of instances and where they are made
(location: file, function), then the templates with no instance, the ammo of weapons with no
instance, and whether the exe names a template. The locations a level switch loads (LEVEL_Load /
LOADLEVEL) are checked so an instance in a location nobody enters would show up. Ends with
"RESULT templates=N weapons=W unused-weapons=U unused-items=I orphan-ammo=A unreached-locations=L".

Usage: python3 -I Tools/Analysis/Scripts/UnusedItems.py [GAME_DIR (default Game)]
"""
import os
import re
import struct
import sys
from collections import defaultdict

TEMPLATE = re.compile(r"^classes\\(c[wai]_[a-z_]+\.s)$")
NEW = re.compile(rb'\b(Weapon_New|Item_New)\s*\(\s*"([^"]*)"\s*,\s*"([^"]*)"\s*(?:,\s*"([^"]*)"\s*)?(?:,\s*(\d+))?')
INCLUDE = re.compile(rb"#include\s+(c[wai]_[a-z_]+\.s)")
FUNCTION = re.compile(rb"\bfunction\s+([A-Za-z_0-9]+)\s*\(")
NAME_ID = re.compile(rb"\bnameID\s*=\s*(\d+)")
AMMO = re.compile(rb"\bammoUsed\s*=\s*(-?\d+)")
LOAD = re.compile(rb'\b(?:(?:LEVEL_Load|LOADLEVEL)\s*\(\s*"|backLevel\s*=\s*")([^"]*)"')


def archive(path):
    """The files of an other.dat / lang.dat archive: {name: bytes}."""
    data = open(path, "rb").read()
    count = struct.unpack_from("<I", data, 0)[0]
    files = {}
    for i in range(count):
        entry = 32 + 128 * i
        offset, size = struct.unpack_from("<II", data, entry)
        name = data[entry + 16:entry + 128].split(b"\0")[0].decode("latin1")
        if name and size:
            files[name] = data[offset:offset + size]
    return files


def strings(game):
    text = archive(os.path.join(game, "dat", "common", "lang.dat"))["string.tab"].decode("cp1250")
    table = {}
    for line in text.splitlines():
        m = re.match(r"\s*(\d+)=(.*)", line)
        if m:
            table[int(m.group(1))] = m.group(2).strip()
    return table


def enclosing_function(text, pos):
    found = None
    for m in FUNCTION.finditer(text, 0, pos):
        found = m.group(1).decode()
    return found or "-"


def main():
    game = sys.argv[1] if len(sys.argv) > 1 else "Game"
    base = os.path.join(game, "dat")
    names = strings(game)
    locations = {}
    for location in sorted(os.listdir(base)):
        path = os.path.join(base, location, "other.dat")
        if os.path.isfile(path):
            locations[location] = archive(path)

    templates = {}  # template file -> (nameID, ammoUsed)
    for name, text in locations["common"].items():
        m = TEMPLATE.match(name)
        if m:
            nid = NAME_ID.search(text)
            ammo = AMMO.search(text)
            templates[m.group(1)] = (int(nid.group(1)) if nid else None, int(ammo.group(1)) if ammo else None)

    instances = defaultdict(list)  # template -> [(location, file, function, owner)]
    counts = defaultdict(int)  # template -> the counts given to its instances (ammo stacks)
    loaded = set()
    lang = archive(os.path.join(base, "common", "lang.dat"))
    for text in lang.values():  # dialogues switch levels too (LOADLEVEL)
        loaded.update(m.group(1).decode() for m in LOAD.finditer(text))
    for location, files in locations.items():
        for name, text in files.items():
            if TEMPLATE.match(name):
                continue
            for m in NEW.finditer(text):
                owner = (m.group(4) or b"").decode()
                template = m.group(3).decode().lower()
                instances[template].append((location, name, enclosing_function(text, m.start()), owner))
                counts[template] += int(m.group(5) or 1)
            for m in INCLUDE.finditer(text):
                instances[m.group(1).decode().lower()].append((location, name, "#include", ""))
            loaded.update(m.group(1).decode() for m in LOAD.finditer(text))

    exe = open(os.path.join(game, "gorky17.exe"), "rb").read().lower()

    def label(t):
        nid, _ = templates[t]
        return f"{t} id {nid} \"{names.get(nid, '?')}\""

    print("Templates and where their instances are made:")
    for t in sorted(templates):
        made = instances.get(t, [])
        where = sorted({f"{loc}: {f} {fn}{' owner ' + o if o else ''}" for loc, f, fn, o in made})
        print(f"  {label(t)}: {len(made)}")
        for w in where:
            print(f"      {w}")

    weapons = [t for t in templates if t.startswith("cw_")]
    unused = sorted(t for t in templates if not instances.get(t))
    unused_weapons = [t for t in unused if t.startswith("cw_")]
    used_ids = {templates[t][0] for t in templates if instances.get(t)}
    print("\nWeapons never created:")
    for t in unused_weapons:
        same = "; its id is also used by a created template" if templates[t][0] in used_ids else ""
        print(f"  {label(t)}{same}")
    print("\nOther items never created:")
    for t in unused:
        if not t.startswith("cw_"):
            print(f"  {label(t)}")

    # Are the never-created templates' model (meshFile, a .msh in common) and picture (spriteFile,
    # in common's sprite.dat) still in the data?
    common_files = {n.lower() for n in locations["common"]}
    sprites = {n.lower() for n in archive(os.path.join(base, "common", "sprite.dat"))}
    complete = 0
    print("\nTheir model and picture:")
    for t in unused:
        text = locations["common"]["classes\\" + t]
        mesh = re.search(rb'meshFile\s*=\s*"([^"]*)"', text)
        sprite = re.search(rb'spriteFile\s*=\s*"([^"]*)"', text)
        mesh = mesh.group(1).decode().lower() if mesh else None
        sprite = sprite.group(1).decode().lower() if sprite else None
        has_mesh = bool(mesh) and any(n.endswith("\\" + mesh + ".msh") or n == mesh + ".msh" for n in common_files)
        has_sprite = bool(sprite) and any(n.split("\\")[-1].split(".")[0] == sprite for n in sprites)
        complete += has_mesh and has_sprite
        stats = " ".join(f"{k}={m.group(1).decode()}" for k in ("min_damage", "max_damage", "range", "max_range", "ammoUsed", "two_handed")
                         for m in [re.search(rb"\b" + k.encode() + rb"\s*=\s*(-?[\d.]+)", text)] if m)
        print(f"  {t}: model {mesh} {'present' if has_mesh else 'missing'}, "
              f"picture {sprite} {'present' if has_sprite else 'missing'}; {stats}")

    ammo_of_unused = defaultdict(list)
    for t in weapons:
        ammo = templates[t][1]
        if ammo is not None and ammo >= 0:
            ammo_of_unused[ammo].append((t, bool(instances.get(t))))
    orphan = []
    print("\nAmmo whose every weapon is never created:")
    for t in sorted(templates):
        if not t.startswith("ca_"):
            continue
        users = ammo_of_unused.get(templates[t][0], [])
        if users and not any(used for _, used in users):
            orphan.append(t)
            print(f"  {label(t)}: {len(instances.get(t, []))} instances, {counts[t]} rounds in all; "
                  f"for {', '.join(u for u, _ in users)}")

    print("\nTemplate names found in gorky17.exe:", [t for t in sorted(templates) if t.encode() in exe] or "none")
    unreached = sorted(loc for loc in locations
                       if loc != "common" and loc not in loaded and any(
                           loc == i[0] for made in instances.values() for i in made))
    print("Locations with instances that no level switch loads:", unreached or "none")
    print(f"RESULT templates={len(templates)} weapons={len(weapons)} unused-weapons={len(unused_weapons)} "
          f"unused-items={len(unused) - len(unused_weapons)} unused-complete={complete} orphan-ammo={len(orphan)} "
          f"unreached-locations={len(unreached)}")


if __name__ == "__main__":
    main()

#!/usr/bin/env python3
"""A catalogue of the game's content from its script files (Datamine.md): locations, combat
encounters, monsters and their attacks, characters, weapons, ammo and items, and what is cut.

Reads (read only) every dat/<location>/other.dat of the game folder and common/lang.dat. The archives hold the
game's scripts as text (a 32-byte header with the file count, then 128 bytes per file: offset,
size, time, name). What the scripts tell:
- Templates live in common/other.dat under `classes\\`: `cw_*.s` weapons, `ca_*.s` ammo, `ci_*.s`
  other items, `ft_*.ss` fighters (monsters and human enemies; each includes an `act_*.ss` that sets
  its nameID and model), `wp_*.ss` fighters' attacks. `nameID` is a name in lang.dat's string.tab.
- Items are made by `Weapon_New("inst", "cw_x.s"[, "Owner"])` / `Item_New(..., count)` (chests in
  `post_init_box`, heroes' starting gear in their `.hro`), or by a location file that includes a
  template (the engine creates every script file of a location's other.dat).
- A battle is a location folder `NN__name`; its `.ftr` files (and `.hro` for a fighting character)
  include an `ft_*.ss`; its `.wpn` files include a `wp_*.ss` and set `Owner` to the fighter.
  It is started by `LEVEL_Load("NN__name")` in another location's script (or a dialogue's
  `LOADLEVEL`); a battle returns to its `backLevel`.
- Heroes and other characters with an inventory are `.hro` files; animated scenery `.act`;
  dialogues (`*.dlg` in lang.dat) have speaker lines `Name:`.

Usage: python3 -I Tools/Analysis/Scripts/GameContent.py [GAME_DIR (default Game)]
Prints the cut-content summary, then the catalogue as Markdown tables (pasted into Datamine.md),
and ends with "RESULT ..." (the counts RunReports.sh checks).
"""
import os
import re
import struct
import sys
from collections import Counter, defaultdict
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from GameFolder import game_folder  # noqa: E402

# Our English translations of the installed (Polish) release's names, by nameID. Names that are
# already English in string.tab (most monsters and attacks) are not listed.
ENGLISH = {
    30: "Disk Array", 31: "Nothing", 32: "Pontoon", 33: "Stun Grenade", 34: "Time Bomb", 35: "Grenade",
    36: "Flash Grenade", 37: "Defensive Grenade", 38: "Paralysing Grenade", 39: "Tear Gas Grenade",
    40: "Throwing Knife", 41: "Rock", 42: "Axe", 43: "Bayonet", 44: "Crowbar", 45: "Dart Gun",
    46: "Flare Gun", 47: "Hammer", 48: "Knuckle Duster", 49: "Pistol", 50: "Revolver", 51: "Sabre",
    52: "Stun Gun", 53: "Syringe", 54: "Stiletto", 55: "Truncheon", 58: "Plank", 59: "Gloves",
    60: "Note", 61: "Note", 62: "Note", 63: "Oxygen Cylinders", 64: "Paw", 65: "Pontoon", 69: "Food",
    70: "Fist", 71: "Bandage", 72: "Adhesive Tape", 74: "Diary", 75: "Box", 76: "Baseball Bat",
    77: "Transmitter", 78: "Darts", 79: "Pistol Ammo", 80: "Matches", 81: "Revolver Ammo", 82: "Vest",
    83: "Painkillers", 84: "Flares", 85: "Money", 86: "Molotov Cocktail", 87: "Petrol", 98: "Rifle",
    99: "Rifle Ammo", 102: "Sphinx", 103: "Old Thief", 104: "Nasty Thief", 117: "Shoggoth",
    119: "Medusa", 134: "Singing Mutant", 135: "Little Girl", 136: "Mutated Dobrovsky",
    140: "Monitors", 141: "Nato Captain", 143: "Barrel", 1000: "Barrel", 1001: "Barrel",
    1010: "Explosives", 1011: "Yellow Card", 1012: "Orange Card", 1013: "Red Card", 1017: "Box",
    1020: "Medusa Long Attack", 1021: "Medusa Short Attack", 1023: "Shotgun",
    1024: "Rocket Launcher", 1025: "Liquid Nitrogen Thrower", 1026: "Flame Thrower",
    1027: "Combat Gas Grenade", 1028: "Napalm Launcher", 1029: "Ion Rifle", 1030: "Petrol Bottle",
    1031: "Decoy", 1032: "Vodka Bottle", 1033: "Uzi Ammo", 1034: "Shotgun Ammo", 1035: "Rockets",
    1036: "Napalm", 1037: "Energy Thrower", 1038: "Energy Generator", 1039: "Thunderbolt",
    1040: "Missile", 1041: "Bulletproof Vest", 1042: "Crazy Tablets", 1043: "Pills",
    1044: "Combat Gas Antidote", 1045: "Healing Ointment", 1046: "Kevlar Vest",
    1047: "Tranquilizer Antidote", 1048: "Medical Kit", 1049: "Unknown Drug", 1053: "Key",
    1081: "Special Rocket",
}
# The string.tab ranges that name things (items, weapons, attacks, monsters), for "name only".
NAMED_RANGES = [(30, 99), (100, 199), (1000, 1099)]

NEW = re.compile(rb'\b(Weapon_New|Item_New)\s*\(\s*"([^"]*)"\s*,\s*"([^"]*)"\s*(?:,\s*"([^"]*)"\s*)?(?:,\s*(\d+))?')
INCLUDE = re.compile(rb"#include\s+([A-Za-z_0-9]+\.s+)\b")
FUNCTION = re.compile(rb"\bfunction\s+([A-Za-z_0-9]+)\s*\(")
LOAD = re.compile(rb'\b(?:(?:LEVEL_Load|LOADLEVEL)\s*\(\s*"|backLevel\s*=\s*")([^"]*)"')
OWNER = re.compile(rb'\bOwner\s*=\s*"([^"]*)"')
SPEAKER = re.compile(r"^([A-Za-z][A-Za-z0-9 _.-]*):\s*$", re.M)


def archive(path):
    data = open(path, "rb").read()
    files = {}
    for i in range(struct.unpack_from("<I", data, 0)[0]):
        entry = 32 + 128 * i
        offset, size = struct.unpack_from("<II", data, entry)
        name = data[entry + 16:entry + 128].split(b"\0")[0].decode("latin1")
        if name and size:
            files[name] = data[offset:offset + size]
    return files


def num(text, key, last=False):
    found = re.findall(rb"\b" + key.encode() + rb"\s*=\s*(-?[\d.]+)", text)
    if not found:
        return None
    v = found[-1 if last else 0].decode()
    return int(v) if re.fullmatch(r"-?\d+", v) else float(v)


def word(text, key):
    m = re.search(rb"\b" + key.encode() + rb'\s*=\s*"([^"]*)"', text)
    return m.group(1).decode("latin1") if m else None


def enclosing_function(text, pos):
    found = "-"
    for m in FUNCTION.finditer(text, 0, pos):
        found = m.group(1).decode()
    return found


def stem(name):
    return name.split("\\")[-1].rsplit(".", 1)[0]


def dialogues(lang, locs, exe, battles):
    """Which dialogue pages are ever shown. A .dlg (lang.dat) holds sections `DIALOG name`; a page
    is a speaker's block (`Name:` and its lines), split again at each line `-`. Shown:
    - whole: a location script's DialogInit("section", "file.dlg") (then StartDialog); a battle's
      own <battle>.dlg (the exe loads "%s.dlg"); the heroes' idle talk idle_<hero>_01.dlg (the exe's
      "idle_%s_01"); a .dlg the exe names itself (started within a battle);
    - by page: a scriptlet (common's scriptlets\\*.scr) does DIALOG_INIT("section", "file.dlg") and
      then DIALOG_DISPLAY(page). Only live scriptlets count: one named (StartScriptlet,
      SetAddonScriptlet, ADDONSCRIPTLET, ...) by a location script, a dialogue or a live scriptlet.
    Commands in `//` comments don't count.
    Returns (rows, missing references, dead scriptlets, counts)."""
    def code(text):
        return re.sub(rb"//[^\n]*", b"", text)
    files = {}
    for name, raw in lang.items():
        if not name.lower().endswith(".dlg"):
            continue
        sections, current = {}, None
        for line in raw.decode("cp1250").replace("\r", "").split("\n"):
            m = re.match(r"DIALOG\s+(\S+)", line)
            if m:
                current = sections.setdefault(m.group(1).lower(), [])
                continue
            if current is None or line.lstrip().startswith("#"):
                continue
            if SPEAKER.match(line):
                current.append([line.strip()[:-1], []])
            elif line.strip() == "-" and current and current[-1][1]:
                current.append([current[-1][0], []])
            elif line.strip() and current:
                current[-1][1].append(line.strip())
        files[name.lower()] = sections
    shown = defaultdict(set)    # (file, section) -> pages; None = all
    users = defaultdict(set)
    missing = set()

    def mark(file, section, page, who):
        file = file.lower() if file.lower().endswith(".dlg") else file.lower() + ".dlg"
        section = (section or "").lower()
        if file not in files or (section and section not in files[file]):
            missing.add(f"{file} {section}".strip() + f" ({who})")
            return
        for s in ([section] if section else files[file]):
            shown[(file, s)].add(page)
            users[(file, s)].add(who)

    scripts = [(loc, stem(n), code(t)) for loc, fs in locs.items() for n, t in fs.items()
               if not n.lower().startswith(("classes\\", "variables\\", "scriptlets\\"))]
    for loc, n, t in scripts:
        for m in re.finditer(rb'DialogInit\s*\(\s*"([^"]*)"\s*,\s*"([^"]*)"', t):
            mark(m.group(2).decode(), m.group(1).decode(), None, f"{loc}/{n}")
    for b in battles:
        if b.lower() + ".dlg" in files:
            mark(b, None, None, "engine: battle")
    for f in files:
        if re.fullmatch(r"idle_[a-z]+_01\.dlg", f):
            mark(f, None, None, "engine: idle talk")
    scriptlets = {stem(n).lower(): code(t) for n, t in locs["common"].items()
                  if n.lower().startswith("scriptlets\\") and n.lower().endswith(".scr")}
    # Searched name by name: a stray quote in a script (`"chod",220"`) would shift quote pairs.
    patterns = {s: re.compile(rb'"' + re.escape(s.encode("latin1")) + rb'(?:\.scr|\.pts)?"', re.I) for s in scriptlets}

    def named(texts):
        return {s for s, p in patterns.items() if any(p.search(t) for t in texts)}
    live = named([t for _, _, t in scripts] + list(lang.values()))
    while True:
        more = named([scriptlets[s] for s in live]) - live
        if not more:
            break
        live |= more
    for s in sorted(live):
        current = None
        for m in re.finditer(rb'DIALOG_INIT\s*\(\s*"([^"]*)"\s*,\s*"([^"]*)"|DIALOG_DISPLAY\s*\(\s*(\d+)', scriptlets[s]):
            if m.group(1) is not None:
                current = (m.group(2).decode(), m.group(1).decode())
            elif current:
                mark(current[0], current[1], int(m.group(3)), f"scriptlet {s}")
    for f in files:  # port_meet_bt.dlg is named only to be told apart, and shown by its scriptlet
        if f.encode("latin1") in exe and not any((f, s) in shown for s in files[f]):
            mark(f, None, None, "engine: by name")
    rows = []
    unused_files = partly = unused_pages = 0
    for f in sorted(files):
        for s, pages in sorted(files[f].items()):
            got = shown.get((f, s), set())
            if None in got:
                state, gone = "used", []
            else:
                gone = [i for i in range(len(pages)) if i not in got]
                state = "**unused**" if not got else ("used" if not gone else "**partly unused**")
            unused_files += state == "**unused**"
            partly += state == "**partly unused**"
            unused_pages += len(gone)
            rows.append((f, s, len(pages), state, gone, pages, sorted(users.get((f, s), []))))
    dead = sorted(set(scriptlets) - live)
    return rows, sorted(missing), dead, (len(rows), unused_files, partly, unused_pages)


def table(header, rows):
    print("| " + " | ".join(header) + " |")
    print("|" + "---|" * len(header))
    for r in rows:
        print("| " + " | ".join(str(c) for c in r) + " |")
    print()


def main():
    game = sys.argv[1] if len(sys.argv) > 1 else game_folder()
    base = os.path.join(game, "dat")
    lang = archive(os.path.join(base, "common", "lang.dat"))
    names = {}
    for line in lang["string.tab"].decode("cp1250").splitlines():
        m = re.match(r"\s*(\d+)=(.*)", line)
        if m:
            names[int(m.group(1))] = m.group(2).strip()
    locs = {}
    for location in sorted(os.listdir(base)):
        path = os.path.join(base, location, "other.dat")
        if os.path.isfile(path):
            locs[location] = archive(path)
    common = locs["common"]
    exe = open(os.path.join(game, "gorky17.exe"), "rb").read().lower()

    def nm(i):
        if i is None:
            return "-"
        pl = names.get(i, "?")
        en = ENGLISH.get(i)
        return f"{pl} ({en})" if en and en != pl else pl

    templates = {}  # lower-case file name -> text
    for name, text in common.items():
        if name.lower().startswith("classes\\"):
            templates[name.split("\\")[-1].lower()] = text

    # Every nameID any script sets: a name nobody sets exists only in string.tab.
    # (common's variables\*.var are saved variable sets from development: they create nothing.)
    used_ids = set()
    for files in locs.values():
        for name, text in files.items():
            if not name.lower().startswith("variables\\"):
                used_ids.update(int(v) for v in re.findall(rb"\bnameID\s*=\s*(\d+)", text))

    # Who creates what, who loads which location, who places which fighter.
    instances = defaultdict(list)       # item template -> [(location, file, function, owner, count)]
    loaders = defaultdict(list)         # location -> [(from location, file, function)]
    fighters = defaultdict(list)        # battle -> [(instance, ft template, file)]
    attacks = defaultdict(lambda: defaultdict(set))  # battle -> instance -> {wp template}
    acts = []                           # (location, file, nameID, model)
    heroes = []                         # (location, file, nameID, hp, ft template or None)
    direct_items = []                   # (location, file, nameID, kind) for items with no template
    for location, files in locs.items():
        for name, text in files.items():
            if name.lower().startswith("classes\\") or name.lower().startswith("variables\\"):
                continue
            for m in NEW.finditer(text):
                instances[m.group(3).decode().lower()].append(
                    (location, stem(name), enclosing_function(text, m.start()),
                     (m.group(4) or b"").decode(), int(m.group(5)) if m.group(5) else 1))
            for m in LOAD.finditer(text):
                loaders[m.group(1).decode().strip()].append((location, stem(name), enclosing_function(text, m.start())))
            includes = [m.group(1).decode().lower() for m in INCLUDE.finditer(text)]
            for inc in includes:
                if re.match(r"c[wai]_", inc):
                    instances[inc].append((location, stem(name), "#include", "", 1))
            ft = [i for i in includes if i.startswith("ft_")]
            wp = [i for i in includes if i.startswith("wp_")]
            ext = name.rsplit(".", 1)[-1].lower()
            if ft and ext in ("ftr", "hro"):
                fighters[location].append((stem(name), ft[0], name))
            if wp:
                owner = OWNER.search(text)
                attacks[location][owner.group(1).decode() if owner else stem(name)].update(wp)
            if ext == "hro":
                heroes.append((location, stem(name), num(text, "nameID"), num(text, "max_hp"), ft[0] if ft else None))
            if ext == "act" or any(i.lower() == "actor.s" for i in includes):
                acts.append((location, stem(name), num(text, "nameID"), word(text, "meshFile")))
            if (ext in ("itm", "wpn") and not any(re.match(r"c[wai]_|wp_|ci_box", i) for i in includes)
                    and any(i.lower() in ("item.s", "weapon.s") for i in includes)):
                direct_items.append((location, stem(name), num(text, "nameID"), ext))
    for text in lang.values():
        for m in LOAD.finditer(text):
            loaders[m.group(1).decode().strip()].append(("dialogue", "-", "-"))

    def ft_info(t):
        text = templates.get(t, b"")
        act = [i.decode().lower() for i in INCLUDE.findall(text) if i.lower().startswith(b"act_")]
        act_text = templates.get(act[0], b"") if act else b""
        nid = num(act_text, "nameID") if act else num(text, "nameID")
        return nid, num(text, "max_hp") or num(text, "hp"), num(text, "level"), num(text, "armor", last=True), \
            num(text, "walk_range"), word(act_text, "meshFile") if act else None

    battles = sorted(l for l in locs if "__" in l)
    places = sorted(l for l in locs if l != "common" and "__" not in l)

    # ---- Cut content ----
    item_templates = sorted(t for t in templates if re.match(r"c[wai]_.*\.s$", t))
    weapons = [t for t in item_templates if t.startswith("cw_")]
    never = [t for t in item_templates if not instances.get(t)]
    never_weapons = [t for t in never if t.startswith("cw_")]
    # Do the never-created templates still have their model (meshFile, a .msh in common) and
    # picture (spriteFile, in common's sprite.dat)?
    sprites = {n.split("\\")[-1].split(".")[0].lower() for n in archive(os.path.join(base, "common", "sprite.dat"))}
    meshes = {n.split("\\")[-1][:-4].lower() for n in common if n.lower().endswith(".msh")}
    complete = [t for t in never if (word(templates[t], "meshFile") or "").lower() in meshes
                and (word(templates[t], "spriteFile") or "").lower() in sprites]
    exe_items = [t for t in item_templates if t.encode() in exe]
    ft_templates = sorted(t for t in templates if t.startswith("ft_"))
    placed_ft = Counter(f for b in fighters.values() for _, f, _ in b)
    engine_ft = [t for t in ft_templates if t.encode() in exe]
    cut_ft = [t for t in ft_templates if not placed_ft[t] and t not in engine_ft]
    wp_templates = sorted(t for t in templates if t.startswith("wp_"))
    placed_wp = Counter(w for b in attacks.values() for ws in b.values() for w in ws)
    cut_wp = [t for t in wp_templates if not placed_wp[t] and t.encode() not in exe]
    unloaded = [l for l in battles + places if l not in loaders]
    name_only = sorted(i for i in names if any(a <= i <= b for a, b in NAMED_RANGES) and i not in used_ids)
    print("Cut content:")
    print("  item templates never created:", ", ".join(never))
    print("  ... with their model and picture still in the data:", ", ".join(complete))
    print("  item templates named in gorky17.exe:", ", ".join(exe_items) or "none")
    print("  fighter templates never placed (and not made by the engine):", ", ".join(cut_ft))
    print("  fighters made by the engine (named in gorky17.exe):", ", ".join(engine_ft))
    print("  attack templates never given:", ", ".join(cut_wp))
    print("  locations nothing loads:", ", ".join(unloaded) or "none")
    print("  names in string.tab no script sets:", ", ".join(f"{i} {nm(i)}" for i in name_only))
    dlg_rows, dlg_missing, dead_scriptlets, dlg_counts = dialogues(lang, locs, exe, battles)
    print("  scriptlets nothing starts:", ", ".join(dead_scriptlets))
    print("  dialogues named but missing:", "; ".join(dlg_missing) or "none")
    print()

    # ---- Catalogue ----
    def source(s, f, fn):
        if s == "common":  # a cutscene scriptlet (common's scriptlets\*.scr)
            return f"scriptlet `{f}`" + (" (never runs)" if f.lower() in dead_scriptlets else "")
        if s == "dialogue":
            return "a dialogue"
        return f"`{s}`" + (f" ({fn})" if fn != "-" else "")

    def live_loaders(l):
        return [x for x in loaders.get(l, [])
                if x[0] != l and not (x[0] == "common" and x[1].lower() in dead_scriptlets)]
    dead_battles = [b for b in battles if not live_loaders(b)]

    def where(made):
        c = Counter(loc for loc, *_ in made)
        return ", ".join(f"{loc}" + (f" ×{n}" if n > 1 else "") for loc, n in sorted(c.items())) or "-"

    print("### Locations\n")
    started = defaultdict(list)
    for b in battles:
        for src, _, _ in loaders.get(b, []):
            started[src].append(b)
    rows = []
    for l in places:
        fr = sorted({source(*x) for x in loaders.get(l, []) if x[0] != l})
        items = sum(len([i for i in made if i[0] == l]) for made in instances.values())
        chests = sum(1 for t, made in instances.items() if t == "ci_box.s" for i in made if i[0] == l)
        people = [h[1] for h in heroes if h[0] == l]
        rows.append((f"`{l}`", ", ".join(fr) or "(start)", len(sorted(set(started[l]))),
                     chests, items, ", ".join(people) or "-"))
    table(["Location", "Entered from", "Battles started here", "Chests", "Items made", "Characters (.hro)"], rows)

    print("### Combat encounters\n")
    rows = []
    for b in battles:
        fr = sorted({source(*x) for x in loaders.get(b, []) if x[0] != b})
        foes = Counter(nm(ft_info(f)[0]) for _, f, _ in fighters[b])
        rows.append((f"`{b}`", ", ".join(f"{n} ×{c}" if c > 1 else n for n, c in sorted(foes.items())) or "-",
                     sum(foes.values()), "; ".join(fr) or "nothing", "**cut**" if b in dead_battles else "used"))
    table(["Battle", "Enemies", "Count", "Started from (function)", "Status"], rows)
    # Boss fights: the battle's .lev sets bossmonsterLevel (the game then plays boss music).
    bosses = [b for b in battles if any(n.lower().endswith(".lev") and re.search(rb"\bbossmonsterLevel\s*=\s*1\b", t)
                                        for n, t in locs[b].items())]
    print("Boss fights (their `.lev` sets `bossmonsterLevel = 1`; the game plays boss music for them):", ", ".join(f"`{b}`" for b in bosses) + "\n")

    print("### Monsters and enemies\n")
    rows = []
    for t in ft_templates:
        nid, hp, level, armor, walk, mesh = ft_info(t)
        mine = {(b, i) for b, fs in fighters.items() for i, ft, _ in fs if ft == t}
        att = sorted({w for b, owners in attacks.items() for inst, ws in owners.items()
                      if (b, inst) in mine for w in ws})
        att_names = ", ".join(sorted({names.get(num(templates.get(w, b""), "nameID"), w) for w in att})) or "-"
        in_battles = sorted({b for b, fs in fighters.items() for _, f, _ in fs if f == t})
        status = "placed" if placed_ft[t] else ("made by the engine" if t in engine_ft else "**cut**")
        rows.append((f"`{t}`", nm(nid), mesh or "-", *("-" if v is None else v for v in (hp, level, armor, walk)), att_names,
                     f"{placed_ft[t]} in {len(in_battles)}", status))
    table(["Template", "Name", "Model", "HP", "Level", "Armor", "Moves", "Attacks", "Placed (in battles)", "Status"], rows)

    print("### Monster attacks\n")
    print("Min dmg is None (not set) in every used template: an attack's damage is its Max dmg, and its reach, area and state come from its class in the exe (`Runtime/EnemyAI.md`, \"Enemy attack damage\"). The port changes some of them (`enemy_damage.txt`).\n")
    rows = []
    for t in wp_templates:
        text = templates[t]
        status = "used" if placed_wp[t] else ("made by the engine" if t.encode() in exe else "**cut**")
        rows.append((f"`{t}`", nm(num(text, "nameID")), num(text, "min_damage"), num(text, "max_damage"),
                     num(text, "range"), num(text, "max_range"), placed_wp[t], status))
    table(["Template", "Name", "Min dmg", "Max dmg", "Range", "Max range", "Given", "Status"], rows)

    print("### Characters with an inventory (.hro)\n")
    rows = [(f"`{loc}`", f, nm(nid), hp, f"`{ft}`" if ft else "-") for loc, f, nid, hp, ft in sorted(heroes)]
    table(["Location", "File", "Name", "Max HP", "Fights as"], rows)

    print("### Dialogue speakers\n")
    speakers = Counter()
    for n, text in lang.items():
        if n.endswith(".dlg"):
            speakers.update(m.group(1) for m in SPEAKER.finditer(text.decode("cp1250")))
    table(["Speaker", "Lines"], sorted(speakers.items(), key=lambda kv: -kv[1]))

    print("### Dialogues\n")
    table(["File", "Section", "Pages", "Status", "Pages never shown", "Shown by"],
          [(f"`{f}`", s, n, st, ", ".join(map(str, gone)) or "-", ", ".join(u) or "-")
           for f, s, n, st, gone, _, u in dlg_rows])
    print("### Dialogue pages never shown\n")
    for f, s, n, st, gone, pages, _ in dlg_rows:
        if gone:
            print(f"`{f}` ({s}):")
            for i in gone:
                who, lines = pages[i]
                print(f"- {i} {who}: {' / '.join(lines)}")
            print()

    print("### Animated scenery and people (.act)\n")
    rows = [(f"`{loc}`", f, nm(nid), mesh or "-") for loc, f, nid, mesh in sorted(acts)]
    table(["Location", "File", "Name", "Model"], rows)

    def item_rows(prefix, extra):
        rows = []
        for t in item_templates:
            if not t.startswith(prefix):
                continue
            text = templates[t]
            made = instances.get(t, [])
            owners = sorted({o for *_, o, _ in made if o})
            rounds = sum(c for *_, c in made)
            rows.append([f"`{t}`", nm(num(text, "nameID"))] + extra(text) +
                        [len(made), where([m for m in made if not m[3]]), ", ".join(owners) or "-",
                         "**cut**" if not made else ("**cut** (only empty stacks)" if prefix == "ca_" and rounds == 0 else "used")])
        return rows

    print("### Weapons\n")
    table(["Template", "Name", "Damage", "Range", "Ammo", "Hands", "Made", "Where (not starting gear)", "Starting gear of", "Status"],
          item_rows("cw_", lambda t: [f"{num(t, 'min_damage')}–{num(t, 'max_damage')}" if num(t, "min_damage") is not None
                                       else f"up to {num(t, 'max_damage')}",
                                       f"{num(t, 'range')}–{num(t, 'max_range')}" if num(t, "range") is not None
                                       else ("long" if num(t, "longAttack") else "-"),
                                       nm(num(t, "ammoUsed")) if (num(t, "ammoUsed") or -1) >= 0 else "-",
                                       2 if num(t, "two_handed") else 1]))
    print("### Ammo\n")
    table(["Template", "Name", "Made", "Where (not starting gear)", "Starting gear of", "Status"],
          item_rows("ca_", lambda t: []))
    print("### Other items\n")
    table(["Template", "Name", "Made", "Where (not starting gear)", "Starting gear of", "Status"],
          item_rows("ci_", lambda t: []))
    print("### Items made by one location (no template)\n")
    table(["Location", "File", "Name"], [(f"`{l}`", f, nm(n)) for l, f, n, _ in sorted(direct_items)])
    print("### Names with no object\n")
    table(["Id", "Name"], [(i, nm(i)) for i in name_only])

    orphan = [t for t in item_templates if t.startswith("ca_") and instances.get(t)
              and sum(c for *_, c in instances[t]) == 0]
    print(f"RESULT templates={len(item_templates)} weapons={len(weapons)} unused-weapons={len(never_weapons)} "
          f"unused-items={len(never) - len(never_weapons)} unused-complete={len(complete)} "
          f"exe-item-templates={len(exe_items)} orphan-ammo={len(orphan)} "
          f"locations={len(places)} battles={len(battles)} unloaded-locations={len(unloaded)} cut-battles={len(dead_battles)} boss-battles={len(bosses)} "
          f"fighter-templates={len(ft_templates)} cut-fighters={len(cut_ft)} engine-fighters={len(engine_ft)} "
          f"placed-fighters={sum(placed_ft.values())} attacks={len(wp_templates)} cut-attacks={len(cut_wp)} "
          f"heroes={len(heroes)} actors={len(acts)} location-items={len(direct_items)} name-only={len(name_only)} "
          f"dialogues={dlg_counts[0]} unused-dialogues={dlg_counts[1]} partly-unused-dialogues={dlg_counts[2]} "
          f"unused-pages={dlg_counts[3]} dead-scriptlets={len(dead_scriptlets)} missing-dialogues={len(dlg_missing)}")


if __name__ == "__main__":
    main()

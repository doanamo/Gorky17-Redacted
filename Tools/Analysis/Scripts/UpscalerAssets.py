#!/usr/bin/env python3
"""Writes Data/upscaler_assets.txt, the list of every picture the neural upscaler makes, that comes with the port; or checks it.

The list holds no part of a picture: a line has its kind, its name in the cache (with its size and a hash of its colours), the tiles it takes,
how many of them are the same as one before, their side, the setting that has it drawn anew, and where the game has it at all:
the settings its colours depend on ("!": off) and the release's language. Reader: Source/Settings/src/upscaler.rs.

The pictures come from the built game's `--neural-upscaler-cache list`, which reads the game's files and doesn't start the game: once for each
release and each value of those settings. Run it again when what is upscaled, its colours, the tiles or the names in the cache change.

Usage: python3 -I Tools/Analysis/Scripts/UpscalerAssets.py [--check] GAME_FOLDER ...   (one folder a release, e.g. Game/English Game/Polish)
--check: compares only, and prints ok or DIFF (exit 1); with the folders of some releases, only those.
"""

import itertools
import json
import subprocess
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
LIST = ROOT / "Data/upscaler_assets.txt"
FULL, DEBLOCK, SHIRT = "full-colour", "deblock-scenery", "smooth-mcfadden-shirt"
SETTINGS = [FULL, DEBLOCK, SHIRT]
KEY = 2  # kind and name: the same picture


def language(folder):
    info = json.loads((folder / "goggame-1207658744.info").read_text())
    return info["languages"][0].split("-")[0].lower()


def listed(folder, on):
    """The lines of one run, `on` telling each setting's value."""
    switches = [f"--{name}" if value else f"--no-{name}" for name, value in on.items()]
    with tempfile.TemporaryDirectory() as saves:
        run = subprocess.run([ROOT / "Build/Game", "--neural-upscaler-cache", "list", "--saves", saves, "--game-folder", folder, *switches], cwd=ROOT, capture_output=True, text=True)
    if run.returncode:
        sys.exit(f"the game ended with {run.returncode}:\n{run.stderr[-2000:]}")
    return [tuple(line.split("\t")) for line in run.stdout.splitlines()]


def holds(only, release, on):
    def one(word):
        if word.startswith("language:"):
            return word == f"language:{release}"
        return not on[word[1:]] if word.startswith("!") else on[word]
    return all(map(one, only.split()))


def all_runs(folders):
    """Every release's lines for every value of the settings, the defaults first."""
    values = [dict(zip(SETTINGS, v)) for v in itertools.product([True, False], repeat=len(SETTINGS))]
    # Without the full colours nothing is deblocked: the same run.
    runs = [(language(f), f, on) for f in folders for on in values if on[FULL] or on[DEBLOCK]]
    with ThreadPoolExecutor(4) as pool:
        lines = list(pool.map(lambda run: listed(run[1], run[2]), runs))
    found = [(release, on, l) for (release, _, on), l in zip(runs, lines)]
    return found + [(release, {**on, DEBLOCK: False}, l) for release, on, l in found if not on[FULL]]


def merged(runs):
    releases = {release for release, _, _ in runs}
    lines, where = {}, {}
    for release, on, listed_there in runs:
        for line in listed_there:
            lines.setdefault(line[:KEY], line)
            where.setdefault(line[:KEY], []).append((release, on))
    out = []
    for key, line in lines.items():
        only = [f"language:{release}" for release in releases if len(releases) > 1 and {r for r, _ in where[key]} == {release}]
        for name in SETTINGS:
            seen = {on[name] for _, on in where[key]}
            only += [] if len(seen) == 2 else [name if True in seen else f"!{name}"]
        out.append((*line, " ".join(only)))
    return out


def main():
    check = "--check" in sys.argv
    folders = [Path(a).resolve() for a in sys.argv[1:] if a != "--check"]
    if not folders:
        sys.exit(__doc__)
    runs = all_runs(folders)
    if not check:
        LIST.write_text("".join("\t".join(line) + "\n" for line in merged(runs)))
    lines = [tuple(line.split("\t")) for line in LIST.read_text().splitlines()]
    wrong = 0
    for release, on, there in runs:
        ours = {line[:KEY] for line in lines if holds(line[-1], release, on)}
        theirs = {line[:KEY] for line in there}
        name = f"{release} {' '.join(n if v else '!' + n for n, v in on.items())}: {len(theirs)} pictures"
        print(f"{'ok  ' if ours == theirs else 'DIFF'} {name}", *([] if ours == theirs else [f"{len(theirs - ours)} not in the list, {len(ours - theirs)} only there"]))
        wrong += ours != theirs
    print(f"{len(lines)} lines in {LIST.relative_to(ROOT)}")
    sys.exit(1 if wrong else 0)


main()

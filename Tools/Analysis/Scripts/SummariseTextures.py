"""Sums up the `gorky17: texture-dump:` lines of a --dump-textures run (texture_study.rs).

Usage: python3 -I Tools/Analysis/Scripts/SummariseTextures.py LOG

Prints one line per texture surface (size, format, alpha, opaque share, sampler states seen,
how many different contents it was drawn with, the files saved), then totals by size and by
format, then the last `texture-cover:` lines (magnification on screen per surface).
"""
import collections
import re
import sys

LINE = re.compile(
    r"texture-dump: surface (0x[0-9a-f]+) (\d+x\d+) masks (\S+) (\S+) (\S+) (\S+) alpha (\w+) "
    r"opaque ([\d.]+) mag (\d+) min (\d+) u (\d+) v (\d+) content (\d+)(?: saved (tex_\d+))?(.*)$")


def main():
    surfaces = collections.OrderedDict()
    for line in open(sys.argv[1], errors="replace"):
        m = LINE.search(line)
        if not m:
            continue
        surface, size, r, g, b, a, alpha, opaque, mag, mn, u, v, content, saved, rest = m.groups()
        s = surfaces.setdefault(surface, {"size": size, "masks": (r, g, b, a), "alpha": alpha,
                                          "opaque": opaque, "sampling": set(), "contents": 0,
                                          "saved": [], "notes": set()})
        s["sampling"].add(f"mag {mag} min {mn} u {u} v {v}")
        s["contents"] = max(s["contents"], int(content))
        if saved:
            s["saved"].append(saved)
        if rest.strip():
            s["notes"].add(rest.strip())
    fmt = lambda masks: "/".join(masks)
    for surface, s in surfaces.items():
        print(f"{surface} {s['size']:>9} masks {fmt(s['masks'])} alpha {s['alpha']:3} opaque {s['opaque']} "
              f"contents {s['contents']:3} [{'; '.join(sorted(s['sampling']))}] {' '.join(s['saved'])} {' '.join(sorted(s['notes']))}")
    print(f"surfaces: {len(surfaces)}")
    for key, name in (("size", "size"), ("masks", "format")):
        counts = collections.Counter(fmt(s[key]) if key == "masks" else s[key] for s in surfaces.values())
        print(f"by {name}: " + ", ".join(f"{k} {n}" for k, n in counts.most_common()))
    sampling = collections.Counter(x for s in surfaces.values() for x in s["sampling"])
    print("sampler states: " + ", ".join(f"{k}: {n}" for k, n in sampling.most_common()))
    cover = [l.split("texture-cover: ", 1)[1].strip() for l in open(sys.argv[1], errors="replace") if "texture-cover: " in l]
    if cover:
        last = cover[-1].split()[1]
        print(f"magnification at flip {last} (twin pixels per texel; share of screen area over 1, 2, 4):")
        for l in cover:
            if l.split()[1] == last:
                print("  " + l.split(" ", 2)[2])


main()

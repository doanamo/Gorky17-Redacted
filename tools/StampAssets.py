#!/usr/bin/env python3
"""Tags every file index.html loads from assets/ with a version made from the file's contents
(src="assets/css/site.css?v=1a2b3c4d"). GitHub Pages lets browsers keep a file for 10 minutes, so
without the tag a visitor can get a new page with an old stylesheet or script; a changed file gets a
new address, which browsers fetch at once. Files referenced from CSS or JS are not tagged.

Run it after changing anything under assets/ and before committing. With --check it changes
nothing and lists the tags that are out of date, exiting with 1 if there are any.

Usage: python3 -I tools/StampAssets.py [--check]   (run from the site folder)"""
import hashlib, re, sys

PAGE = "index.html"
LINK = re.compile(r'((?:src|href)=")(assets/[^"?#]+)(?:\?v=[0-9a-f]*)?(")')

def version(path):
    with open(path, "rb") as f:
        return hashlib.sha1(f.read()).hexdigest()[:8]

with open(PAGE, encoding="utf-8") as f:
    page = f.read()
stamped = LINK.sub(lambda m: f"{m[1]}{m[2]}?v={version(m[2])}{m[3]}", page)

if "--check" in sys.argv[1:]:
    stale = sorted({m[2] for m in LINK.finditer(page) if f"{m[2]}?v={version(m[2])}\"" not in m[0]})
    for path in stale:
        print("out of date:", path)
    sys.exit(1 if stale else 0)
if stamped != page:
    with open(PAGE, "w", encoding="utf-8") as f:
        f.write(stamped)

"""Compares two function lists written by ExportFunctions.java, by entry address.

Prints how many functions are gone, new, or changed in size. Exit code 0 if identical.

Usage: python3 -I Tools/Analysis/Scripts/CompareFunctions.py <before.json> <after.json>
"""
import json
import sys


def main(before_path, after_path):
    before = {f["entry"]: f for f in json.load(open(before_path))}
    after = {f["entry"]: f for f in json.load(open(after_path))}
    gone = sorted(set(before) - set(after), key=lambda a: int(a, 16))
    new = sorted(set(after) - set(before), key=lambda a: int(a, 16))
    resized = [(a, before[a]["size"], after[a]["size"]) for a in before
               if a in after and before[a]["size"] != after[a]["size"]]
    print(f"{len(before)} -> {len(after)} functions: {len(gone)} gone, {len(new)} new, {len(resized)} changed size")
    for label, items in (("gone", gone), ("new", new), ("changed size", resized)):
        if items:
            print(f"  {label}: {items[:10]}{' ...' if len(items) > 10 else ''}")
    return 0 if not (gone or new or resized) else 1


if __name__ == "__main__":
    sys.exit(main(*sys.argv[1:3]))

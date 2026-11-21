#!/usr/bin/env python3
"""What a function's time is made of, from a macOS `sample` report (its call graph).

Finds every node whose name contains NAME and adds up, over all of them, the counts of the
functions called directly from it (one level down, or DEPTH levels), by name. Prints the
heaviest, with the NAME nodes' own total. Used for the smooth models' cost
(Source/Runtime/RESULTS.md, "Smooth models: the cost"), with reports from
Source/Runtime/ProfileRender.sh (PROFILE_SAMPLE=1).

Usage: python3 -I Tools/Analysis/Scripts/SampleChildren.py SAMPLE.txt NAME [DEPTH (default 1)] [TOP (default 15)]
"""
import re
import sys
from collections import defaultdict

LINE = re.compile(r"^(?P<lead>[\s+!:|]*?)(?P<count>\d+) (?P<name>\S+)")


def main():
    if len(sys.argv) < 3:
        sys.exit(__doc__)
    path, needle = sys.argv[1], sys.argv[2]
    depth = int(sys.argv[3]) if len(sys.argv) > 3 else 1
    top = int(sys.argv[4]) if len(sys.argv) > 4 else 15
    nodes = []
    with open(path, errors="replace") as f:
        in_graph = False
        for line in f:
            if line.startswith("Call graph:"):
                in_graph = True
                continue
            if in_graph and line.startswith("Total number in stack"):
                break
            if not in_graph:
                continue
            m = LINE.match(line)
            if m:
                nodes.append((len(m.group("lead")), int(m.group("count")), m.group("name")))
    total = 0
    children = defaultdict(int)
    i = 0
    while i < len(nodes):
        level, count, name = nodes[i]
        if needle not in name:
            i += 1
            continue
        total += count
        # The levels of this node's subtree: indentation grows by 2 characters a level.
        j = i + 1
        child_levels = sorted({n[0] for n in nodes[i + 1:i + 400] if n[0] > level})
        want = child_levels[depth - 1] if len(child_levels) >= depth else None
        while j < len(nodes) and nodes[j][0] > level:
            if nodes[j][0] == want:
                children[nodes[j][2]] += nodes[j][1]
            j += 1
        i = j
    print(f"{needle}: {total} samples in its nodes")
    for name, n in sorted(children.items(), key=lambda x: -x[1])[:top]:
        print(f"  {n:6d}  {name[:110]}")


if __name__ == "__main__":
    main()

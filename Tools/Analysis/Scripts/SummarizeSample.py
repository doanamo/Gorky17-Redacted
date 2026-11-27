"""Summarizes one thread of a macOS `sample` report (Source/Verify/Measure/ProfileRender.sh).

Usage: python3 -I Tools/Analysis/Scripts/SummarizeSample.py REPORT [THREAD] [N]
  THREAD: a part of the thread's line (default "game"); N: lines per table (default 30).
Prints the thread's samples, then the functions with the most inclusive samples (a function
counted once per stack, however deep it recurses) and the most self samples (on top of the
stack), each as a share of the thread's samples.
"""
import re
import sys

NODE = re.compile(r"^(?P<indent>[ +!:|]*)(?P<count>\d+) (?P<name>.+?)(?:  \(in (?P<lib>[^)]+)\).*)?$")


def short(name, lib):
    name = name.strip()
    # Rust symbols: keep the path's readable words (…direct3d…Renderer…paint_pixels).
    if name.startswith("_RNv") or name.startswith("_RIN"):
        words = re.findall(r"\d+([A-Za-z_][A-Za-z0-9_]*)", name)
        words = [w for w in words if not re.match(r"^(Cs|Nt|Nv|Ms|B\d)", w) and len(w) > 2]
        name = "::".join(words[:6]) or name[:60]
    return f"{name[:90]} [{lib}]" if lib else name[:90]


def main():
    report = sys.argv[1]
    thread = sys.argv[2] if len(sys.argv) > 2 else "game"
    top = int(sys.argv[3]) if len(sys.argv) > 3 else 30
    lines = open(report, encoding="utf-8", errors="replace").read().splitlines()
    start = next(i for i, l in enumerate(lines) if re.match(r"^ +\d+ Thread_\S+" + r".*" + re.escape(thread), l))
    total = int(lines[start].split()[0])
    base = len(lines[start]) - len(lines[start].lstrip())
    nodes = []  # (depth column, count, name)
    for l in lines[start + 1:]:
        m = NODE.match(l)
        if not m or l.strip() == "" or len(m.group("indent")) <= base:
            break
        nodes.append((len(m.group("indent")), int(m.group("count")), short(m.group("name"), m.group("lib"))))
    inclusive, self_ = {}, {}
    stack = []  # (column, name)
    for i, (col, count, name) in enumerate(nodes):
        while stack and stack[-1][0] >= col:
            stack.pop()
        if name not in (n for _, n in stack):
            inclusive[name] = inclusive.get(name, 0) + count
        children = 0
        for c2, n2, _ in nodes[i + 1:]:
            if c2 <= col:
                break
            if not children or c2 == child_col:
                child_col = c2
                children += n2
        self_[name] = self_.get(name, 0) + count - children
        stack.append((col, name))
    print(f"{report}: thread {thread!r}, {total} samples")
    for title, table in (("inclusive", inclusive), ("self", self_)):
        print(f"\n{title}:")
        for name, n in sorted(table.items(), key=lambda kv: -kv[1])[:top]:
            print(f"  {100 * n / total:5.1f}%  {n:6d}  {name}")


if __name__ == "__main__":
    main()

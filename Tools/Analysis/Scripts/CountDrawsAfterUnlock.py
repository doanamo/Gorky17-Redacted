"""Counts, per frame of a --log-bridge log, the Direct3D draws made after the frame's last
colour Unlock (the location's interface pass): a layer drawn over the finished picture
(render scale, direct3d.rs) would sit over these draws instead of under them.

Usage: python3 -I Tools/Analysis/Scripts/CountDrawsAfterUnlock.py LOG
Prints the number of frames, the frames with draws after the last Unlock and a histogram.
"""
import collections
import sys


def main():
    frames = []
    current = []
    for line in open(sys.argv[1], errors="replace"):
        if not line.startswith("bridge: "):
            continue
        if line.startswith("bridge: flip"):
            frames.append(current)
            current = []
        elif line.startswith(("bridge: draw", "bridge: unlock", "bridge: lock")):
            current.append(line.split()[1])
    after = collections.Counter()
    with_draws = 0
    for events in frames:
        last = max((i for i, e in enumerate(events) if e == "unlock"), default=None)
        n = 0 if last is None else sum(1 for e in events[last + 1:] if e == "draw")
        after[n] += 1
        with_draws += n > 0
    print(f"frames {len(frames)}, with draws after the last Unlock {with_draws}")
    print("draws after the last Unlock: frames " + ", ".join(f"{k}: {v}" for k, v in sorted(after.items())))


main()

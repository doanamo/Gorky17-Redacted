"""Counts, per frame of a --log-bridge log, the writes into the twins (Direct3D draws, clears
and Locks) made after the frame's last Unlock (the location's interface pass): the interface is
drawn by the window over the finished twin, so what is drawn into it that late would lie under it
(but for light, render/renderer.rs `light_pass`).
(stretch writes no log line and is not counted here.)

Usage: python3 -I Tools/Analysis/Scripts/CountDrawsAfterUnlock.py LOG
Prints the number of frames, the frames with such writes after the last Unlock and a histogram.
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
        elif line.startswith(("bridge: draw", "bridge: clear", "bridge: unlock", "bridge: lock")):
            current.append(line.split()[1])
    after = collections.Counter()
    with_writes = 0
    for events in frames:
        last = max((i for i, e in enumerate(events) if e == "unlock"), default=None)
        n = 0 if last is None else sum(1 for e in events[last + 1:] if e in ("draw", "clear", "lock"))
        after[n] += 1
        with_writes += n > 0
    print(f"frames {len(frames)}, with writes after the last Unlock {with_writes}")
    print("writes after the last Unlock: frames " + ", ".join(f"{k}: {v}" for k, v in sorted(after.items())))


main()

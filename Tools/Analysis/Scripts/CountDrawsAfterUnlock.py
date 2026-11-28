"""Counts, per frame of a --log-bridge log, the writes into the twins (Direct3D draws, clears
and Locks) made after the frame's last Unlock (the location's interface pass): a layer drawn
over the finished picture (render scale, direct3d/renderer.rs `interface_layer`) would sit over these
instead of under them. Renderer::draw, clear, stretch and every other colour Lock drop the
layer for the frame, so this counts the frames that show the twin's own copy of the interface.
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

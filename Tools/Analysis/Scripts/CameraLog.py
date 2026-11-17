#!/usr/bin/env python3 -I
"""Reads the runtime's --log-camera lines (camera.rs) and tells how the location's camera moves
from one drawing to the next.

Usage: Tools/Analysis/Scripts/CameraLog.py LOG [FIRST_DRAW LAST_DRAW]

With the characters' lines (characters.rs, also under --log-camera), the character that moved
most is followed too: its x on screen is its shown x minus the camera's shown x (world units,
about pixels). A second line "CHARACTER obj=... moving_draws=N still_while_walking=S
screen_steps=<dx>:<count>,... jerk=J": still_while_walking counts drawings that showed it at
the same place as the drawing before although it walks (it moved in the tick before or after);
jerk is the mean change of its screen step from one drawing to the next (0 = perfectly even);
steps over 64 (cuts) are left out.

Only drawings of the location (screen 1) count. For each pair of consecutive drawings:
- whether a tick ran in between (the tick count went up), and how many;
- whether the game's camera moved, and whether it moved without a tick (it would then move
  on drawings too, not only on ticks);
- the step of the position shown on screen ("shown": the camera, or the blended one).
Prints a summary:
"RESULT draws=N ticks_between=<n>:<count>,... camera_moves=M moves_without_tick=W
 shown_still_while_moving=S shown_steps=<dx,dy>:<count>,..."
shown_still_while_moving counts drawings that showed the same position as the one before
although the camera was scrolling (it moved in the tick before or after): the stutter.
"""
import collections
import re
import sys

LINE = re.compile(r"camera: draw (\d+) ms ([\d.]+) screen (\d+) tick (\d+) fraction (\S+) "
                  r"camera (-?\d+),(-?\d+) shown (-?\d+),(-?\d+)")


CHAR = re.compile(r"characters: tick (\d+) obj (0x[0-9a-f]+) now (\S+),\S+,\S+,\S+ shown (\S+),\S+,\S+,\S+")


def characters(path, draws):
    """Follows the character that moved most; draws: the location's drawings (from main)."""
    shown_camera = {d[0]: d[6][0] for d in draws}
    seen = {}  # obj -> {draw: (now_x, shown_x)}
    draw = None
    with open(path, errors="replace") as f:
        for line in f:
            m = LINE.search(line)
            if m:
                draw = int(m.group(1))
                continue
            m = CHAR.search(line)
            if m and draw in shown_camera:
                seen.setdefault(m.group(2), {})[draw] = (float(m.group(3)), float(m.group(4)))
    if not seen:
        return
    def travel(v):
        xs = [v[d][0] for d in sorted(v)]
        return sum(abs(b - a) for a, b in zip(xs, xs[1:]))
    obj = max(seen, key=lambda o: travel(seen[o]))
    v = seen[obj]
    ds = sorted(v)
    steps = collections.Counter()
    moving = still = 0
    screen_steps = []
    for i in range(1, len(ds)):
        a, b = ds[i - 1], ds[i]
        if b != a + 1:
            continue
        walking = v[b][0] != v[a][0] or (i + 1 < len(ds) and v[ds[i + 1]][0] != v[b][0])
        if not walking:
            continue
        moving += 1
        if v[b][1] == v[a][1]:
            still += 1
        step = (v[b][1] - shown_camera[b]) - (v[a][1] - shown_camera[a])
        if abs(step) > 64:
            continue  # a cut (a new place, the camera's or the character's), not walking
        screen_steps.append(step)
        steps[round(step)] += 1
    jerk = sum(abs(y - x) for x, y in zip(screen_steps, screen_steps[1:])) / max(1, len(screen_steps) - 1)
    fmt = ",".join(f"{k}:{n}" for k, n in sorted(steps.items()))
    print(f"CHARACTER obj={obj} moving_draws={moving} still_while_walking={still} screen_steps={fmt} jerk={jerk:.2f}")


def main():
    path = sys.argv[1]
    first = int(sys.argv[2]) if len(sys.argv) > 2 else 0
    last = int(sys.argv[3]) if len(sys.argv) > 3 else 1 << 62
    draws = []
    with open(path, errors="replace") as f:
        for line in f:
            m = LINE.search(line)
            if not m:
                continue
            d = [int(m.group(1)), float(m.group(2)), int(m.group(3)), int(m.group(4)),
                 float(m.group(5)), (int(m.group(6)), int(m.group(7))),
                 (int(m.group(8)), int(m.group(9)))]
            if d[2] == 1 and first <= d[0] <= last:
                draws.append(d)
    between = collections.Counter()
    shown_steps = collections.Counter()
    moves = without_tick = still = 0
    for i in range(1, len(draws)):
        a, b = draws[i - 1], draws[i]
        if b[0] != a[0] + 1:
            continue  # another screen drew in between
        ticks = b[3] - a[3]
        between[ticks] += 1
        moved = b[5] != a[5]
        if moved:
            moves += 1
            if ticks == 0:
                without_tick += 1
        step = (b[6][0] - a[6][0], b[6][1] - a[6][1])
        shown_steps[step] += 1
        # scrolling around this drawing: the camera moved since the drawing before, or moves
        # by the next one
        nxt = draws[i + 1] if i + 1 < len(draws) and draws[i + 1][0] == b[0] + 1 else None
        scrolling = moved or (nxt is not None and nxt[5] != b[5])
        if scrolling and step == (0, 0):
            still += 1
    fmt = lambda c: ",".join(f"{k}:{v}" for k, v in sorted(c.items()))
    steps = ",".join(f"{k[0]};{k[1]}:{v}" for k, v in sorted(shown_steps.items()))
    print(f"RESULT draws={len(draws)} ticks_between={fmt(between)} camera_moves={moves} "
          f"moves_without_tick={without_tick} shown_still_while_moving={still} shown_steps={steps}")
    characters(path, draws)


if __name__ == "__main__":
    main()

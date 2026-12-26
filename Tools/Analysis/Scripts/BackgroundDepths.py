#!/usr/bin/env python3
"""BackgroundDepths.py GAME_FOLDER [NAME]: how each location's painted background was seen, for the
clouds' shadows (Source/Runtime/src/render/clouds.rs, `OUTDOORS`; Runtime/Light.md, "Cloud shadows").

Reads `background\\*.cfg` and `*.zbf` from the locations' sprite packs (dat/<location>/sprite.dat).
Prints one line per background with a .cfg:
    <name> view pitch <degrees>       the camera's place (vx vy vz) and target (tx ty tz)
    <name> map rise <pixels>          a map of heights (`rotxy`): how many pixels a vertical wall
                                      rises for each step of the 8-bit depth picture
and a summary line. The rise is the commonest slope over 40 rows of the map's straight vertical
runs; slopes under 8 steps are ground, not walls.

A .zbf is "zbc1", width, height (32 bits each), then runs of 16-bit values, row by row: a count
byte and a flag byte, 0x80 one value repeated, 0xc0 as many values (the flag's low six bits are
the count's high ones). Every value's low byte is 0.
Run with python3 -I.
"""
import collections, math, os, re, struct, sys


def files(pack):
    """The pack's `background\\` files: name -> bytes."""
    data = open(pack, 'rb').read()
    found = {}
    for m in re.finditer(rb'background\\([^\0]+)\0', data[:1 << 20]):
        offset, size = struct.unpack_from('<II', data, m.start() - 16)
        found[m.group(1).decode('latin1')] = data[offset:offset + size]
    return found


def depths(data):
    """A .zbf's width, height and values (their high bytes)."""
    width, height = struct.unpack_from('<II', data, 4)
    out, i = bytearray(), 12
    while len(out) < width * height:
        count, flag = data[i] | (data[i + 1] & 0x3f) << 8, data[i + 1]
        i += 2
        if flag & 0x40:
            out += data[i + 1:i + 2 * count:2]
            i += 2 * count
        else:
            out += data[i + 1:i + 2] * count
            i += 2
    return width, height, out


def rise(data):
    width, height, z = depths(data)
    slopes = collections.Counter()
    for x in range(0, width, 5):
        column = z[x::width]
        for y in range(0, height - 40, 20):
            s = column[y:y + 41]
            d = s[40] - s[0]
            if d >= 8 and all(abs(s[k] - s[0] - d * k / 40) <= 1 for k in range(0, 41, 5)):
                slopes[d] += 1
    if not slopes:
        return None
    # The mean over the commonest slope and its neighbours.
    top = slopes.most_common(1)[0][0]
    near = [(d, slopes[d]) for d in (top - 1, top, top + 1)]
    return 40 * sum(n for _, n in near) / sum(d * n for d, n in near)


def main():
    root, only = os.path.join(sys.argv[1], 'dat'), sys.argv[2] if len(sys.argv) > 2 else None
    views = maps = 0
    for location in sorted(os.listdir(root)):
        pack = os.path.join(root, location, 'sprite.dat')
        if not re.match(r'\d\d_', location) or only not in (None, location) or not os.path.isfile(pack):
            continue
        found = files(pack)
        for name in sorted(n for n in found if n.endswith('.cfg')):
            values = {}
            for line in found[name].decode('latin1').splitlines():
                words = line.split()
                if len(words) == 2:
                    try:
                        values[words[0]] = float(words[1].replace(',', '.'))
                    except ValueError:
                        pass
            if 'vx' in values:
                x, y, z = (values['t' + k] - values['v' + k] for k in 'xyz')
                print(f"{location} view pitch {math.degrees(math.atan2(-y, math.hypot(x, z))):.1f}")
                views += 1
            elif 'rotxy' in values:
                r = rise(found[name[:-4] + '.zbf'])
                print(f"{location} map rise {'none' if r is None else f'{r:.2f}'}")
                maps += 1
    print(f"views {views}, maps {maps}")


if __name__ == '__main__':
    main()

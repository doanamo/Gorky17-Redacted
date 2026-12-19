#!/usr/bin/env python3
"""JpegBackgrounds.py GAME_FOLDER: the JPEG pictures inside the locations' sprite packs
(dat/<location>/sprite.dat), found by their start marker and read up to their scan: size, the
kind of frame (baseline or progressive), each component's sampling factors, and the quality the
luma table stands for (IJG's scale: 100 * (1 - DC step / 2 / 8) rounded is not exact, so the
table's DC and its first AC steps are printed instead).

Prints one line per picture and a summary line:
    jpegs N, sizes {WxH: count}, sampling {pattern: count}, frames {kind: count}, luma DC steps {step: count}
Run with python3 -I.
"""
import collections, os, struct, sys

def parse(data, at):
    """The JPEG starting at `at`: (width, height, frame, sampling, luma DC/AC1/AC2 steps), or None."""
    i, tables, frame, size, sampling = at + 2, {}, None, None, None
    while i + 4 <= len(data):
        if data[i] != 0xFF:
            return None
        marker = data[i + 1]
        if marker == 0xFF:
            i += 1
            continue
        length = struct.unpack_from('>H', data, i + 2)[0]
        body = data[i + 4:i + 2 + length]
        if marker == 0xDB:
            k = 0
            while k < len(body):
                precision, table = body[k] >> 4, body[k] & 15
                n = 128 if precision else 64
                values = (struct.unpack_from('>64H', body, k + 1) if precision else body[k + 1:k + 65])
                tables[table] = list(values)
                k += 1 + n
        elif marker in (0xC0, 0xC1, 0xC2):
            frame = {0xC0: 'baseline', 0xC1: 'extended', 0xC2: 'progressive'}[marker]
            h, w, count = struct.unpack_from('>HHB', body, 1)
            size = (w, h)
            comps = [(body[6 + 3 * c], body[7 + 3 * c] >> 4, body[7 + 3 * c] & 15, body[8 + 3 * c]) for c in range(count)]
            sampling = ' '.join(f'{h}x{v}' for (_, h, v, _) in comps)
            luma_table = comps[0][3]
        elif marker == 0xDA:
            if not size or luma_table not in tables:
                return None
            t = tables[luma_table]  # zigzag order: DC, then (0,1), (1,0)
            return size, frame, sampling, (t[0], t[1], t[2])
        i += 2 + length
    return None

def main():
    root = os.path.join(sys.argv[1], 'dat')
    sizes, samplings, frames, dcs = (collections.Counter() for _ in range(4))
    n = 0
    for location in sorted(os.listdir(root)):
        path = os.path.join(root, location, 'sprite.dat')
        if not os.path.isfile(path):
            continue
        data = open(path, 'rb').read()
        at = data.find(b'\xff\xd8\xff')
        while at >= 0:
            try:
                p = parse(data, at)
            except (struct.error, IndexError, KeyError):
                p = None  # the bytes only looked like a start
            if p:
                (w, h), frame, sampling, steps = p
                n += 1
                sizes[f'{w}x{h}'] += 1
                samplings[sampling] += 1
                frames[frame] += 1
                dcs[steps[0]] += 1
                print(f'{location}: {w}x{h} {frame} sampling {sampling} luma steps DC {steps[0]} AC {steps[1]} {steps[2]}')
            at = data.find(b'\xff\xd8\xff', at + 3)
    fmt = lambda c: '{' + ', '.join(f'{k}: {v}' for k, v in sorted(c.items(), key=lambda kv: str(kv[0]))) + '}'
    print(f'jpegs {n}, sizes {fmt(sizes)}, sampling {fmt(samplings)}, frames {fmt(frames)}, luma DC steps {fmt(dcs)}')

main()

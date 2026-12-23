"""The items' pictures (the two-frame sprite sets of common's sprite.dat): lists each set's large
and small frame sizes and how the small frame lies in the large one, fitted on brightness within
the shapes: the scale (large pixels a small pixel), the large frame's point under the small one's
corner, the correlation there and the share of the shapes that agrees (render/item_pictures.rs).
The last line counts the sets, the items' among them (sizes as item_icons.rs tells them by).
Usage: python3 -I Tools/Analysis/Scripts/ItemPictures.py [OutputDir (a PNG per set: small, large
at the fit, both 4 times enlarged)]"""
import os, struct, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from GameFolder import game_folder  # noqa: E402
from SpriteFrames import decode, png  # noqa: E402


def sets(dat):
    """The file's sprite sets: (name, frames as (w, h, pixels))."""
    for i in range(struct.unpack_from('<I', dat, 0)[0]):
        at = 0x20 + 128 * i
        start, size = struct.unpack_from('<II', dat, at)
        name = dat[at + 16:at + 128].split(b'\0')[0].decode('latin-1')
        if not name.lower().endswith('.spr'):
            continue
        spr = dat[start:start + size]
        n = struct.unpack_from('<I', spr, 8)[0]
        yield name, [decode(spr, *struct.unpack_from('<II', spr, 0xc + 8 * f)[::-1]) for f in range(n)]


def luminance(c):
    return 0.299 * (c >> 11) * 255 / 31 + 0.587 * (c >> 5 & 63) * 255 / 63 + 0.114 * (c & 31) * 255 / 31


def sums(frame):
    """Summed-area tables of the frame's coverage and its brightness."""
    w, h, px = frame
    cover, light = [[0] * (w + 1)], [[0] * (w + 1)]
    for y in range(h):
        c, l, rc, rl = [0], [0], 0, 0
        for x in range(w):
            p = px[y * w + x]
            if p is not None:
                rc += 1
                rl += luminance(p)
            c.append(cover[y][x + 1] + rc)
            l.append(light[y][x + 1] + rl)
        cover.append(c)
        light.append(l)
    return cover, light


def score(small, large, tables, kx, ky, ox, oy):
    """Brightness correlation and shape agreement of the small frame with the large one's boxes."""
    (w, h, px), (lw, lh, _), (cover, light) = small, large, tables
    n = sa = sb = saa = sbb = sab = same = 0
    xs = [min(max(round(ox + x * kx), 0), lw) for x in range(w + 1)]
    ys = [min(max(round(oy + y * ky), 0), lh) for y in range(h + 1)]
    for y in range(h):
        y0, y1 = ys[y], ys[y + 1]
        for x in range(w):
            x0, x1 = xs[x], xs[x + 1]
            box = lambda t: t[y1][x1] - t[y0][x1] - t[y1][x0] + t[y0][x0]
            area, c, p = (x1 - x0) * (y1 - y0), box(cover), px[y * w + x]
            inside = area > 0 and 2 * c >= area
            same += inside == (p is not None)
            if inside and p is not None:
                a, b = luminance(p), box(light) / c
                n += 1; sa += a; sb += b; saa += a * a; sbb += b * b; sab += a * b
    if n < 2:
        return -1, 0
    va, vb = saa - sa * sa / n, sbb - sb * sb / n
    return ((sab - sa * sb / n) / (va * vb) ** 0.5 if va > 0 and vb > 0 else 0), same / (w * h)


def bounds(frame):
    w, h, px = frame
    xs = [i % w for i, p in enumerate(px) if p is not None]
    ys = [i // w for i, p in enumerate(px) if p is not None]
    return min(xs), min(ys), max(xs) + 1, max(ys) + 1


def fit(small, large):
    """The best kx, ky, ox, oy near the two shapes' bounds, by coordinate descent."""
    s, l, tables = bounds(small), bounds(large), sums(large)
    kx, ky = (l[2] - l[0]) / (s[2] - s[0]), (l[3] - l[1]) / (s[3] - s[1])
    at = [kx, ky, l[0] - s[0] * kx, l[1] - s[1] * ky]
    value = lambda v: sum(score(small, large, tables, *v))
    best, steps = value(at), [0.1, 0.1, 2.0, 2.0]
    while steps[2] > 0.2:
        moved = False
        for i in range(4):
            for sign in (1, -1):
                v = list(at)
                v[i] += sign * steps[i]
                got = value(v)
                if got > best:
                    best, at, moved = got, v, True
        if not moved:
            steps = [x / 2 for x in steps]
    return at, score(small, large, tables, *at)


def compare_png(path, small, large, at):
    (w, h, px), (lw, lh, lpx), (kx, ky, ox, oy), z = small, large, at, 4
    out = bytearray()
    for y in range(h * z):
        for side in (0, 1):
            for x in range(w * z):
                if side == 0:
                    p = px[y // z * w + x // z]
                else:
                    lx, ly = int(ox + (x + 0.5) / z * kx), int(oy + (y + 0.5) / z * ky)
                    p = lpx[ly * lw + lx] if 0 <= lx < lw and 0 <= ly < lh else None
                out += bytes([60, 60, 60, 255]) if p is None else bytes([(p >> 11) * 255 // 31, (p >> 5 & 63) * 255 // 63, (p & 31) * 255 // 31, 255])
    png(path, 2 * w * z, h * z, out)


if __name__ == '__main__':
    out = sys.argv[1] if len(sys.argv) > 1 else None
    if out:
        os.makedirs(out, exist_ok=True)
    dat = open(game_folder('dat', 'common', 'sprite.dat'), 'rb').read()
    two = items = 0
    for name, frames in sets(dat):
        if len(frames) != 2:
            continue
        two += 1
        large, small = frames
        size = f'{large[0]}x{large[1]} {small[0]}x{small[1]}'
        if large[0] <= small[0]:
            print(f'{name}: {size}, no larger first frame')
            continue
        items += 30 <= small[0] <= 80 and 16 <= small[1] <= 48 and 2 * large[0] >= 3 * small[0] and large[1] >= small[1]
        at, (light, shape) = fit(small, large)
        print(f'{name}: {size}, scale {at[0]:.3f} {at[1]:.3f} at {at[2]:.1f} {at[3]:.1f}, brightness {light:.3f}, shape {shape:.3f}')
        if out:
            compare_png(os.path.join(out, os.path.basename(name.replace('\\', '/')) + '.png'), small, large, at)
    print(f'{two} sets of two frames, {items} of them items')

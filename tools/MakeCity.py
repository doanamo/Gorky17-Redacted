#!/usr/bin/env python3
"""Draws the town behind the page, an original drawing made from seeded random shapes (the same
seed gives the same town), as two pictures laid exactly over each other:

  assets/img/city.svg       what never moves, the three far rows of buildings, each darker and less
                            hazy than the one behind it
  assets/img/city-front.svg what never moves, the two nearer rows, apart so that the page can light a
                            fire between them and the far rows
  assets/img/city-live.svg  the few things that move, kept apart so that the browser repaints only
                            this small picture when they do: power and telephone lines swaying in
                            the wind, the lamps of the streets deep in the town, a few of them failing
                            now and then, lit windows, smouldering fires, red warning lights

The town is a provincial Eastern European one, deserted and stopped in time, not ablaze, on a cold
overcast night with the moon behind it: low and mid-rise prefab blocks of flats (stairwell boxes and
TV aerials on the roofs, balcony bands), pre-war tenements with mansard or pitched roofs, cornices
and arched windows, a church with an onion dome and a stopped clock, a factory with a sawtooth roof
and stacks, a water tower, an idle crane, power pylons and wooden telephone poles, street lamps
deeper in, an iron fence, bombed-out shells, cottages, sheds and rubble in front. The stone is the
game's olive and sepia, in three shades a row, streaked with damp, mistier with distance; the moon
picks out the roofs' edges and a few panes. The light that is left is amber: the street lamps and
the mist around them, a handful of windows, each flickering now and then, a few smouldering fires.
Now and then the lamps of one street sink one after another, as if something passed under them.
The motion stops for reduced motion.

Usage: python3 -I tools/MakeCity.py [seed]   (run from the site folder)"""
import math, random, sys

W, H = 2400, 700
SEED = int(sys.argv[1]) if len(sys.argv) > 1 else 17
rng = random.Random(SEED)
lamp_rng = random.Random(SEED + 3000)  # the lamps of the deeper streets, likewise
tone_rng = random.Random(SEED + 5000)  # each building's shade, its stains and its glinting panes
scene_rng = random.Random(SEED + 6000)  # the distant works, the trees, the poles' lean
far_rng = random.Random(SEED + 1000)  # the far row's small details, apart so they don't move the rest
front_rng = random.Random(SEED + 2000)  # the front row, likewise


def r(x, y, w, h):
    return f'M{x:.0f} {y:.0f}h{w:.0f}v{h:.0f}h{-w:.0f}z'


def poly(points):
    return 'M' + 'L'.join(f'{x:.0f} {y:.0f}' for x, y in points) + 'Z'


class Layer:
    def __init__(self):
        self.tones, self.tone = [[], [], []], 1   # the buildings in three shades of the row's colour
        self.dark, self.fire, self.rim = [], [], []
        self.glint, self.stain = [], []   # panes that catch the moon, streaks of damp under the roofs
        self.panes = []  # (x, y, path) of each dark window, for the few that flicker
        self.extents = []  # (x1, x2, top) of each front-row building, to tell what it hides

    @property
    def body(self):
        return self.tones[self.tone]

    def shade(self):
        """Picks the shade of the building drawn next."""
        self.tone = tone_rng.choice((0, 1, 1, 2))

    def stains(self, x, top, w, reach):
        """Streaks of damp running down from the roof's edge."""
        for _ in range(int(w // 34)):
            if tone_rng.random() < 0.7:
                self.stain.append(r(x + tone_rng.uniform(4, w - 8), top, tone_rng.choice((2, 3, 3, 5, 8)),
                                    tone_rng.uniform(0.15, 0.6) * reach))

    def windows(self, x, top, w, bottom, cell=(14, 20), size=(6, 9), fire_share=0.0, dark_share=0.4,
                arched=False, rand=None):
        rand = rand or rng
        cw, ch = cell

        def pane(wx, wy, ww, wh):
            if not arched:
                return r(wx, wy, ww, wh)
            a = ww / 2
            return f'M{wx:.0f} {wy + wh:.0f}v{-(wh - a):.0f}a{a:.1f} {a:.1f} 0 0 1 {ww:.0f} 0v{wh - a:.0f}z'
        for wy in range(int(top) + 14, int(bottom) - 12, ch):
            for wx in range(int(x) + 6, int(x + w) - size[0] - 4, cw):
                v = rand.random()
                if v < fire_share:
                    self.fire.append(pane(wx - 1, wy - 2, size[0] + 2, size[1] + 3))
                elif v < fire_share + dark_share:
                    self.dark.append(pane(wx, wy, *size))
                    self.panes.append((wx, wy, pane(wx, wy, *size)))
                    if tone_rng.random() < 0.07:
                        self.glint.append(pane(wx, wy, *size))

    def rim_line(self, x1, y, x2):
        self.rim.append(r(x1, y, x2 - x1, 2))


def aerial(L, x, top, rand=None):
    """A TV aerial: a mast with a few cross bars, as on every block's roof."""
    rand = rand or rng
    h = rand.randint(22, 40)
    L.body.append(r(x, top - h, 2, h))
    for k in range(rand.randint(2, 4)):
        bw = rand.randint(8, 16)
        L.body.append(r(x - bw / 2 + 1, top - h + 3 + k * 5, bw, 1.6))


def block_of_flats(L, x, w, h, fire=0.0, details=True):
    """A prefab panel block: wide, flat-roofed, a regular grid of windows and balcony bands."""
    top = H - h
    L.body.append(r(x, top, w, h))
    L.body.append(r(x - 2, top - 4, w + 4, 5))                          # roof parapet
    L.rim_line(x, top - 4, x + w)
    L.stains(x, top + 1, w, min(h, 160))
    if not details:
        far_block(L, x, w, top)
        return
    for sx in range(int(x) + 20, int(x + w) - 30, rng.randint(70, 110)):   # stairwell boxes
        if rng.random() < 0.6:
            L.body.append(r(sx, top - 16, 22, 13))
    for _ in range(rng.randint(1, 4)):
        aerial(L, x + rng.uniform(0.08, 0.92) * w, top - 4)
    for y in range(int(top) + 22, H - 10, 20):
        if rng.random() < 0.55:
            L.body.append(r(x - 2, y, w + 4, 2))
    L.windows(x, top, w, H, fire_share=fire)


def far_block(L, x, w, top):
    """The far row's blocks in less detail: a setback top floor or lift housings, aerials, panel
    seams and a fine grid of dark windows, so that they read as flats and not as plain slabs."""
    d = far_rng
    if d.random() < 0.35 and w > 120:
        inset = w * d.uniform(0.15, 0.3)
        L.body.append(r(x + inset, top - 14, w - 2 * inset, 12))
    else:
        for sx in range(int(x) + 14, int(x + w) - 24, d.randint(50, 80)):
            if d.random() < 0.6:
                L.body.append(r(sx, top - 12, 16, 10))
    for _ in range(d.randint(1, 3)):
        aerial(L, x + d.uniform(0.1, 0.9) * w, top - 4, rand=d)
    for sx in range(int(x) + d.randint(30, 50), int(x + w) - 20, d.randint(40, 70)):
        L.dark.append(r(sx, top + 6, 2, H - top - 6))                # stairwell and panel seams
    L.windows(x, top - 6, w, H, cell=(10, 14), size=(4, 6), dark_share=0.5, rand=d)


def tenement(L, x, w, h, fire=0.0):
    """A pre-war tenement: a mansard or pitched roof, chimneys, cornice and arched windows."""
    top = H - h
    if rng.random() < 0.5:
        L.body.append(poly([(x, H), (x, top), (x + 8, top - 24), (x + w - 8, top - 24), (x + w, top), (x + w, H)]))
        for dx in range(int(x) + 14, int(x + w) - 14, 22):
            L.body.append(r(dx, top - 32, 8, 12))
    else:
        peak = top - rng.randint(16, 30)
        L.body.append(poly([(x, H), (x, top), (x + w / 2, peak), (x + w, top), (x + w, H)]))
    for cx in (x + w * 0.22, x + w * 0.72):
        if rng.random() < 0.7:
            L.body.append(r(cx, top - 30, 7, 30))
    if rng.random() < 0.4:
        aerial(L, x + rng.uniform(0.3, 0.7) * w, top - 18)
    L.body.append(r(x - 3, top - 2, w + 6, 5))                          # cornice
    L.body.append(r(x - 2, top + (H - top) * 0.35, w + 4, 3))           # string course
    L.rim_line(x, top - 2, x + w)
    L.stains(x, top + 3, w, min(h, 120))
    L.windows(x, top, w, H, cell=(16, 24), size=(7, 12), fire_share=fire, arched=True)


def front_row(L, x0, x1):
    """The nearest row, what is left of a street: a broken-down mix of bombed-out shells, low
    cottages, sheds and lone walls, with open gaps between them, from a random stream of its own so
    that its shapes don't move the rest of the town."""
    d = front_rng
    x = x0
    while x < x1:
        kind = d.choices(('shell', 'house', 'shed', 'wall'), (0.4, 0.3, 0.18, 0.12))[0]
        L.shade()
        if kind == 'shell':                   # a block with one side standing and the rest fallen in steps
            w, h = d.randint(70, 150), d.randint(70, 125)
            top, steps = H - h, d.randint(3, 5)
            stand = d.uniform(0.25, 0.5)
            edge = [(x, top)]
            cut = top
            for i in range(steps):
                sx = x + w * (stand + (1 - stand) * i / steps)
                cut = min(H - 18, cut + d.randint(8, int(h * 0.3)))
                edge += [(sx, edge[-1][1]), (sx + d.uniform(2, 8), cut)]
            edge += [(x + w, cut)]
            if d.random() < 0.5:              # the shape fell the other way
                edge = [(2 * x + w - ex, ey) for ex, ey in reversed(edge)]
            L.body.append(poly([(x, H)] + edge + [(x + w, H)]))
            for k in range(d.randint(1, 3)):  # floor beams sticking out of the break
                by = top + 16 + k * 22
                if by < cut - 4:
                    bx = x + w * stand if edge[0][1] == top else x + w * (1 - stand)
                    L.body.append(r(bx - 14, by, 28, 2))
            L.windows(x, cut - 4, w, H, cell=(14, 20), size=(6, 9), dark_share=0.6, rand=d)
            L.windows(x + (0 if edge[0][1] == top else w * (1 - stand)), top, w * stand, cut + 10,
                      cell=(14, 20), size=(6, 9), dark_share=0.6, rand=d)
            L.extents.append((x, x + w, top))
        elif kind == 'house':                 # a low cottage, its roof sometimes caved in
            w, h = d.randint(50, 90), d.randint(34, 56)
            top, peak = H - h, H - h - d.randint(16, 28)
            if d.random() < 0.35:
                gap = x + w * d.uniform(0.35, 0.6)
                roof = [(x, top), (gap - 10, top - (top - peak) * 0.8), (gap, top + 6), (gap + 12, top - 4), (x + w, top)]
            else:
                roof = [(x, top), (x + w / 2, peak), (x + w, top)]
            L.body.append(poly([(x - 3, H), (x - 3, top)] + roof + [(x + w + 3, top), (x + w + 3, H)]))
            if d.random() < 0.7:
                L.body.append(r(x + w * d.choice((0.25, 0.7)), peak + 2, 6, 14))
            for wx in (x + w * 0.22, x + w * 0.62):
                L.dark.append(r(wx, top + h * 0.3, 8, 10))
            L.extents.append((x, x + w, peak))
        elif kind == 'shed':                  # a garage or shed with a lean-to roof
            w, h = d.randint(50, 100), d.randint(22, 36)
            lean = d.randint(4, 10)
            L.body.append(poly([(x, H), (x, H - h), (x + w, H - h - lean), (x + w, H)]))
            L.extents.append((x, x + w, H - h - lean))
        else:                                 # a lone wall left standing, with empty window holes
            w, h = d.randint(26, 46), d.randint(80, 135)
            top = H - h
            L.body.append(poly([(x, H), (x, top + d.randint(0, 10)), (x + w * 0.4, top), (x + w * 0.7, top + d.randint(12, 30)),
                                (x + w, top + d.randint(30, 60)), (x + w, H)]))
            for wy in range(top + 30, H - 30, 24):
                L.dark.append(r(x + w / 2 - 4, wy, 8, 12))
            L.extents.append((x, x + w, top))
        x += w + d.choice((d.randint(0, 12), d.randint(0, 12), d.randint(20, 60), d.randint(60, 160)))
    L.tone = 1


def church(L, x, scale=1.0):
    s = scale
    nave_w, nave_h = 120 * s, 120 * s
    L.body.append(r(x, H - nave_h, nave_w, nave_h))
    L.body.append(poly([(x - 4, H - nave_h), (x + nave_w / 2, H - nave_h - 36 * s), (x + nave_w + 4, H - nave_h)]))
    tx, tw, th = x + nave_w - 10 * s, 44 * s, 200 * s                   # bell tower, onion dome, cross
    L.body.append(r(tx, H - th, tw, th))
    cx, top = tx + tw / 2, H - th
    L.body.append(f'M{tx - 2:.0f} {top:.0f}C{tx - 8:.0f} {top - 28 * s:.0f} {cx - 4:.0f} {top - 40 * s:.0f} {cx:.0f} {top - 60 * s:.0f}'
                  f'C{cx + 4:.0f} {top - 40 * s:.0f} {tx + tw + 8:.0f} {top - 28 * s:.0f} {tx + tw + 2:.0f} {top:.0f}Z')
    L.body.append(r(cx - 1, top - 84 * s, 3, 26 * s) + r(cx - 8 * s, top - 77 * s, 17 * s, 3))
    L.dark.append(r(tx + 12 * s, H - th + 68 * s, tw - 24 * s, 24 * s))
    L.clock = (cx, H - th + 34 * s, 13 * s)   # a clock on the tower, stopped
    L.extents += [(x - 4, x + nave_w + 4, H - nave_h - 36 * s), (tx - 8, tx + tw + 8, top - 84 * s)]


def factory(L, x, w):
    top = H - 120
    L.body.append(r(x, top, w, 120))
    teeth = int(w // 40)
    for i in range(teeth):
        sx = x + i * w / teeth
        L.body.append(poly([(sx, top), (sx, top - 24), (sx + w / teeth, top)]))
    for cx, ch in ((x + w * 0.2, 280), (x + w * 0.45, 330), (x + w * 0.75, 260)):
        L.body.append(poly([(cx - 12, H), (cx - 8, H - ch), (cx + 8, H - ch), (cx + 12, H)]))
        L.body.append(r(cx - 10, H - ch + 20, 20, 4) + r(cx - 10, H - ch + 60, 20, 4))
    L.windows(x, top + 10, w, H - 30, cell=(22, 26), size=(14, 10), fire_share=0.006, dark_share=0.45)
    beacons.append((x + w * 0.45, H - 330 - 4, 1.0))
    L.extents.append((x, x + w, top - 24))


def water_tower(L, x):
    L.body.append(poly([(x, H), (x + 10, H - 190), (x + 30, H - 190), (x + 40, H)]))
    L.body.append(f'M{x - 18} {H - 190}h76l-8 -42h-60z')
    L.body.append(r(x - 22, H - 238, 84, 8))
    L.extents.append((x - 22, x + 62, H - 238))


def crane(L, x, h, flip=False):
    """An idle tower crane: a lattice mast, a long jib and a counterweight."""
    top = H - h
    d = -1 if flip else 1
    L.body.append(r(x, top, 10, h))
    for y in range(int(top) + 12, H, 22):
        L.body.append(r(x - 1, y, 12, 2))
    jib_from, jib_len = x + 5 - d * 110, 330
    L.body.append(r(min(jib_from, jib_from + d * jib_len), top + 6, jib_len, 7))
    L.body.append(poly([(x - 2, top + 6), (x + 5, top - 38), (x + 12, top + 6)]))
    L.body.append(r(x + 5 - d * 105 - 17, top + 13, 34, 32))           # counterweight
    hook = x + 5 + d * 190
    L.body.append(r(hook, top + 13, 2, rng.randint(80, 160)))
    beacons.append((x + 5, top - 41, 0.8))
    return top


def pylon(L, x, h):
    """A lattice power pylon; returns the heights of its two cross-arms and their reach."""
    top = H - h
    L.body.append(poly([(x - 24, H), (x - 3, top), (x + 3, top), (x + 24, H), (x + 18, H), (x, top + 30), (x - 18, H)]))
    for y in range(int(top) + 50, H - 20, 40):
        L.body.append(r(x - 2 - (y - top) * 0.07, y, 4 + (y - top) * 0.14, 2))
    arms = [(top + 18, 34), (top + 52, 26)]
    for y, reach in arms:
        L.body.append(r(x - reach, y, reach * 2, 4))
    return [(y + 4, reach) for y, reach in arms]


def telephone_pole(L, x, h, lean=0.0):
    """A wooden pole with two cross-arms, leaning by an angle (radians, to the right if positive);
    returns the four points its wires hang from."""
    top = H - h

    def turned(points):
        c, k = math.cos(lean), math.sin(lean)
        return [(x + 2.5 + (px - x - 2.5) * c - (py - H) * k, H + (px - x - 2.5) * k + (py - H) * c) for px, py in points]

    def box(bx, by, bw, bh):
        return poly(turned([(bx, by), (bx + bw, by), (bx + bw, by + bh), (bx, by + bh)]))
    L.body.append(box(x, top, 5, h) + box(x - 12, top + 6, 29, 3) + box(x - 8, top + 16, 21, 3))
    return turned([(x - 10, top + 9), (x + 12, top + 9), (x - 10, top + 19), (x + 12, top + 19)])


def cooling_tower(x, w, h):
    """A cooling tower's outline: wide at the foot, a waist high up, flaring a little at the rim."""
    top, waist = H - h, w * 0.2
    return (f'M{x:.0f} {H}Q{x + waist * 1.5:.0f} {H - h * 0.62:.0f} {x + waist:.0f} {top:.0f}h{w - 2 * waist:.0f}'
            f'Q{x + w - waist * 1.5:.0f} {H - h * 0.62:.0f} {x + w:.0f} {H}Z')


def bare_tree(out, x, h, rand):
    """A dead tree: a trunk forking into ever thinner bare branches, as line segments by thickness."""
    def branch(bx, by, angle, length, depth):
        ex, ey = bx + math.sin(angle) * length, by - math.cos(angle) * length
        mx, my = (bx + ex) / 2 + rand.uniform(-.12, .12) * length, (by + ey) / 2
        out[depth].append(f'M{bx:.1f} {by:.1f}Q{mx:.1f} {my:.1f} {ex:.1f} {ey:.1f}')
        if depth < 4:
            for _ in range(rand.choice((2, 2, 3))):
                branch(ex, ey, angle + rand.uniform(-.75, .75) + rand.uniform(-.1, .1) * depth, length * rand.uniform(.55, .78), depth + 1)
            if depth and rand.random() < 0.5:   # a twig off the middle
                branch(mx, my, angle + rand.choice((-1, 1)) * rand.uniform(.5, 1), length * .45, min(4, depth + 2))
    branch(x, H, rand.uniform(-.12, .12), h * rand.uniform(.3, .4), 0)


def street_lamp(L, x, h, s=1.0):
    """A concrete street lamp with a curved arm, s times the size of one in the front street;
    returns where its head hangs."""
    top = H - h
    L.body.append(r(x, top, 5 * s, h) + r(x - 3 * s, H - 10 * s, 11 * s, 10 * s))
    L.body.append(f'M{x + 5 * s:.1f} {top + 4 * s:.1f}q{16 * s:.1f} {-14 * s:.1f} {34 * s:.1f} {-4 * s:.1f}'
                  f'l0 {4 * s:.1f}q{-18 * s:.1f} {-9 * s:.1f} {-34 * s:.1f} {4 * s:.1f}z')
    head = (x + 38 * s, top + 6 * s)
    L.body.append(f'M{head[0] - 10 * s:.1f} {head[1]:.1f}h{20 * s:.1f}l{-4 * s:.1f} {6 * s:.1f}h{-12 * s:.1f}z')
    return head


def skyline(L, x0, x1, gap, minw, maxw, minh, maxh, tenements=0.0, fire=0.0, details=True):
    x = x0
    while x < x1:
        w = rng.randint(minw, maxw)
        h = rng.randint(minh, maxh)
        L.shade()
        if rng.random() < tenements:
            w = min(w, 120)
            tenement(L, x, w, h * 0.8, fire=fire)
            L.extents.append((x, x + w, H - h * 0.8 - 24))   # roofs, give or take a chimney
        else:
            block_of_flats(L, x, w, h, fire=fire, details=details)
            L.extents.append((x, x + w, H - h - 5))         # parapet; aerials and stair boxes are thin
        x += w + rng.randint(0, gap)
    L.tone = 1


beacons = []   # (x, y, size) of the red warning lights still burning on the tallest things
layers = [Layer() for _ in range(5)]
far2, far, mid, near, front = layers

skyline(far2, -40, W, 20, 120, 260, 190, 300, tenements=0.25, details=False)
crane(far2, 1820, 320, flip=True)
skyline(far, -30, W, 14, 100, 240, 160, 270, tenements=0.3)
rng.randint(80, 160)   # stands for the left crane that was taken out, so the rest keeps its layout
factory(far, 900, 340)
skyline(mid, -20, W, 16, 60, 200, 120, 220, tenements=0.55, fire=0.003)
church(mid, 1260, 1.0)
water_tower(mid, 430)
skyline(near, -10, W, 10, 40, 140, 70, 160, tenements=0.65, fire=0.006)
front_row(front, -10, W)
# More tall blocks in the far row on the left, where it was low and the sky stood empty (added last,
# so that the rest keeps its layout).
for bx, bw, bh in ((-70, 150, 285), (60, 215, 330), (262, 150, 268), (392, 120, 300)):
    far2.shade()
    block_of_flats(far2, bx, bw, bh, details=False)
far2.tone = 1

# Power line across the middle distance: pylons with spans of four conductors.
wires = []   # (x1, x2, y, sag): a wire hung between two points at the same height


def span(x1, x2, y, sag):
    wires.append((x1, x2, y, sag, y))


pylon_x = [-120, 560, 1180, 1820, 2520]
arms = [pylon(mid, px, 250) for px in pylon_x]
for a in range(len(pylon_x) - 1):
    for (y, reach) in arms[a]:
        for side in (-1, 1):
            span(pylon_x[a] + side * (reach - 2), pylon_x[a + 1] + side * (reach - 2), y, rng.randint(38, 52))

# Telephone poles and street lamps along the street in front, and rubble at its foot.
rubble = []
x = -10
while x < W:
    w = rng.randint(30, 90)
    rubble.append(poly([(x, H), (x + w * 0.3, H - rng.randint(6, 26)), (x + w * 0.6, H - rng.randint(4, 18)), (x + w, H)]))
    x += w - 10
street = Layer()
pole_x = list(range(-60, W + 260, 260))
# The poles lean a little, each its own way, and two of them badly. Between two poles half the lines
# have snapped and hang down.
leans = [scene_rng.uniform(-.03, .03) for _ in pole_x]
leans[2], leans[7] = -.11, .08
pole_points = [telephone_pole(street, px, 150, lean) for px, lean in zip(pole_x, leans)]
SNAPPED = 5
dangling = []   # (x, y, side) of a snapped line's end on its pole, side 1 if it hung to the right
for a in range(len(pole_x) - 1):
    for k, ((x1, y1), (x2, y2)) in enumerate(zip(pole_points[a], pole_points[a + 1])):
        sag = rng.randint(14, 24)
        if a == SNAPPED and k in (1, 2):
            dangling += [(x1, y1, 1), (x2, y2, -1)]
        else:
            wires.append((x1, x2, y1, sag, y2))
for lx in range(170, W, 360):
    rng.randint(-30, 30)   # stands for the front street's lamps, taken out, so the rest keeps its layout
lamps = []   # (head x, head y, size, where its light ends)


def nearer_top(i, x1, x2):
    """The highest roof of the layers in front of layer i between x1 and x2, or the ground."""
    return min([top for L in layers[i + 1:] for a, b, top in L.extents if a < x2 and b > x1], default=H)


# The lamps stand only in the streets deeper in the town, smaller with distance but tall, set up only
# where the rows in front leave their heads in sight; their light ends at the roofs in front of them,
# so that lit streets seem to run between the blocks.
PLUME_X, PLUME_UP = 1000, 80   # behind the nearer houses, left of the middle so a phone shows it too (.backdrop-fire in site.css)
for i, s, h, gap in ((2, .55, 140, 140), (1, .42, 165, 130)):
    last = -1e9
    for x in range(0, W, 4):
        hx, hy = x + 38 * s, H - h + 6 * s
        if x - last < gap or nearer_top(i, x - 4, hx + 14 * s) < hy + 10 or abs(hx - PLUME_X) < 90:   # not in the fire
            continue
        street_lamp(layers[i], x, h, s)
        lamps.append((hx, hy, s, nearer_top(i, hx - 6 * s, hx + 6 * s), i))   # the roof right under its head
        last = x + lamp_rng.uniform(0, 50)   # irregular spacing
fence = r(0, H - 46, W, 3) + r(0, H - 18, W, 3) + ''.join(r(fx, H - 52, 2, 52) for fx in range(0, W, 12)) \
    + ''.join(r(fx - 3, H - 58, 8, 8) for fx in range(0, W, 120))

# Smouldering fires at the foot of a few buildings, one in each stretch of the width so that no two
# glows fall together, from a random stream of their own.
for _ in range(3):   # stands for the draws of the fires as they were, so the rest keeps its layout
    rng.uniform(0, 1), rng.uniform(0, 1), rng.randint(0, 1), rng.randint(0, 1)
blaze_rng = random.Random(SEED + 4000)
blazes = [(W * (k + blaze_rng.uniform(0.2, 0.8)) / 5, H - blaze_rng.uniform(50, 140), blaze_rng.randint(60, 130),
           blaze_rng.randint(32, 64), blaze_rng.uniform(7, 14)) for k in range(5)]
del blazes[int(PLUME_X * 5 // W)]   # in its stretch burns the page's own fire, under the column of smoke

# Far off in the mist, the works the town was built for: dead cooling towers, tall stacks and a guyed
# radio mast, its warning lights still on.
distant = [cooling_tower(455, 215, 372), cooling_tower(-160, 200, 350), cooling_tower(1010, 150, 250)]
for cx, ch in ((640, 400), (705, 345), (1560, 370)):
    distant.append(poly([(cx - 9, H), (cx - 5, H - ch), (cx + 5, H - ch), (cx + 9, H)]))
MAST = (2085, 440)
distant.append(poly([(MAST[0] - 4, H), (MAST[0] - 1.5, H - MAST[1]), (MAST[0] + 1.5, H - MAST[1]), (MAST[0] + 4, H)]))
guys = ''.join(f'M{MAST[0]} {H - MAST[1] * k:.0f}L{MAST[0] + side * MAST[1] * k * .42:.0f} {H}' for k in (.95, .62) for side in (-1, 1))
beacons += [(MAST[0], H - MAST[1] - 3, .7), (MAST[0], H - MAST[1] * .62, .55)]

# Dead trees: a few among the houses of the nearer row, more along the street in front.
near_trees, front_trees = [[] for _ in range(5)], [[] for _ in range(5)]
for _ in range(7):
    x = scene_rng.uniform(0, W)
    if not 1200 < x < 1460:   # not in front of the church's clock
        bare_tree(near_trees, x, scene_rng.uniform(120, 190), scene_rng)
x = scene_rng.uniform(40, 200)
while x < W:
    bare_tree(front_trees, x, scene_rng.uniform(80, 150), scene_rng)
    x += scene_rng.choice((scene_rng.uniform(40, 90), scene_rng.uniform(180, 420)))


def tree_paths(trees, colour):
    return ''.join(f'<path stroke-width="{width}" d="{"".join(d)}"/>' for width, d in zip((5, 3.2, 2, 1.3, .9), trees) if d) \
        .join((f'<g fill="none" stroke="{colour}" stroke-linecap="round">', '</g>'))


fills = [  # each row's stone (top, bottom), its dark windows and the mist over it: the game's olive and sepia
    ('#2b2f27', '#454538', '#171812', .3),   # stone under a cold night, paler and mistier with distance
    ('#21241d', '#3a382b', '#111210', .26),
    ('#171914', '#2c2a20', '#0b0c09', .2),
    ('#0d0f0c', '#1a1812', '#060706', .1),
    ('#060707', '#0a0a08', '#000', 0),
]
MIST, MOONLIT, SODIUM = '#8d9684', '#b9c4b4', '#f0b060'


def mix(colour, to, k):
    """The colour moved the share k of the way to another."""
    a, b = (tuple(int(c[n:n + 2], 16) for n in (1, 3, 5)) for c in (colour, to))
    return '#' + ''.join(f'{round(x + (y - x) * k):02x}' for x, y in zip(a, b))


def shades(colour):
    return mix(colour, '#6c6a55', .16), colour, mix(colour, '#000000', .22)


def smooth(k, n=10):
    """Stops along a smoothstep curve, which starts and ends flat: a straight ramp leaves a visible
    line where it begins. k(t) gives a stop's attributes for the eased value t."""
    return ''.join(f'<stop offset="{t:.2f}" {k(t * t * (3 - 2 * t))}/>' for t in (j / n for j in range(n + 1)))


def gradient(name, top, bottom):
    return (f'<linearGradient id="{name}" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="{top}"/>'
            f'<stop offset="1" stop-color="{bottom}"/></linearGradient>')


head = f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {W} {H}" preserveAspectRatio="xMidYMax slice">\n'

# The still picture. Each row: its buildings in three shades, the moon's light along the roofs, damp
# streaks, dark windows and a few panes that catch the moon, then the mist that thickens downwards
# over it, lit amber around the lamps of its street.
parts = [f'<path fill="#252d29" opacity=".5" d="{"".join(distant)}"/>'
         f'<path fill="none" stroke="#252d29" stroke-width="1" opacity=".4" d="{guys}"/>']
for i, (L, (top, bottom, dark, haze)) in enumerate(zip(layers, fills)):
    if i == 3:
        behind = len(parts)   # the nearer rows from here on go to a picture of their own
    for t in range(3):
        if L.tones[t]:
            parts.append(f'<path fill="url(#g{i}{t})" d="{"".join(L.tones[t])}"/>')
    if L.stain:
        parts.append(f'<path fill="#000" opacity=".13" d="{"".join(L.stain)}"/>')
    if L.rim and i < 4:
        parts.append(f'<path fill="{MOONLIT}" opacity="{(.2, .2, .17, .1)[i]}" d="{"".join(L.rim)}"/>')
    if L.dark:
        parts.append(f'<path fill="{dark}" opacity=".6" d="{"".join(L.dark)}"/>')
    if L.glint and i < 4:
        parts.append(f'<path fill="{MOONLIT}" opacity="{(.1, .13, .16, .16)[i]}" d="{"".join(L.glint)}"/>')
    if hasattr(L, 'clock'):
        cx, cy, cr = L.clock
        parts.append(f'<circle cx="{cx:.1f}" cy="{cy:.1f}" r="{cr:.1f}" fill="#8f8a6c" opacity=".34"/>'
                     f'<path stroke="#0c0d0a" stroke-width="1.6" fill="none" d="M{cx:.1f} {cy:.1f}l{-cr * .3:.1f} {-cr * .5:.1f}'
                     f'M{cx:.1f} {cy:.1f}l{cr * .68:.1f} {cr * .3:.1f}"/>')
    if i == 3:
        parts.append(tree_paths(near_trees, '#0b0d0a'))
    if haze:
        parts.append(f'<rect y="{H * 0.48:.0f}" width="{W}" height="{H * 0.52:.0f}" fill="url(#haze)" opacity="{haze}"/>')
    pools = ''.join(f'<ellipse cx="{hx:.0f}" cy="{hy + 46 * s:.0f}" rx="{150 * s:.0f}" ry="{120 * s:.0f}"/>'
                    for hx, hy, s, floor, row in lamps if row == i)
    if pools:
        parts.append(f'<g fill="url(#pool)" opacity="{.5 if i == 2 else .38}">{pools}</g>')
    if i == 3:
        parts.append(f'<path fill="#050605" d="{"".join(street.body)}{fence}"/>')
parts.append(tree_paths(front_trees, '#040504'))
parts.append(f'<path fill="#040404" d="{"".join(rubble)}"/>')
still_defs = ('<defs>\n  ' + ''.join(gradient(f'g{i}{t}', a, b) for i, (top, bottom, _, _) in enumerate(fills)
                                    for t, (a, b) in enumerate(zip(shades(top), shades(bottom))))
              + '\n  <linearGradient id="haze" x1="0" y1="0" x2="0" y2="1">'
              + smooth(lambda t: f'stop-color="{MIST}" stop-opacity="{t:.3f}"') + '</linearGradient>'
              + '\n  <radialGradient id="pool">' + smooth(lambda t: f'stop-color="{SODIUM}" stop-opacity="{.5 * (1 - t):.3f}"')
              + '</radialGradient>\n</defs>\n')
still = (head + '<!-- Made by tools/MakeCity.py: an original drawing of a deserted town (the still part, far rows). -->\n'
         + still_defs + '\n'.join(parts[:behind]) + '\n</svg>\n')
still_front = (head + '<!-- Made by tools/MakeCity.py: the still part of the town, nearer rows, laid over city.svg. -->\n'
               + still_defs + '\n'.join(parts[behind:]) + '\n</svg>\n')


def in_smoke(x):
    """Whether a window at x would shine through the page's column of smoke, which leans left."""
    return PLUME_X - 330 < x < PLUME_X + 60


def clear(i, x, y):
    """Whether a window of layer i at (x, y) stands above every building of the layers in front."""
    return all(y + 12 < top for L in layers[i + 1:] for x1, x2, top in L.extents if x1 - 10 < x < x2 + 10)


# The smooth motions change at most 30 times a second, which is plenty for things this slow and
# spares weak devices half or more of the redraws of this picture: their easing is written out as
# keyframes at even steps (SEGMENTS of them), and each element steps through every one of those in
# --n jumps, which it sets from its own duration.
SEGMENTS = 20


def eased_keyframes(name, value):
    """Keyframes for value(e), e running from 0 to 1 along an ease-in-out curve."""
    return (f'  @keyframes {name} {{ ' + ' '.join(f'{100 * j / SEGMENTS:g}% {{ {value((1 - math.cos(math.pi * j / SEGMENTS)) / 2)} }}'
                                                   for j in range(SEGMENTS + 1)) + ' }\n')


def steps(dur):
    """The style that has an element of this duration step at 30 frames a second."""
    return f'--n:{max(1, round(dur * 30 / SEGMENTS))}'


# The moving picture: each wire sways by stretching its sag a little (scaleY from its hanging line),
# the lamps and windows burn and sometimes fail, a light walks along one floor, the fires pulse.
live = []
for x1, x2, y, sag, y2 in wires:
    mx = (x1 + x2) / 2
    dur = rng.uniform(3, 5.5)
    live.append(f'<path class="wire" style="animation-duration:{dur:.1f}s;animation-delay:-{rng.uniform(0, dur):.1f}s;{steps(dur)}" '
                f'd="M{x1:.1f} {y:.1f}Q{mx:.0f} {(y + y2) / 2 + sag * 2:.0f} {x2:.1f} {y2:.1f}"/>')
# The snapped lines hang from their poles and stir a little.
for x, y, side in dangling:
    reach = H - 14 - scene_rng.uniform(0, 30) - y
    dur = scene_rng.uniform(5, 8)
    live.append(f'<path class="wire dangle{" l" if side < 0 else ""}" style="animation-duration:{dur:.1f}s;{steps(dur)}" '
                f'd="M{x:.1f} {y:.1f}q{side * 3:.0f} {reach * .5:.0f} {side * 16:.0f} {reach:.0f}"/>')
# Every lamp is lit, its light falling to the ground or to the roofs in front. Most burn steadily;
# one in three fails now and then, each on a long cycle of its own: a short stutter, or going out for
# a while and coming back with a few blinks. And every minute and a half something crosses the town
# along the nearer of the lit streets: its lamps sink one after another, left to right, and recover.
PASS, CROSSING = 96, 17   # seconds between two crossings, and for one to cross the picture
for k, (hx, hy, s, floor, row) in enumerate(lamps):
    kind = lamp_rng.choices(('', ' stutter', ' dying'), (0.66, 0.2, 0.14))[0]
    dur = lamp_rng.uniform(25, 70)
    timing = f' style="animation-duration:{dur:.1f}s;animation-delay:-{lamp_rng.uniform(0, dur):.1f}s"' if kind else ''
    spread = 8 * s + 0.4 * (floor - hy)   # the cone widens as it falls, until the roof in front cuts it
    lamp = (f'<g class="lamp{kind}"{timing}>'
            f'<path fill="url(#cone)" d="M{hx - 8 * s:.1f} {hy + 5 * s:.1f}L{hx - spread:.1f} {floor:.0f}H{hx + spread:.1f}'
            f'L{hx + 8 * s:.1f} {hy + 5 * s:.1f}Z"/>'
            f'<ellipse cx="{hx:.1f}" cy="{hy + 5 * s:.1f}" rx="{26 * s:.1f}" ry="{13 * s:.1f}" fill="url(#halo)"/>'
            f'<ellipse cx="{hx:.1f}" cy="{hy + 5 * s:.1f}" rx="{8 * s:.1f}" ry="{2.6 * s:.1f}" fill="#f6cf8c"/></g>')
    if row == 2:
        lamp = f'<g class="pass" style="animation-delay:{PASS * .5 + CROSSING * hx / W:.2f}s">{lamp}</g>'
    live.append(lamp)
# A few lit windows in every row where no building in front hides them, dimmer with distance: most
# keep a steady light that stutters or dies only now and then on a long cycle of its own, a few
# flicker every few seconds. Mostly warm lamps, some cold tubes.
for i, count, dim in ((0, 3, .5), (1, 4, .65), (2, 5, .85), (3, 5, 1)):
    lit = []
    for k, (wx, wy, d) in enumerate(rng.sample([p for p in layers[i].panes if clear(i, p[0], p[1])], count)):
        busy = k % 4 == 3
        dur = rng.uniform(4, 8) if busy else rng.uniform(20, 45)
        kind = ' busy' if busy else (' r' if rng.random() < 0.3 else '')
        delay = rng.uniform(0, dur)
        if not in_smoke(wx):   # after the draws, so that the other windows keep their places and pace
            lit.append(f'<path class="room{kind}" style="animation-duration:{dur:.1f}s;'
                       f'animation-delay:-{delay:.1f}s" d="{d}"/>')
    live.append(f'<g opacity="{dim}">' + ''.join(lit) + '</g>')
# Someone is still about: once a minute a light moves along one floor of a block, window by window,
# and then the floor is dark again.
rows = {}
for i in (2, 3):
    for wx, wy, path in layers[i].panes:
        if clear(i, wx, wy):
            rows.setdefault((i, wy), []).append((wx, path))
runs = []
for (i, wy), panes in rows.items():
    panes.sort()
    run = [panes[0]]
    for p in panes[1:]:
        run = run + [p] if p[0] - run[-1][0] <= 16 else [p]
        if len(run) >= 4:
            runs.append((i, run[-4:]))
i, run = lamp_rng.choice([r for r in runs if not in_smoke(r[1][0][0])] or runs)
live.append(f'<g opacity="{.85 if i == 2 else 1}">' + ''.join(
    f'<path class="walk" style="animation-delay:{k * 3.2:.1f}s" d="{path}"/>' for k, (_, path) in enumerate(run)) + '</g>')
fires = [f'<path class="fire{" b" if i % 2 else ""}" d="{"".join(L.fire)}"/>' for i, L in enumerate(layers) if L.fire]
glows = ''.join(f'<ellipse style="animation-duration:{dur:.1f}s;animation-delay:-{blaze_rng.uniform(0, dur):.1f}s;{steps(dur)}" '
                f'cx="{x:.0f}" cy="{y:.0f}" rx="{rx * .8:.0f}" ry="{ry * .8:.0f}"/>' for x, y, rx, ry, dur in blazes)
# The warning lights on the tallest things still come on and go out, slowly, each at its own pace.
lights = ''.join(f'<g class="beacon" style="animation-duration:{3.4 + k * .9:.1f}s;animation-delay:-{k * 1.3:.1f}s;{steps(3.4 + k * .9)}">'
                 f'<circle cx="{x:.1f}" cy="{y:.1f}" r="{20 * s:.1f}" fill="url(#warn)"/>'
                 f'<circle cx="{x:.1f}" cy="{y:.1f}" r="{2.6 * s:.1f}" fill="#ff5a3c"/></g>' for k, (x, y, s) in enumerate(beacons))
moving = (head + '<!-- Made by tools/MakeCity.py: the moving part of the town, laid over city.svg. -->\n'
          '<defs>\n'
          '  <radialGradient id="blaze">' + smooth(lambda t: f'stop-color="{mix("#e8843c", "#a83a22", t)}" stop-opacity="{.5 * (1 - t):.3f}"')
          + '</radialGradient>\n'
          '  <linearGradient id="cone" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#ffd890" stop-opacity=".6"/>'
          '<stop offset=".6" stop-color="#ffd890" stop-opacity=".25"/><stop offset="1" stop-color="#ffd890" stop-opacity=".08"/></linearGradient>\n'
          '  <radialGradient id="halo">' + smooth(lambda t: f'stop-color="#ffd890" stop-opacity="{.55 * (1 - t):.3f}"') + '</radialGradient>\n'
          '  <radialGradient id="warn">' + smooth(lambda t: f'stop-color="#e03a24" stop-opacity="{.5 * (1 - t):.3f}"') + '</radialGradient>\n'
          '</defs>\n<style>\n'
          '  .wire { fill: none; stroke: #090a08; stroke-width: 1.6; transform-box: fill-box; transform-origin: 50% 0;\n'
          '          animation: sway 7s infinite alternate steps(var(--n, 10)); }\n'
          + eased_keyframes('sway', lambda e: f'transform: scaleY({.7 + .6 * e:.3f});') +
          '  .dangle { transform-origin: 0 0; animation-name: stir; }\n'
          '  .dangle.l { transform-origin: 100% 0; }\n'
          + eased_keyframes('stir', lambda e: f'transform: rotate({-1.6 + 3.2 * e:.2f}deg);') +
          '  .lamp { opacity: .55; }\n'
          '  .lamp.stutter { animation: stutter 40s steps(1) infinite; }\n'
          '  .lamp.dying { animation: dying 40s steps(1) infinite; }\n'
          '  @keyframes stutter { 0% { opacity: .55; } 80% { opacity: .2; } 80.4% { opacity: .55; } 81% { opacity: .1; } 81.3% { opacity: .55; } }\n'
          '  @keyframes dying { 0% { opacity: .55; } 55% { opacity: 0; } 72% { opacity: .3; } 72.3% { opacity: 0; } 73.5% { opacity: .4; }\n'
          '                     73.8% { opacity: 0; } 75% { opacity: .55; } }\n'
          f'  .pass {{ animation: pass {PASS}s linear infinite; }}\n'
          '  @keyframes pass { 0% { opacity: 1; } .5% { opacity: .12; } 2% { opacity: .12; } 2.2% { opacity: .5; } 2.4% { opacity: .2; }\n'
          '                    3.4% { opacity: 1; } }\n'
          '  .room { fill: #e8a852; opacity: .5; animation: room 24s steps(1) infinite; }\n'
          '  .room.r { fill: #c9d0a8; opacity: .4; animation-name: tube; }\n'
          '  .room.busy { animation-name: busy; }\n'
          '  @keyframes busy { 0% { opacity: .5; } 30% { opacity: .1; } 33% { opacity: .5; } 36% { opacity: .15; } 38% { opacity: .5; }\n'
          '                    70% { opacity: 0; } 76% { opacity: .5; } 78% { opacity: .2; } 80% { opacity: .5; } }\n'
          '  @keyframes room { 0% { opacity: .5; } 61% { opacity: .2; } 61.6% { opacity: .5; } 62.4% { opacity: .1; } 63% { opacity: .5; }\n'
          '                    84% { opacity: 0; } 93% { opacity: .15; } 93.5% { opacity: .5; } }\n'
          '  @keyframes tube { 0% { opacity: .4; } 40% { opacity: 0; } 40.5% { opacity: .4; } 41% { opacity: 0; } 42.5% { opacity: .4; }\n'
          '                    78% { opacity: 0; } 79% { opacity: .3; } 79.4% { opacity: 0; } 80.5% { opacity: .4; } }\n'
          '  .walk { fill: #e8a852; opacity: 0; animation: walk 64s steps(1) infinite; }\n'
          '  @keyframes walk { 0% { opacity: .5; } 5% { opacity: 0; } }\n'
          f'  .fire {{ fill: #c9692a; animation: smoulder 6s infinite alternate steps({steps(6)[4:]}); }}\n'
          f'  .fire.b {{ animation-duration: 8s; animation-timing-function: steps({steps(8)[4:]}); }}\n'
          '  .blaze ellipse { animation: smoulder 10s infinite alternate steps(var(--n, 15)); }\n'
          '  .blaze { fill: url(#blaze); }\n'
          + eased_keyframes('smoulder', lambda e: f'opacity: {.35 + .35 * e:.3f};')
          + '  .beacon { animation: beacon 3.4s infinite steps(var(--n, 5)); }\n'
          + eased_keyframes('beacon', lambda e: f'opacity: {.08 + .92 * min(1, 2.2 * (e if e < .5 else 1 - e)):.3f};') +
          '  @media (prefers-reduced-motion: reduce) { .wire, .lamp, .pass, .room, .walk, .fire, .blaze ellipse, .beacon { animation: none; } }\n'
          '</style>\n'
          + f'<g class="blaze">{glows}</g>\n' + '\n'.join(fires) + '\n' + lights + '\n' + '\n'.join(live) + '\n</svg>\n')

open('assets/img/city.svg', 'w').write(still)
open('assets/img/city-front.svg', 'w').write(still_front)
open('assets/img/city-live.svg', 'w').write(moving)
print(f'assets/img/city.svg: {len(still)} bytes, city-front.svg: {len(still_front)} bytes, assets/img/city-live.svg: {len(moving)} bytes, {len(wires)} wires, '
      f'{len(lamps)} lamps, {len(beacons)} warning lights')

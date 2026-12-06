#!/usr/bin/env python3
"""Draws assets/img/city.svg: the burning town behind the page, an original drawing made from
seeded random shapes (the same seed gives the same town).

Five layers, far to near, each darker and less hazy than the one behind it (atmospheric
perspective), lit from below by the fire. The buildings are of the kinds a post-war Eastern
European town has: prefab blocks of flats with balcony bands, tenements with pitched roofs, towers
with stepped tops, a church with an onion dome and a bell tower, a factory with a sawtooth roof
and chimneys, a water tower, power pylons with sagging wires and a crane. The near layer is
ruined: broken tops, holes, rubble. The town is deserted and stopped in time, not ablaze: no window or
street lamp is lit, and the only light is a few smouldering fires (in a handful of windows and at
the foot of a few buildings) and the faint rim their glow leaves on the roofs. Everything is
static except a slow pulse of those embers, which stops for reduced motion.

Usage: python3 -I tools/MakeCity.py [seed]   (run from the site folder)"""
import math, random, sys

W, H = 2400, 700
rng = random.Random(int(sys.argv[1]) if len(sys.argv) > 1 else 17)


def r(x, y, w, h):
    return f'M{x:.0f} {y:.0f}h{w:.0f}v{h:.0f}h{-w:.0f}z'


def poly(points):
    return 'M' + 'L'.join(f'{x:.0f} {y:.0f}' for x, y in points) + 'Z'


class Layer:
    def __init__(self):
        self.body, self.dark, self.lit, self.fire, self.rim = [], [], [], [], []

    def windows(self, x, top, w, bottom, cell=(14, 20), size=(6, 9), lit_share=0.03, fire_share=0.0,
                dark_share=0.35, arched=False):
        cw, ch = cell
        def pane(wx, wy, ww, wh):
            if not arched:
                return r(wx, wy, ww, wh)
            a = ww / 2
            return f'M{wx:.0f} {wy + wh:.0f}v{-(wh - a):.0f}a{a:.1f} {a:.1f} 0 0 1 {ww:.0f} 0v{wh - a:.0f}z'
        for wy in range(int(top) + 14, int(bottom) - 12, ch):
            for wx in range(int(x) + 6, int(x + w) - size[0] - 4, cw):
                v = rng.random()
                if v < fire_share:
                    self.fire.append(pane(wx - 1, wy - 2, size[0] + 2, size[1] + 3))
                elif v < fire_share + lit_share:
                    self.lit.append(pane(wx, wy, *size))
                elif v < fire_share + lit_share + dark_share:
                    self.dark.append(pane(wx, wy, *size))

    def rim_line(self, x1, y, x2):
        self.rim.append(r(x1, y, x2 - x1, 2))


def block_of_flats(L, x, w, h, details=True, lit=0.03, fire=0.0):
    top = H - h
    L.body.append(r(x, top, w, h))
    L.rim_line(x, top, x + w)
    if details:
        # balcony bands every storey, slightly wider than the wall
        for y in range(int(top) + 22, H - 10, 20):
            if rng.random() < 0.5:
                L.body.append(r(x - 2, y, w + 4, 2))
        L.windows(x, top, w, H, lit_share=lit, fire_share=fire)
        roof_details(L, x, w, top)


def tenement(L, x, w, h, lit=0.03, fire=0.0):
    top = H - h
    if rng.random() < 0.5:   # a mansard roof
        L.body.append(poly([(x, H), (x, top), (x + 8, top - 26), (x + w - 8, top - 26), (x + w, top), (x + w, H)]))
        for dx in range(int(x) + 14, int(x + w) - 14, 22):
            L.body.append(r(dx, top - 34, 8, 12))
    else:
        peak = top - rng.randint(18, 34)
        L.body.append(poly([(x, H), (x, top), (x + w / 2, peak), (x + w, top), (x + w, H)]))
    L.body.append(r(x - 3, top - 2, w + 6, 5))                          # cornice
    L.body.append(r(x - 2, top + (H - top) * 0.35, w + 4, 3))           # string course
    L.rim_line(x, top - 2, x + w)
    for cx in (x + w * 0.25, x + w * 0.7):
        if rng.random() < 0.6:
            L.body.append(r(cx, top - 26, 6, 26))
    L.windows(x, top, w, H, cell=(16, 24), size=(7, 12), lit_share=lit, fire_share=fire, arched=True)


def tower(L, x, w, h, lit=0.03):
    top = H - h
    L.body.append(r(x, top, w, h))
    L.rim_line(x, top, x + w)
    steps = rng.randint(1, 2)
    sw, st = w, top
    for _ in range(steps):
        sw *= rng.uniform(0.55, 0.8)
        st -= rng.randint(14, 30)
        L.body.append(r(x + (w - sw) / 2, st, sw, top - st + 1))
    L.body.append(r(x + w / 2 - 1, st - rng.randint(18, 40), 2, 50))
    L.windows(x, top, w, H, cell=(12, 18), size=(5, 8), lit_share=lit)


def roof_details(L, x, w, top):
    roll = rng.random()
    if roll < 0.25:
        ax = x + rng.uniform(0.2, 0.8) * w
        L.body.append(r(ax, top - rng.randint(28, 64), 2, 70))
        L.body.append(r(ax - 8, top - 40, 18, 2))
    elif roll < 0.45:
        tx = x + rng.uniform(0.15, 0.6) * w
        L.body.append(r(tx, top - 24, 18, 13) + r(tx + 2, top - 11, 2, 11) + r(tx + 14, top - 11, 2, 11))
    elif roll < 0.65:
        for _ in range(rng.randint(1, 3)):
            cx = x + rng.uniform(0.1, 0.85) * w
            L.body.append(r(cx, top - rng.randint(8, 20), 6, 21))


def ruin(L, x, w, h, fire=0.015):
    top = H - h
    pts = [(x, H), (x, top + rng.randint(0, 25))]
    n = rng.randint(4, 8)
    for i in range(1, n):
        pts.append((x + w * i / n + rng.uniform(-4, 4), top + rng.randint(0, int(h * 0.45))))
    pts += [(x + w, top + rng.randint(0, int(h * 0.3))), (x + w, H)]
    L.body.append(poly(pts))
    # blown-out holes show the fire behind
    for _ in range(rng.randint(0, 1) if rng.random() < 0.3 else 0):
        hx = x + rng.uniform(0.15, 0.6) * w
        hy = top + h * rng.uniform(0.35, 0.7)
        L.fire.append(r(hx, hy, rng.randint(10, 22), rng.randint(8, 18)))
    L.windows(x, top + h * 0.3, w, H, cell=(13, 19), size=(6, 9), lit_share=0.0, fire_share=fire,
              dark_share=0.5)


def church(L, x, scale=1.0):
    s = scale
    nave_w, nave_h = 120 * s, 150 * s
    L.body.append(r(x, H - nave_h, nave_w, nave_h))
    L.body.append(poly([(x - 4, H - nave_h), (x + nave_w / 2, H - nave_h - 40 * s), (x + nave_w + 4, H - nave_h)]))
    # bell tower with an onion dome and a cross
    tx, tw, th = x + nave_w - 10 * s, 46 * s, 250 * s
    L.body.append(r(tx, H - th, tw, th))
    cx, top = tx + tw / 2, H - th
    L.body.append(f'M{tx - 2:.0f} {top:.0f}C{tx - 6:.0f} {top - 30 * s:.0f} {cx - 4:.0f} {top - 40 * s:.0f} {cx:.0f} {top - 62 * s:.0f}'
                  f'C{cx + 4:.0f} {top - 40 * s:.0f} {tx + tw + 6:.0f} {top - 30 * s:.0f} {tx + tw + 2:.0f} {top:.0f}Z')
    L.body.append(r(cx - 1, top - 88 * s, 3, 28 * s) + r(cx - 8 * s, top - 80 * s, 17 * s, 3))
    for k in range(3):
        L.dark.append(r(tx + 12 * s, H - th + 30 * s + k * 40 * s, tw - 24 * s, 24 * s))
    L.lit.append(r(x + 20 * s, H - 80 * s, 14 * s, 30 * s))


def factory(L, x, w):
    top = H - 140
    L.body.append(r(x, top, w, 140))
    teeth = int(w // 40)
    for i in range(teeth):
        sx = x + i * w / teeth
        L.body.append(poly([(sx, top), (sx, top - 26), (sx + w / teeth, top)]))
    for k, (cx, ch) in enumerate([(x + w * 0.2, 320), (x + w * 0.45, 380), (x + w * 0.75, 290)]):
        L.body.append(poly([(cx - 12, H), (cx - 8, H - ch), (cx + 8, H - ch), (cx + 12, H)]))
        L.body.append(r(cx - 10, H - ch + 20, 20, 4) + r(cx - 10, H - ch + 60, 20, 4))
    L.windows(x, top + 10, w, H - 30, cell=(22, 26), size=(14, 10), lit_share=0.05, fire_share=0.005,
              dark_share=0.4)


def water_tower(L, x):
    L.body.append(poly([(x, H), (x + 10, H - 210), (x + 30, H - 210), (x + 40, H)]))
    L.body.append(f'M{x - 18} {H - 210}h76l-8 -46h-60z')
    L.body.append(r(x - 22, H - 262, 84, 8))


def pylon(L, x, h=300):
    top = H - h
    L.body.append(poly([(x - 26, H), (x - 3, top), (x + 3, top), (x + 26, H), (x + 20, H), (x, top + 30), (x - 20, H)]))
    for arm_y, arm_w in ((top + 20, 60), (top + 60, 48)):
        L.body.append(r(x - arm_w / 2, arm_y, arm_w, 4))
    return (x - 30, top + 22), (x + 30, top + 22)


def crane(L, x, h=420):
    top = H - h
    L.body.append(r(x, top, 10, h))
    for y in range(int(top) + 12, H, 24):
        L.body.append(r(x - 1, y, 12, 2))
    L.body.append(r(x - 110, top + 6, 340, 8))
    L.body.append(poly([(x - 2, top + 6), (x + 5, top - 40), (x + 12, top + 6)]))
    L.body.append(r(x - 104, top + 14, 34, 34))
    L.body.append(r(x + 200, top + 14, 2, 120) + r(x + 194, top + 134, 14, 10))


def skyline(L, kind, x0, x1, gap, **kw):
    x = x0
    while x < x1:
        w = rng.randint(kw['minw'], kw['maxw'])
        h = rng.randint(kw['minh'], kw['maxh'])
        roll = rng.random()
        if kind == 'ruin':
            ruin(L, x, w, h)
        elif roll < kw.get('towers', 0):
            tower(L, x, w * 0.7, h * 1.15, lit=kw.get('lit', 0.03))
        elif roll < kw.get('towers', 0) + kw.get('tenements', 0):
            tenement(L, x, w, h * 0.7, lit=kw.get('lit', 0.03), fire=kw.get('fire', 0))
        else:
            block_of_flats(L, x, w, h, details=kw.get('details', True), lit=kw.get('lit', 0.03), fire=kw.get('fire', 0))
        x += w + rng.randint(0, gap)


layers = [Layer() for _ in range(5)]
far2, far, mid, near, front = layers

skyline(far2, 'flats', -40, W, 18, minw=50, maxw=130, minh=280, maxh=440, details=False, towers=0.1, tenements=0.5)
church(far2, 300, 1.5)
skyline(far, 'flats', -30, W, 10, minw=60, maxw=150, minh=260, maxh=420, details=True, towers=0.2, lit=0.02)
crane(far, 1880)
factory(far, 760, 360)

skyline(mid, 'flats', -20, W, 14, minw=50, maxw=140, minh=170, maxh=320, towers=0.05, tenements=0.55, lit=0.035, fire=0.003)
church(mid, 1260, 1.0)
water_tower(mid, 420)
p1 = pylon(mid, 2150, 300)
p2 = pylon(mid, 1640, 280)

skyline(near, 'flats', -10, W, 8, minw=40, maxw=120, minh=80, maxh=210, tenements=0.65, lit=0.03, fire=0.006)
skyline(front, 'ruin', -10, W, 30, minw=50, maxw=140, minh=40, maxh=150)
# rubble along the very bottom
rubble = []
x = -10
while x < W:
    w = rng.randint(30, 90)
    rubble.append(poly([(x, H), (x + w * 0.3, H - rng.randint(6, 26)), (x + w * 0.6, H - rng.randint(4, 18)), (x + w, H)]))
    x += w - 10

# Street lamps (posts with globes, as on a pre-war boulevard) and an iron fence in front.
lamps, globes = [], []
for lx in range(140, W, 330):
    lx += rng.randint(-40, 40)
    lamps.append(r(lx, H - 120, 4, 120) + r(lx - 6, H - 8, 16, 8) + r(lx - 2, H - 60, 8, 4))
    globes.append(f'<circle cx="{lx + 2}" cy="{H - 128}" r="7"/>')
fence = r(0, H - 46, W, 3) + r(0, H - 18, W, 3) + ''.join(r(fx, H - 52, 2, 52) for fx in range(0, W, 12)) \
    + ''.join(r(fx - 3, H - 58, 8, 8) for fx in range(0, W, 120))

# Power lines sagging between the pylons and off the edges.
wires = []
for (a, b) in ((p2[1], p1[0]), (p1[1], (W + 40, p1[1][1] + 10)), ((1200, p2[0][1] + 30), p2[0])):
    mx, my = (a[0] + b[0]) / 2, max(a[1], b[1]) + 40
    wires.append(f'M{a[0]:.0f} {a[1]:.0f}Q{mx:.0f} {my:.0f} {b[0]:.0f} {b[1]:.0f}')

# Fires at the foot of buildings: soft blobs drawn with a radial gradient.
fires = []
for _ in range(4):
    fx, fy = rng.uniform(80, W - 80), H - rng.uniform(40, 160)
    fires.append(f'<ellipse cx="{fx:.0f}" cy="{fy:.0f}" rx="{rng.randint(70, 160)}" ry="{rng.randint(40, 90)}"/>')

fills = [  # body gradient (top, bottom), window dark, haze over the layer: the game's olive and sepia
    ('#4a4a3c', '#8c5e34', '#33301f', .4),   # stone, lit amber from below
    ('#34342a', '#6e4626', '#24221a', .3),
    ('#22231c', '#4a301c', '#15140f', .22),
    ('#121310', '#22180f', '#0a0a08', .12),
    ('#070806', '#0c0a08', '#000', 0),
]


def gradient(i, top, bottom):
    return (f'<linearGradient id="g{i}" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="{top}"/>'
            f'<stop offset="1" stop-color="{bottom}"/></linearGradient>')


parts = []
for i, (L, (top, bottom, dark, haze)) in enumerate(zip(layers, fills)):
    parts.append(f'<path fill="url(#g{i})" d="{"".join(L.body)}"/>')
    if i == 2:
        parts.append(f'<path class="wire" d="{" ".join(wires)}"/>')
    if L.rim and i in (1, 2):
        parts.append(f'<path class="rim" d="{"".join(L.rim)}"/>')
    if L.dark:
        parts.append(f'<path fill="{dark}" opacity=".55" d="{"".join(L.dark)}"/>')
    if L.lit:   # the town is deserted: no lights, these windows are just dark
        parts.append(f'<path fill="{dark}" opacity=".55" d="{"".join(L.lit)}"/>')
    if L.fire:
        parts.append(f'<path class="fire{" b" if i % 2 else ""}" d="{"".join(L.fire)}"/>')
    if i == 1:
        parts.append(f'<g class="blaze">{"".join(fires[:2])}</g>')
    if i == 3:
        parts.append(f'<g class="blaze b">{"".join(fires[2:])}</g>')
    if haze:
        parts.append(f'<rect y="{H * 0.45:.0f}" width="{W}" height="{H * 0.55:.0f}" fill="url(#haze)" opacity="{haze}"/>')
parts.append(f'<path fill="#050404" d="{"".join(rubble)}"/>')
parts.append(f'<g class="glow-lamps">{"".join(globes)}</g>')
parts.append(f'<path fill="#060605" d="{"".join(lamps)}{fence}"/>')

svg = f'''<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {W} {H}" preserveAspectRatio="xMidYMax slice">
<!-- Made by tools/MakeCity.py: an original drawing of a burning town. -->
<defs>
  {"".join(gradient(i, t, b) for i, (t, b, _, _) in enumerate(fills))}
  <linearGradient id="haze" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#ff9a40" stop-opacity="0"/><stop offset="1" stop-color="#ff8030"/></linearGradient>
  <radialGradient id="blaze"><stop offset="0" stop-color="#ffb060" stop-opacity=".8"/><stop offset=".4" stop-color="#ff6a20" stop-opacity=".45"/><stop offset="1" stop-color="#c4432b" stop-opacity="0"/></radialGradient>
</defs>
<style>
  .glow-lamps {{ fill: #1a1a16; }}
  .fire {{ fill: #d9772e; opacity: .8; animation: flicker 6s ease-in-out infinite; }}
  .b {{ animation-duration: 5.3s; animation-delay: -2s; }}
  .fire.b {{ animation-duration: 8s; }}
  .rim {{ fill: #d98a4a; opacity: .18; }}
  .wire {{ fill: none; stroke: #120c09; stroke-width: 2; }}
  .blaze {{ fill: url(#blaze); opacity: .6; animation: blaze 9s ease-in-out infinite alternate; }}
  .blaze.b {{ animation-duration: 12s; }}
  @keyframes flicker {{ 0%, 100% {{ opacity: .8; }} 50% {{ opacity: .55; }} }}
  @keyframes blaze {{ from {{ opacity: .45; }} to {{ opacity: .7; }} }}
  @media (prefers-reduced-motion: reduce) {{ .fire, .blaze {{ animation: none; }} }}
</style>
{chr(10).join(parts)}
</svg>
'''
open('assets/img/city.svg', 'w').write(svg)
print(f'assets/img/city.svg: {len(svg)} bytes')

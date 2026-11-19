"""Compares the game's music (extracted by ListMusic.py) with GOG's soundtrack release (Soundtrack/).
Usage: python3 -I Tools/Analysis/Scripts/CompareMusic.py <GameMusicDir> <SoundtrackDir> <WorkDir>
For each pair: decodes both to 44.1 kHz 16-bit WAV with macOS's afconvert, then prints
- the share of energy above 16 kHz and 19 kHz, and the cutoff (highest 250 Hz band within 70 dB of
  the loudest band), from 64 FFT windows of 4096 samples spread over the track;
- the offset of the soundtrack against the game's track (envelope cross-correlation, 10 ms steps),
  the envelopes' correlation at that offset, and the loudness difference (RMS, dB).
Pure Python (no numpy), so it looks at windows, not whole tracks."""
import cmath, math, os, struct, subprocess, sys, wave

PAIRS = [
    ('menu', '01 Start Menu Theme'), ('01_port', '02 Port'), ('02_serwers', '03 Sewers'),
    ('03_museum', '04 Museum'), ('03_museum_observator', '05 Museum Observator'), ('04_city', '06 City'),
    ('05_laboratory', '07 Laboratory'), ('cutscene_orders', '08 Orders'), ('cutscene_mistery', '09 Mystery 01'),
    ('cutscene_mistery2', '10 Mystery 02'), ('cutscene_mcfadden', '11 Joan McFadden'), ('screenoff4', '12 Loading'),
    ('battle', '13 Battle Theme 01 Player Turn'), ('battle_enemy', '14 Battle Theme 01 Enemy Turn'),
    ('battle2', '15 Battle Theme 02 Player Turn'), ('battle2_enemy', '16 Battle Theme 02 Enemy Turn'),
    ('battle3', '17 Battle Theme 03 Player Turn'), ('battle3_enemy', '18 Battle Theme 03 Enemy Turn'),
    ('victory', '19 Victory'), ('gameover', '20 Game Over'), ('upgradeparameters', '21 Level Up'),
    ('statistics', '22 Statistics'), ('credits', '23 Credits'),
]
N = 4096
RATE = 44100

def decode(src, dst):
    if not os.path.exists(dst):
        subprocess.run(['afconvert', '-f', 'WAVE', '-d', 'LEI16@44100', '-c', '2', src, dst], check=True)
    with wave.open(dst) as w:
        raw = w.readframes(w.getnframes())
    s = struct.unpack(f'<{len(raw) // 2}h', raw)
    return [(s[i] + s[i + 1]) * 0.5 for i in range(0, len(s), 2)]  # mono

def fft(x):
    n = len(x)
    if n == 1:
        return x
    e, o = fft(x[0::2]), fft(x[1::2])
    t = [cmath.exp(-2j * math.pi * k / n) * o[k] for k in range(n // 2)]
    return [e[k] + t[k] for k in range(n // 2)] + [e[k] - t[k] for k in range(n // 2)]

def spectrum(m):
    hann = [0.5 - 0.5 * math.cos(2 * math.pi * i / N) for i in range(N)]
    power = [0.0] * (N // 2)
    for w in range(64):
        at = int((len(m) - N) * (w + 0.5) / 64)
        f = fft([complex(m[at + i] * hann[i]) for i in range(N)])
        for k in range(N // 2):
            power[k] += abs(f[k]) ** 2
    hz = RATE / N
    total = sum(power) or 1
    above = lambda f0: sum(p for k, p in enumerate(power) if k * hz >= f0) / total
    bands = {}
    for k, p in enumerate(power):
        bands[int(k * hz // 250)] = bands.get(int(k * hz // 250), 0) + p
    top = max(bands.values()) or 1
    cutoff = max((b for b, p in bands.items() if p > top * 1e-7), default=0) * 250 + 250
    return above(16000), above(19000), cutoff

def envelope(m):
    step = RATE // 100
    return [math.sqrt(sum(v * v for v in m[i:i + step]) / step) for i in range(0, len(m) - step, step)]

def align(a, b, reach=300):
    best = (-2, 0)
    for lag in range(-reach, reach + 1):
        x = a[max(0, -lag):]
        y = b[max(0, lag):]
        n = min(len(x), len(y))
        if n < 100:
            continue
        x, y = x[:n], y[:n]
        mx, my = sum(x) / n, sum(y) / n
        sxy = sum((p - mx) * (q - my) for p, q in zip(x, y))
        sx = math.sqrt(sum((p - mx) ** 2 for p in x)); sy = math.sqrt(sum((q - my) ** 2 for q in y))
        r = sxy / (sx * sy) if sx and sy else 0
        if r > best[0]:
            best = (r, lag)
    return best

def rms_db(m):
    return 10 * math.log10(sum(v * v for v in m) / len(m) + 1e-9)

game_dir, ost_dir, work = sys.argv[1:4]
os.makedirs(work, exist_ok=True)
print('game\tsoundtrack\tgame_s\tost_s\tgame>16k\tost>16k\tgame>19k\tost>19k\tgame_cut_hz\tost_cut_hz\tost_offset_ms\tenv_corr\tost_minus_game_db')
for g, o in PAIRS:
    a = decode(os.path.join(game_dir, g + '.mp3'), os.path.join(work, g + '.wav'))
    b = decode(os.path.join(ost_dir, o + '.mp3'), os.path.join(work, o.replace(' ', '_') + '.wav'))
    sa, sb = spectrum(a), spectrum(b)
    r, lag = align(envelope(a[:RATE * 60]), envelope(b[:RATE * 60]))
    print(f'{g}\t{o}\t{len(a)/RATE:.2f}\t{len(b)/RATE:.2f}\t{sa[0]:.2e}\t{sb[0]:.2e}\t{sa[1]:.2e}\t{sb[1]:.2e}\t'
          f'{sa[2]}\t{sb[2]}\t{lag*10}\t{r:.3f}\t{rms_db(b)-rms_db(a):+.2f}', flush=True)

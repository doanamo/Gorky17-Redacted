"""Measures what the runtime's sound path does to the music's quality (Source/Runtime/src/platform/mac/audio.rs,
ffmpeg.rs). Usage:
  python3 -I Tools/Analysis/Scripts/MeasurePlayback.py <GameMusicDir> <SoundtrackDir> <WorkDir>
1. Resampling: playing 44.1 kHz sounds on a 48 kHz device by taking the nearest sample (audio.rs
   uses libswresample instead, measured by audio.rs' unit test).
   For pure tones (1, 5, 10, 15 kHz at -6 dBFS) it prints the error that adds against an exact
   resampling (the tone computed at 48 kHz), in dB below the tone, and the same with linear
   interpolation, for comparison.
2. The same on 2 s of real music (the menu theme, both versions): the nearest-sample result
   against a band-limited (windowed-sinc, 64 taps each side) resampling, in dB below the music.
3. Clipping: ffmpeg.rs decodes MP3 to 16-bit samples, so anything the decoder gives beyond full
   scale is cut off before soundtrack.rs turns the OST down. Decodes each file to 32-bit float
   (macOS's afconvert) and counts the samples beyond full scale and the highest peak.
Pure Python (no numpy)."""
import math, os, struct, subprocess, sys, wave

SRC, DST = 44100, 48000

def nearest(x, n):
    step = SRC / DST
    return [x[min(int(i * step + 0.5), len(x) - 1)] for i in range(n)]

def nearest_floor(x, n):
    # audio.rs steps a fractional position and takes the sample at its whole part (see report).
    step = SRC / DST
    return [x[min(int(i * step), len(x) - 1)] for i in range(n)]

def linear(x, n):
    step = SRC / DST
    out = []
    for i in range(n):
        p = i * step; k = int(p); f = p - k
        out.append(x[k] * (1 - f) + x[min(k + 1, len(x) - 1)] * f)
    return out

def sinc_resample(x, n, taps=64):
    step = SRC / DST
    cutoff = 0.5 * 0.95  # just below the 44.1 kHz Nyquist (input's band), in input samples
    out = []
    for i in range(n):
        p = i * step; k = int(p); acc = 0.0
        for j in range(k - taps + 1, k + taps + 1):
            if 0 <= j < len(x):
                t = p - j
                w = 0.5 + 0.5 * math.cos(math.pi * t / taps) if abs(t) < taps else 0
                s = 2 * cutoff * (math.sin(2 * math.pi * cutoff * t) / (2 * math.pi * cutoff * t) if t else 1)
                acc += x[j] * s * w
        out.append(acc)
    return out

def err_db(ref, got, skip=200):
    r = ref[skip:-skip]; g = got[skip:-skip]
    pe = sum((a - b) ** 2 for a, b in zip(r, g)); ps = sum(a * a for a in r)
    return 10 * math.log10(pe / ps) if pe else -999

def mono(path):
    with wave.open(path) as w:
        raw = w.readframes(w.getnframes())
    s = struct.unpack(f'<{len(raw) // 2}h', raw)
    return [(s[i] + s[i + 1]) / 65536 for i in range(0, len(s), 2)]

def overs(path, work):
    dst = os.path.join(work, os.path.basename(path) + '.f32.caf')
    if not os.path.exists(dst):
        subprocess.run(['afconvert', '-f', 'caff', '-d', 'LEF32@44100', '-c', '2', path, dst], check=True)
    data = open(dst, 'rb').read()
    at = data.find(b'data') + 4 + 8 + 4  # 'data', size (8), edit count (4)
    n = (len(data) - at) // 4
    over, peak = 0, 0.0
    for (v,) in struct.iter_unpack('<f', data[at:at + 4 * n]):
        a = abs(v)
        if a > peak: peak = a
        if a > 32767 / 32768: over += 1
    return over, n, peak

game_dir, ost_dir, work = sys.argv[1:4]
os.makedirs(work, exist_ok=True)

print('1. tones, error added by the 44.1 -> 48 kHz step (dB below the tone)')
print('tone_hz\tnearest_round\tnearest_floor\tlinear')
n = 4800
for f in (1000, 5000, 10000, 15000):
    x = [0.5 * math.sin(2 * math.pi * f * i / SRC) for i in range(int(n * SRC / DST) + 2)]
    ref = [0.5 * math.sin(2 * math.pi * f * i / DST) for i in range(n)]
    print(f'{f}\t{err_db(ref, nearest(x, n)):.1f}\t{err_db(ref, nearest_floor(x, n)):.1f}\t{err_db(ref, linear(x, n)):.1f}')

print('2. music, 2 s from 60 s in, error against a windowed-sinc resampling (dB below the music)')
print('track\tnearest_floor\tlinear')
for name, path in (('menu (game)', os.path.join(game_dir, 'menu.mp3')), ('01 Start Menu Theme (OST)', os.path.join(ost_dir, '01 Start Menu Theme.mp3'))):
    wav = os.path.join(work, os.path.basename(path) + '.wav')
    if not os.path.exists(wav):
        subprocess.run(['afconvert', '-f', 'WAVE', '-d', 'LEI16@44100', '-c', '2', path, wav], check=True)
    x = mono(wav)[60 * SRC:62 * SRC + 200]
    m = int(2 * DST)
    ref = sinc_resample(x, m)
    print(f'{name}\t{err_db(ref, nearest_floor(x, m)):.1f}\t{err_db(ref, linear(x, m)):.1f}', flush=True)

print('3. clipping at decode (samples beyond 16-bit full scale)')
print('file\tover\tof_samples\tpeak')
for d in (game_dir, ost_dir):
    for f in sorted(os.listdir(d)):
        if f.lower().endswith('.mp3'):
            o, total, peak = overs(os.path.join(d, f), work)
            print(f'{f}\t{o}\t{total}\t{peak:.3f}', flush=True)

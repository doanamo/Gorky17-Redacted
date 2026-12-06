"""Dumps the frames of a sprite set (*.spr in the game folder's dat/*/sprite.dat) to PNG files and prints sizes.
Usage: python3 -I Tools/Analysis/Scripts/DumpSprite.py <name.spr> <OutputDir> [sprite.dat]
Format: see decode_frame in Source/Runtime/src/platform/mac/cursor.rs (16-bit 565 pixels, 0 = transparent codes)."""
import struct, sys, zlib, os
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from GameFolder import game_folder  # noqa: E402

def png(path, w, h, rgba):
    raw = b''.join(b'\0' + bytes(rgba[y*w*4:(y+1)*w*4]) for y in range(h))
    def chunk(t, d): return struct.pack('>I', len(d)) + t + d + struct.pack('>I', zlib.crc32(t + d) & 0xffffffff)
    open(path, 'wb').write(b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', struct.pack('>IIBBBBB', w, h, 8, 6, 0, 0, 0)) + chunk(b'IDAT', zlib.compress(raw)) + chunk(b'IEND', b''))

def decode(spr, dims, data):
    rd = lambda a: struct.unpack_from('<H', spr, a)[0]
    w, h = dims & 0x7fff, dims >> 16
    px = [None] * (w * h)
    if dims & 0x8000:
        key, keyed = rd(data), rd(data + 2) == 0
        for i in range(w * h):
            v = rd(data + 4 + 2 * i); px[i] = None if keyed and v == key else v
        return w, h, px
    rs = data
    for y in range(h):
        at, x = rs + 2, 0
        while True:
            code = rd(at); at += 2; n = code & 0x3fff
            if code == 0: break
            if code < 0x8000: x += code
            elif code < 0xc000:
                c = rd(at); at += 2
                for i in range(n):
                    if x + i < w: px[y*w + x + i] = c
                x += n
            else:
                for i in range(n):
                    if x + i < w: px[y*w + x + i] = rd(at + 2*i)
                at += 2*n; x += n
        rs += 2 * rd(rs)
    return w, h, px

name = sys.argv[1].encode(); out = sys.argv[2]
dat = open(sys.argv[3] if len(sys.argv) > 3 else game_folder('dat', 'common', 'sprite.dat'), 'rb').read()
i = dat.find(name + b'\0')
start, size = struct.unpack_from('<II', dat, i - 16)
spr = dat[start:start + size]
n = struct.unpack_from('<I', spr, 8)[0]
os.makedirs(out, exist_ok=True)
for f in range(n):
    off, dims = struct.unpack_from('<II', spr, 0xc + 8 * f)
    w, h, px = decode(spr, dims, off)
    rgba = bytearray()
    for p in px:
        if p is None: rgba += b'\xff\x00\xff\x00'
        else: rgba += bytes([((p >> 11) & 31) * 255 // 31, ((p >> 5) & 63) * 255 // 63, (p & 31) * 255 // 31, 255])
    png(f'{out}/{sys.argv[1]}_{f}.png', w, h, rgba)
    print(f'{sys.argv[1]} frame {f}: {w}x{h}')

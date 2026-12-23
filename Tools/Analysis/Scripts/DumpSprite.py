"""Dumps the frames of a sprite set (*.spr in the game folder's dat/*/sprite.dat) to PNG files and prints sizes.
Usage: python3 -I Tools/Analysis/Scripts/DumpSprite.py <name.spr> <OutputDir> [sprite.dat]"""
import struct, sys, os
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from GameFolder import game_folder  # noqa: E402
from SpriteFrames import decode, png  # noqa: E402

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

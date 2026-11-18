#!/usr/bin/env python3
"""ContactSheet.py: puts PNG frames (DumpSprite.py's) side by side on one PNG, labelled by index.

Usage: python3 -I ContactSheet.py OUT.png SCALE FILE...
Each frame is drawn at SCALE (nearest) on a grey background, left to right, wrapping at
1600 pixels; RGBA PNGs as DumpSprite.py writes them (8-bit, no interlace). Prints
"RESULT frames=N" and each frame's place (x, y) on the sheet.
"""
import struct
import sys
import zlib

def read_png(path):
    d = open(path, "rb").read()
    i, idat, w, h = 8, b"", 0, 0
    while i < len(d):
        n, t = struct.unpack(">I4s", d[i:i + 8])
        body = d[i + 8:i + 8 + n]
        if t == b"IHDR":
            w, h = struct.unpack(">II", body[:8])
        elif t == b"IDAT":
            idat += body
        i += 12 + n
    raw = zlib.decompress(idat)
    rows, stride, prev = [], w * 4, bytearray(w * 4)
    for y in range(h):
        f, line = raw[y * (stride + 1)], bytearray(raw[y * (stride + 1) + 1:(y + 1) * (stride + 1)])
        for x in range(stride):
            a = line[x - 4] if x >= 4 else 0
            b = prev[x]
            c = prev[x - 4] if x >= 4 else 0
            if f == 1: line[x] = (line[x] + a) & 255
            elif f == 2: line[x] = (line[x] + b) & 255
            elif f == 3: line[x] = (line[x] + (a + b) // 2) & 255
            elif f == 4:
                p = a + b - c
                pa, pb, pc = abs(p - a), abs(p - b), abs(p - c)
                line[x] = (line[x] + (a if pa <= pb and pa <= pc else b if pb <= pc else c)) & 255
        rows.append(line)
        prev = line
    return w, h, rows

out, k, files = sys.argv[1], int(sys.argv[2]), sys.argv[3:]
frames = [read_png(f) for f in files]
W, x, y, rowh, places = 1600, 4, 4, 0, []
for w, h, _ in frames:
    if x + w * k > W:
        x, y, rowh = 4, y + rowh + 4, 0
    places.append((x, y))
    x += w * k + 4
    rowh = max(rowh, h * k)
H = y + rowh + 4
img = [bytearray(b"\x60\x60\x60\xff" * W) for _ in range(H)]
for (w, h, rows), (px, py) in zip(frames, places):
    for yy in range(h * k):
        src = rows[yy // k]
        for xx in range(w * k):
            p = src[(xx // k) * 4:(xx // k) * 4 + 4]
            if p[3]:
                img[py + yy][(px + xx) * 4:(px + xx) * 4 + 4] = p
raw = b"".join(b"\0" + bytes(r) for r in img)
chunk = lambda t, d: struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d) & 0xffffffff)
open(out, "wb").write(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", W, H, 8, 6, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(raw)) + chunk(b"IEND", b""))
for f, p in zip(files, places):
    print(f"{f.rsplit('/', 1)[-1]} at {p[0]},{p[1]}")
print(f"RESULT frames={len(files)}")

"""Lists the MP3 files inside the game's data archives (dat/**/*.dat in the game folder) and can extract them.
Usage: python3 -I Tools/Analysis/Scripts/ListMusic.py [OutputDir]
Archive format: u32 entry count, 28 bytes zero, then one 128-byte entry per file:
u32 offset, u32 size, u64 Windows file time, 112-byte zero-padded name.
Output goes outside the game folder (e.g. Tools/Analysis/Output/Music), which is only read."""
import glob, os, struct, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from GameFolder import game_folder  # noqa: E402

out = sys.argv[1] if len(sys.argv) > 1 else None
if out:
    os.makedirs(out, exist_ok=True)
seen = set()
for path in sorted(glob.glob(game_folder('dat', '**', '*.dat'), recursive=True)):
    real = os.path.realpath(path).lower()
    if real in seen:
        continue  # dat/Common and dat/common are the same folder on a case-insensitive disk
    seen.add(real)
    with open(path, 'rb') as f:
        head = f.read(4)
        if len(head) < 4:
            continue
        count = struct.unpack('<I', head)[0]
        if count == 0 or count > 100000:
            continue
        f.seek(0x20)
        table = f.read(count * 128)
        for i in range(count):
            e = table[i * 128:(i + 1) * 128]
            if len(e) < 128:
                break
            start, size = struct.unpack_from('<II', e, 0)
            name = e[16:].split(b'\0')[0].decode('latin-1')
            if not name.lower().endswith('.mp3'):
                continue
            f.seek(start)
            data = f.read(size)
            print(f'{path}\t{name}\t{size}')
            if out:
                with open(os.path.join(out, name), 'wb') as o:
                    o.write(data)

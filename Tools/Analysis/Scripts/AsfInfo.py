"""What is inside the game's videos? Reads the header of each ASF file (read-only) and prints
its streams: video codec (FourCC), size, bits per pixel; audio format tag, channels, sample
rate, bits; and the file's play duration.

ASF layout (Microsoft's ASF specification): a Header Object (GUID, 64-bit size, object count,
2 reserved bytes) holding objects of the form GUID + 64-bit size + data. Used here:
  - File Properties: play duration (100 ns units) at data offset 40, preroll (ms) at 56;
  - Stream Properties: stream type GUID, error correction GUID, time offset (8), type-specific
    length (4), error correction length (4), flags (2, low 7 bits = stream number),
    reserved (4), then the type-specific data:
      video: encoded width (4), height (4), flags (1), format size (2), BITMAPINFOHEADER
             (size, width, height, planes, bit count, compression FourCC, ...);
      audio: WAVEFORMATEX (format tag, channels, samples per second, bytes per second,
             block align, bits per sample, extra size).

Usage: python3 -I Tools/Analysis/Scripts/AsfInfo.py <file.asf> [...]
Prints one line per stream and a RESULT line per file.
"""
import struct
import sys
import uuid


def guid(text):
    return uuid.UUID(text).bytes_le


HEADER = guid("75b22630-668e-11cf-a6d9-00aa0062ce6c")
FILE_PROPERTIES = guid("8cabdca1-a947-11cf-8ee4-00c00c205365")
STREAM_PROPERTIES = guid("b7dc0791-a9b7-11cf-8ee6-00c00c205365")
VIDEO = guid("bc19efc0-5b4d-11cf-a8fd-00805f5c442b")
AUDIO = guid("f8699e40-5b4d-11cf-a8fd-00805f5c442b")

# Audio format tags seen in ASF files of the time.
AUDIO_TAGS = {0x0001: "PCM", 0x0002: "MS ADPCM", 0x0011: "IMA ADPCM", 0x0055: "MP3",
              0x0160: "WMA v1", 0x0161: "WMA v2", 0x0130: "ACELP.net", 0x000a: "WMA voice"}


def fourcc(v):
    b = struct.pack("<I", v)
    return b.decode("latin-1") if all(32 <= c < 127 for c in b) else f"{v:#x}"


def info(path):
    data = open(path, "rb").read(1 << 20)  # the header is at the start
    if data[:16] != HEADER:
        return [f"{path}: not an ASF file"], "not ASF"
    header_size = struct.unpack_from("<Q", data, 16)[0]
    pos, end = 30, min(header_size, len(data))
    lines, duration, kinds = [], 0.0, []
    while pos + 24 <= end:
        obj, size = data[pos:pos + 16], struct.unpack_from("<Q", data, pos + 16)[0]
        body = pos + 24
        if obj == FILE_PROPERTIES:
            play, _send, preroll = struct.unpack_from("<QQQ", data, body + 40)
            duration = play / 1e7 - preroll / 1000
        elif obj == STREAM_PROPERTIES:
            kind = data[body:body + 16]
            ts_len = struct.unpack_from("<I", data, body + 40)[0]
            number = struct.unpack_from("<H", data, body + 48)[0] & 0x7f
            ts = body + 54
            if kind == VIDEO:
                w, h = struct.unpack_from("<II", data, ts)
                bits, comp = struct.unpack_from("<HI", data, ts + 11 + 14)
                lines.append(f"  stream {number}: video {fourcc(comp)} {w}x{h} {bits} bits")
                kinds.append(f"video {fourcc(comp)} {w}x{h}")
            elif kind == AUDIO:
                tag, ch, rate, _bps, _align, bits = struct.unpack_from("<HHIIHH", data, ts)
                name = AUDIO_TAGS.get(tag, f"tag {tag:#06x}")
                lines.append(f"  stream {number}: audio {name} ({tag:#06x}), {ch} ch, {rate} Hz, {bits} bits")
                kinds.append(f"audio {name} {ch}ch {rate}Hz")
            else:
                lines.append(f"  stream {number}: other ({uuid.UUID(bytes_le=kind)}), {ts_len} bytes")
                kinds.append("other")
        if size < 24:
            break
        pos += size
    name = path.rsplit("/", 1)[-1]
    return [f"{name}: {duration:.1f} s"] + lines, "; ".join(kinds)


def main(paths):
    if not paths:
        sys.exit(__doc__)
    for p in paths:
        lines, summary = info(p)
        print("\n".join(lines))
        print(f"RESULT {p.rsplit('/', 1)[-1]}: {summary}")


if __name__ == "__main__":
    main(sys.argv[1:])

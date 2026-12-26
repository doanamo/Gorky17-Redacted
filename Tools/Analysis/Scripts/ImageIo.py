"""Reads and writes uncompressed 24/32-bit BMP and non-interlaced 8-bit PNG images as top-down RGB rows.

Shared by the screenshot and `--save-screens` analysis scripts here. Every reader returns
`(width, height, rows)` where `rows` is a list of `height` `bytes` objects, each `width * 3`
bytes in R, G, B order. `write_image` chooses PNG for `.png` paths and 24-bit BMP otherwise.
"""
import struct
import zlib

PNG_SIGNATURE = b"\x89PNG\r\n\x1a\n"


def _paeth(a, b, c):
    p = a + b - c
    pa, pb, pc = abs(p - a), abs(p - b), abs(p - c)
    if pa <= pb and pa <= pc:
        return a
    return b if pb <= pc else c


def _unfilter(raw, width, height, bpp):
    stride = width * bpp
    out = []
    prev = bytes(stride)
    pos = 0
    for _ in range(height):
        kind = raw[pos]
        pos += 1
        row = bytearray(raw[pos:pos + stride])
        pos += stride
        if kind == 0:
            pass
        elif kind == 1:
            for i in range(bpp, stride):
                row[i] = (row[i] + row[i - bpp]) & 0xff
        elif kind == 2:
            for i in range(stride):
                row[i] = (row[i] + prev[i]) & 0xff
        elif kind == 3:
            for i in range(bpp):
                row[i] = (row[i] + (prev[i] >> 1)) & 0xff
            for i in range(bpp, stride):
                row[i] = (row[i] + ((row[i - bpp] + prev[i]) >> 1)) & 0xff
        elif kind == 4:
            for i in range(bpp):
                row[i] = (row[i] + prev[i]) & 0xff
            for i in range(bpp, stride):
                row[i] = (row[i] + _paeth(row[i - bpp], prev[i], prev[i - bpp])) & 0xff
        else:
            raise ValueError(f"unsupported PNG filter type {kind}")
        prev = bytes(row)
        out.append(prev)
    return out


def _read_png(path, data):
    pos = 8
    width = height = bit_depth = color_type = interlace = None
    palette = None
    idat = []
    while pos < len(data):
        length, kind = struct.unpack_from(">I4s", data, pos)
        body = data[pos + 8:pos + 8 + length]
        pos += 12 + length
        if kind == b"IHDR":
            width, height, bit_depth, color_type, _, _, interlace = struct.unpack(">IIBBBBB", body)
        elif kind == b"PLTE":
            palette = [body[i:i + 3] for i in range(0, len(body), 3)]
        elif kind == b"IDAT":
            idat.append(body)
        elif kind == b"IEND":
            break
    if width is None or bit_depth != 8 or interlace != 0:
        raise ValueError(f"{path}: only non-interlaced 8-bit PNG is supported")
    channels = {0: 1, 2: 3, 3: 1, 4: 2, 6: 4}.get(color_type)
    if channels is None:
        raise ValueError(f"{path}: unsupported PNG color type {color_type}")
    raw = zlib.decompress(b"".join(idat))
    scanlines = _unfilter(raw, width, height, channels)
    if color_type == 2:
        return width, height, scanlines
    rows = []
    for line in scanlines:
        if color_type == 6:
            rgb = bytearray(width * 3)
            rgb[0::3] = line[0::4]
            rgb[1::3] = line[1::4]
            rgb[2::3] = line[2::4]
            rows.append(bytes(rgb))
        elif color_type == 0:
            rgb = bytearray(width * 3)
            rgb[0::3] = line
            rgb[1::3] = line
            rgb[2::3] = line
            rows.append(bytes(rgb))
        elif color_type == 4:
            grey = line[0::2]
            rgb = bytearray(width * 3)
            rgb[0::3] = grey
            rgb[1::3] = grey
            rgb[2::3] = grey
            rows.append(bytes(rgb))
        else:
            if palette is None:
                raise ValueError(f"{path}: indexed PNG missing PLTE")
            rows.append(b"".join(palette[idx] for idx in line))
    return width, height, rows


def _read_bmp(path, data):
    offset, = struct.unpack_from("<I", data, 10)
    width, height = struct.unpack_from("<ii", data, 18)
    bits, = struct.unpack_from("<H", data, 28)
    if bits not in (24, 32):
        raise ValueError(f"{path}: {bits}-bit BMP, only 24- or 32-bit is supported")
    step = bits // 8
    top_down = height < 0
    height = abs(height)
    stride = (width * step + 3) & ~3
    rows = []
    for y in range(height):
        start = offset + (y if top_down else height - 1 - y) * stride
        line = data[start:start + width * step]
        rgb = bytearray(width * 3)
        rgb[0::3] = line[2::step]
        rgb[1::3] = line[1::step]
        rgb[2::3] = line[0::step]
        rows.append(bytes(rgb))
    return width, height, rows


def read_image(path):
    """Reads a PNG or uncompressed 24/32-bit BMP as `(width, height, top_down_rgb_rows)`."""
    with open(path, "rb") as f:
        data = f.read()
    if data.startswith(PNG_SIGNATURE):
        return _read_png(path, data)
    if data.startswith(b"BM"):
        return _read_bmp(path, data)
    raise ValueError(f"{path}: expected PNG or BMP")


def write_png(path, width, height, rows):
    """Writes top-down 8-bit RGB rows (`bytes` of length `width * 3`) as a PNG file."""
    def chunk(kind, body):
        return struct.pack(">I", len(body)) + kind + body + struct.pack(">I", zlib.crc32(kind + body) & 0xffffffff)

    raw = b"".join(b"\0" + row for row in rows)
    ihdr = struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)
    with open(path, "wb") as f:
        f.write(PNG_SIGNATURE + chunk(b"IHDR", ihdr) + chunk(b"IDAT", zlib.compress(raw, 1)) + chunk(b"IEND", b""))


def write_bmp(path, width, height, rows):
    """Writes top-down 8-bit RGB rows (`bytes` of length `width * 3`) as a 24-bit BMP file."""
    stride = (width * 3 + 3) & ~3
    pad = b"\0" * (stride - width * 3)
    body = bytearray()
    for y in range(height - 1, -1, -1):
        row = rows[y]
        bgr = bytearray(width * 3)
        bgr[0::3] = row[2::3]
        bgr[1::3] = row[1::3]
        bgr[2::3] = row[0::3]
        body += bgr + pad
    head = b"BM" + struct.pack("<IHHI", 54 + len(body), 0, 0, 54) + struct.pack("<IiiHHIIiiII", 40, width, height, 1, 24, 0, len(body), 2835, 2835, 0, 0)
    with open(path, "wb") as f:
        f.write(head + body)


def write_image(path, width, height, rows):
    """Writes top-down 8-bit RGB rows as PNG for `.png` paths, else 24-bit BMP."""
    if path.lower().endswith(".png"):
        write_png(path, width, height, rows)
    else:
        write_bmp(path, width, height, rows)

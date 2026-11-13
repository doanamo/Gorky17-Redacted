"""Minimal reader for the Windows exe (PE32), shared by the analysis helpers.

Image(path) gives: the raw bytes, sections (name, start, end, raw offset, raw size, flags),
address <-> file offset mapping, reads of bytes/dwords at an address, the imports, and a
cached list of every relative call/jmp (E8/E9 + rel32) in .text.
"""
import struct


class Image:
    def __init__(self, path):
        self.data = open(path, "rb").read()
        d = self.data
        pe = struct.unpack_from("<I", d, 0x3c)[0]
        self.opt = pe + 24
        self.base = struct.unpack_from("<I", d, self.opt + 28)[0]
        first = self.opt + struct.unpack_from("<H", d, pe + 20)[0]
        self.sections = []
        for i in range(struct.unpack_from("<H", d, pe + 6)[0]):
            s = first + i * 40
            name = d[s:s + 8].rstrip(b"\0").decode()
            vsize, va, rsize, roff = struct.unpack_from("<IIII", d, s + 8)
            flags = struct.unpack_from("<I", d, s + 36)[0]
            self.sections.append((name, self.base + va, self.base + va + max(vsize, rsize), roff, rsize, flags, vsize))
        text = self.section(".text")
        self.text_start, self.code_end = text[1], text[1] + text[6]
        self._rel32 = None

    def section(self, name):
        return next(s for s in self.sections if s[0] == name)

    def section_of(self, addr):
        for name, start, end, *_ in self.sections:
            if start <= addr < end:
                return name
        return "-"

    def offset(self, addr):
        for _, start, end, roff, rsize, *_ in self.sections:
            if start <= addr < end and addr - start < rsize:
                return roff + addr - start
        return None

    def address(self, offset):
        for _, start, end, roff, rsize, *_ in self.sections:
            if roff <= offset < roff + rsize:
                return start + offset - roff
        return None

    def read(self, addr, n):
        o = self.offset(addr)
        return None if o is None else self.data[o:o + n]

    def u32(self, addr):
        b = self.read(addr, 4)
        return None if b is None or len(b) < 4 else struct.unpack("<I", b)[0]

    def is_code(self, value):
        return self.text_start <= value < self.code_end

    def find_all(self, pattern):
        """Addresses where `pattern` occurs anywhere in the file's sections."""
        out, i = [], self.data.find(pattern)
        while i != -1:
            a = self.address(i)
            if a is not None:
                out.append(a)
            i = self.data.find(pattern, i + 1)
        return out

    def rel32_targets(self):
        """(site, target) for every byte E8/E9 in the code whose rel32 target lies in code.
        Scans every byte, so some hits are inside other instructions (good enough for
        'is anything referring to X')."""
        if self._rel32 is None:
            o = self.offset(self.text_start)
            code = self.data[o:o + (self.code_end - self.text_start)]
            out = []
            for i in range(len(code) - 5):
                if code[i] in (0xE8, 0xE9):
                    t = self.text_start + i + 5 + struct.unpack_from("<i", code, i + 1)[0]
                    if self.is_code(t):
                        out.append((self.text_start + i, t))
            self._rel32 = out
        return self._rel32

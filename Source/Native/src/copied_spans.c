/* copied_spans.c: the span routines of the game's software 3D renderer, as hand-written C.
 *
 * f_0043b500 copies 16 routines (0x43b6c0 ... 0x43c780) into 32-byte-aligned buffers in .data;
 * before every use a small patcher (f_0043d6a0 ... f_0043db00, f_0043c920/9e0/a10) writes the
 * draw call's values into the copy, and one of 8 drawing functions (f_00438eb0 ... f_0043ae50)
 * calls it once per horizontal line of a triangle ("span"). See copied_code.c for the table,
 * the routing and the safety check; ANALYSIS.md ("Code copied into `.data`") for the study.
 *
 * Calling convention (all 16): ecx and edx point to the span's two end points, the stack holds
 * the row's offset (and for stippled spans a 32-bit pattern); `ret 4` or `ret 8`. ebx, esi,
 * edi, ebp are kept; eax, ecx, edx and the flags are scratch (every caller reloads them).
 * An end point is a guest struct of 32-bit values:
 *   +0x00 x (pixels)   +0x08 z (16.16)   +0x0c u (16.16)   +0x10 v (16.16)   +0x14 light (16.16)
 *
 * Patched values (read from the copy, never constants here):
 *   z_test, z_write  the Z-buffer (16-bit depth per pixel; a pixel is drawn if its z <= the
 *                    buffer's, unsigned)
 *   frame            the frame buffer (the routines that write after stepping to the next pixel
 *                    get the base - 2 from their patcher)
 *   texture          8-bit texels; the index is built from v and u, with a shift count and, for
 *                    some, a mask (the texture's width: shift 16 - n, mask ~((1 << n) - 1))
 *   light            32 levels x 256 texels of 32-bit colors (only the low 16 bits are stored)
 *   palette          256 colors (unlit routines); key: the texel value that is transparent
 *   shade            32 colors by light level (untextured routines)
 *   table            a 16-bit color table (the darkening routine)
 *   factors, masks   blend factors and per-channel masks (translucent and additive routines)
 *
 * Fixed-point details kept exactly: deltas are divided by the length like `cdq; idiv` (rounding
 * towards zero, a divide error stops the program); z starts at z + 0x8000 and is compared by its
 * top 16 bits; the light accumulator is ((light + 0x8000) << 11) + length - 1 and steps by
 * (dlight << 11) | 0x7ff, so its low 11 bits count the pixels down (bit 0x400 ends the loop) and
 * its top 5 bits are the light level; all arithmetic wraps at 32 bits; shift counts use their
 * low 5 bits like x86. Stippled routines rotate a pattern left by one bit per pixel and draw
 * only when the bit rotated out is 1; some write the rotated pattern back to their argument.
 */
#include "copied_code.h"

/* ---- Shared setup -------------------------------------------------------------------------- */

typedef struct {
    uint32_t a, b;        /* end points, ordered by x */
    uint32_t len;         /* pixels (> 0) */
    uint32_t dst;         /* row offset + 2 * x of the left end point */
    uint32_t z, dz;       /* z accumulator (z + 0x8000) and step */
    uint32_t light, step; /* light accumulator with the pixel counter, and its step */
    uint32_t u, du, v, dv;
} Span;

enum { WITH_Z = 1, WITH_LIGHT = 2, WITH_UV = 4 };

static uint32_t span_div(Cpu *c, uint32_t copy, uint32_t n, uint32_t d) {
    if ((int32_t)d == 0) rt_fatal(c, copy, "divide error");
    int64_t q = (int64_t)(int32_t)n / (int32_t)d;
    if (q != (int32_t)q) rt_fatal(c, copy, "divide error");
    return (uint32_t)q;
}

/* Order the end points, compute the steps. Returns 0 for a span of length 0 (nothing drawn). */
static int span_setup(Cpu *c, uint32_t copy, int with, Span *s) {
    uint32_t a = c->ecx, b = c->edx;
    uint32_t diff = M32(b) - M32(a);
    if (!((int32_t)M32(b) > (int32_t)M32(a))) { /* `sub; jg` compares the two x signed */
        if (diff == 0) return 0;
        uint32_t t = a; a = b; b = t;
        diff = 0u - diff;
    }
    s->a = a; s->b = b; s->len = diff;
    if (with & WITH_Z) {
        s->z = M32(a + 8) + 0x8000u;
        s->dz = span_div(c, copy, M32(b + 8) - M32(a + 8), diff);
    }
    if (with & WITH_LIGHT) {
        s->light = ((M32(a + 0x14) + 0x8000u) << 11) + diff - 1;
        s->step = (span_div(c, copy, M32(b + 0x14) - M32(a + 0x14), diff) << 11) | 0x7ffu;
    }
    if (with & WITH_UV) {
        s->u = M32(a + 0x0c);
        s->du = span_div(c, copy, M32(b + 0x0c) - s->u, diff);
        s->v = M32(a + 0x10);
        s->dv = span_div(c, copy, M32(b + 0x10) - s->v, diff);
    }
    s->dst = M32(c->esp + 4) + 2 * M32(a);
    return 1;
}

static void span_return(Cpu *c, int args) { c->esp += 4 + 4 * (uint32_t)args; }

static uint16_t z16(const Span *s) { return (uint16_t)(s->z >> 16); }
static uint32_t level_offset(uint32_t light) { return (light & 0xf8000000u) >> 17; } /* level * 1024 */
static uint32_t shade_offset(uint32_t light) { return (light & 0xf8000000u) >> 25; } /* level * 4 */
static uint32_t rotate_left(uint32_t x, uint32_t n) { n &= 31; return n ? (x << n) | (x >> (32 - n)) : x; }

/* Texture index: (v >> shift) & mask, plus u's integer part; or (v's integer part << 16) >> shift. */
static uint32_t texel_masked(uint32_t u, uint32_t v, uint8_t shift, uint32_t mask) { return ((v >> (shift & 31)) & mask) + (u >> 16); }
static uint32_t texel_index(uint32_t u, uint32_t v, uint8_t shift) { return ((v & 0xffff0000u) >> (shift & 31)) + (u >> 16); }

/* The stipple pattern at the first pixel: rotated by (dst - 2) / 2 (arithmetic shift). */
static uint32_t stipple_start(const Span *s, uint32_t pattern) {
    return rotate_left(pattern, (uint32_t)((int32_t)(s->dst - 2) >> 1));
}
/* One pixel's bit: rotates the pattern; 1 = draw. */
static int stipple_next(uint32_t *pattern) {
    int bit = (int)(*pattern >> 31);
    *pattern = rotate_left(*pattern, 1);
    return bit;
}

/* ---- Textured and lit (light table) ------------------------------------------------------- */

/* 0x43b6c0: z test and write; texture index with mask. ret 4. */
void span_lit_zwrite(Cpu *c, uint32_t copy) {
    uint32_t z_test = M32(copy + 0x89), z_write = M32(copy + 0x92), mask = M32(copy + 0xa2);
    uint32_t texture = M32(copy + 0xbb), light = M32(copy + 0xd4), frame = M32(copy + 0xe2);
    uint8_t shift = M8(copy + 0x9a);
    Span s;
    if (span_setup(c, copy, WITH_Z | WITH_LIGHT | WITH_UV, &s)) {
        do {
            if (z16(&s) <= M16(s.dst + z_test)) {
                M16(s.dst + z_write) = z16(&s);
                uint8_t t = M8(texel_masked(s.u, s.v, shift, mask) + texture);
                M16(s.dst + 2 + frame) = (uint16_t)M32(level_offset(s.light) + 4u * t + light);
            }
            s.v += s.dv; s.u += s.du; s.z += s.dz; s.light += s.step; s.dst += 2;
        } while (!(s.light & 0x400));
    }
    span_return(c, 1);
}

/* 0x43b7f0: z test only. ret 4. */
void span_lit_ztest(Cpu *c, uint32_t copy) {
    uint32_t z_test = M32(copy + 0x89), mask = M32(copy + 0x9b);
    uint32_t texture = M32(copy + 0xb4), light = M32(copy + 0xcd), frame = M32(copy + 0xdb);
    uint8_t shift = M8(copy + 0x93);
    Span s;
    if (span_setup(c, copy, WITH_Z | WITH_LIGHT | WITH_UV, &s)) {
        do {
            if (z16(&s) <= M16(s.dst + z_test)) {
                uint8_t t = M8(texel_masked(s.u, s.v, shift, mask) + texture);
                M16(s.dst + 2 + frame) = (uint16_t)M32(level_offset(s.light) + 4u * t + light);
            }
            s.v += s.dv; s.u += s.du; s.z += s.dz; s.light += s.step; s.dst += 2;
        } while (!(s.light & 0x400));
    }
    span_return(c, 1);
}

/* 0x43b920: no z. ret 4. */
void span_lit(Cpu *c, uint32_t copy) {
    uint32_t texture = M32(copy + 0x8b), light = M32(copy + 0xa7), frame = M32(copy + 0xae);
    uint8_t shift = M8(copy + 0x7b);
    Span s;
    if (span_setup(c, copy, WITH_LIGHT | WITH_UV, &s)) {
        do {
            uint8_t t = M8(texel_index(s.u, s.v, shift) + texture);
            M16(s.dst + 2 + frame) = (uint16_t)M32(level_offset(s.light) + 4u * t + light);
            s.v += s.dv; s.u += s.du; s.light += s.step; s.dst += 2;
        } while (!(s.light & 0x400));
    }
    span_return(c, 1);
}

/* 0x43bbb0: z test and write, stippled (the rotated pattern goes back to the argument). ret 8. */
void span_lit_zwrite_stipple(Cpu *c, uint32_t copy) {
    uint32_t z_test = M32(copy + 0x9a), z_write = M32(copy + 0xa7), mask = M32(copy + 0xb7);
    uint32_t texture = M32(copy + 0xd0), light = M32(copy + 0xe9), frame = M32(copy + 0xf7);
    uint8_t shift = M8(copy + 0xaf);
    uint32_t slot = c->esp + 8;
    Span s;
    if (span_setup(c, copy, WITH_Z | WITH_LIGHT | WITH_UV, &s)) {
        uint32_t pattern = stipple_start(&s, M32(slot));
        do {
            if (stipple_next(&pattern)) {
                M32(slot) = pattern;
                if (z16(&s) <= M16(s.dst + z_test)) {
                    M16(s.dst + z_write) = z16(&s);
                    uint8_t t = M8(texel_masked(s.u, s.v, shift, mask) + texture);
                    M16(s.dst + 2 + frame) = (uint16_t)M32(level_offset(s.light) + 4u * t + light);
                }
            }
            s.v += s.dv; s.u += s.du; s.z += s.dz; s.light += s.step; s.dst += 2;
        } while (!(s.light & 0x400));
    }
    span_return(c, 2);
}

/* 0x43bd00: z test only, stippled (pattern written back). ret 8. */
void span_lit_ztest_stipple(Cpu *c, uint32_t copy) {
    uint32_t z_test = M32(copy + 0x9a), mask = M32(copy + 0xb0);
    uint32_t texture = M32(copy + 0xc9), light = M32(copy + 0xe2), frame = M32(copy + 0xf0);
    uint8_t shift = M8(copy + 0xa8);
    uint32_t slot = c->esp + 8;
    Span s;
    if (span_setup(c, copy, WITH_Z | WITH_LIGHT | WITH_UV, &s)) {
        uint32_t pattern = stipple_start(&s, M32(slot));
        do {
            if (stipple_next(&pattern)) {
                M32(slot) = pattern;
                if (z16(&s) <= M16(s.dst + z_test)) {
                    uint8_t t = M8(texel_masked(s.u, s.v, shift, mask) + texture);
                    M16(s.dst + 2 + frame) = (uint16_t)M32(level_offset(s.light) + 4u * t + light);
                }
            }
            s.v += s.dv; s.u += s.du; s.z += s.dz; s.light += s.step; s.dst += 2;
        } while (!(s.light & 0x400));
    }
    span_return(c, 2);
}

/* 0x43be40: no z, stippled (pattern written back). ret 8. Its patcher is f_0043d8d0; at
 * 0x43d506 the game applies f_0043d880 (0x43bd00's) to it instead, which would corrupt the
 * copy: the runtime's span_patch.rs runs f_0043d8d0 there instead (with --no-span-patch
 * the safety check stops the program). */
void span_lit_stipple(Cpu *c, uint32_t copy) {
    uint32_t texture = M32(copy + 0xa0), light = M32(copy + 0xbc), frame = M32(copy + 0xc7);
    uint8_t shift = M8(copy + 0x90);
    uint32_t slot = c->esp + 8;
    Span s;
    if (span_setup(c, copy, WITH_LIGHT | WITH_UV, &s)) {
        uint32_t pattern = stipple_start(&s, M32(slot));
        do {
            if (stipple_next(&pattern)) {
                M32(slot) = pattern;
                uint8_t t = M8(texel_index(s.u, s.v, shift) + texture);
                M16(s.dst + 2 + frame) = (uint16_t)M32(level_offset(s.light) + 4u * t + light);
            }
            s.v += s.dv; s.u += s.du; s.light += s.step; s.dst += 2;
        } while (!(s.light & 0x400));
    }
    span_return(c, 2);
}

/* ---- Textured, unlit (palette), with a transparent color key ------------------------------- */

/* 0x43b9e0: z test only. ret 4. */
void span_keyed_ztest(Cpu *c, uint32_t copy) {
    uint32_t z_test = M32(copy + 0x63), texture = M32(copy + 0x8a), palette = M32(copy + 0x9e), frame = M32(copy + 0xa6);
    uint8_t shift = M8(copy + 0x78), key = M8(copy + 0x98);
    Span s;
    if (span_setup(c, copy, WITH_Z | WITH_UV, &s)) {
        uint32_t count = s.len;
        do {
            if (z16(&s) <= M16(s.dst + z_test)) {
                uint8_t t = M8(texel_index(s.u, s.v, shift) + texture);
                if (t != key) M16(s.dst + 2 + frame) = (uint16_t)M32(4u * t + palette);
            }
            s.z += s.dz; s.v += s.dv; s.u += s.du; s.dst += 2;
        } while (--count != 0);
    }
    span_return(c, 1);
}

/* 0x43bf40: z test only, stippled (pattern written back only when the z test passes). ret 8. */
void span_keyed_ztest_stipple(Cpu *c, uint32_t copy) {
    uint32_t z_test = M32(copy + 0x74), texture = M32(copy + 0x9f), palette = M32(copy + 0xb3), frame = M32(copy + 0xbb);
    uint8_t shift = M8(copy + 0x8d), key = M8(copy + 0xad);
    uint32_t slot = c->esp + 8;
    Span s;
    if (span_setup(c, copy, WITH_Z | WITH_UV, &s)) {
        uint32_t count = s.len, pattern = stipple_start(&s, M32(slot));
        do {
            if (stipple_next(&pattern) && z16(&s) <= M16(s.dst + z_test)) {
                M32(slot) = pattern;
                uint8_t t = M8(texel_index(s.u, s.v, shift) + texture);
                if (t != key) M16(s.dst + 2 + frame) = (uint16_t)M32(4u * t + palette);
            }
            s.z += s.dz; s.v += s.dv; s.u += s.du; s.dst += 2;
        } while (--count != 0);
    }
    span_return(c, 2);
}

/* ---- Darkening: a 16-bit table applied to the pixel, as many times as the texel says -------- */

/* 0x43bac0: z test only. ret 4. The texel n (signed byte): nothing if n <= 0, else the table is
 * applied max(1, n - 1) times (`dec cl; jl` then `dec cl; jg`). */
void span_darken_ztest(Cpu *c, uint32_t copy) {
    uint32_t z_test = M32(copy + 0x63), texture = M32(copy + 0x8a), pixels = M32(copy + 0x97);
    uint32_t table = M32(copy + 0x9f), pixels_out = M32(copy + 0xa8);
    uint8_t shift = M8(copy + 0x78);
    Span s;
    if (span_setup(c, copy, WITH_Z | WITH_UV, &s)) {
        uint32_t count = s.len;
        do {
            if (z16(&s) <= M16(s.dst + z_test)) {
                int n = (int8_t)M8(texel_index(s.u, s.v, shift) + texture) - 1;
                if (n >= 0) {
                    do {
                        M16(s.dst + pixels_out) = M16(table + 2u * M16(s.dst + pixels));
                        n -= 1;
                    } while (n > 0);
                }
            }
            s.z += s.dz; s.v += s.dv; s.u += s.du; s.dst += 2;
        } while (--count != 0);
    }
    span_return(c, 1);
}

/* ---- Untextured, shaded (32 colors by light level) ---------------------------------------- */

/* 0x43c050: z test and write; writes before stepping. ret 4. */
void span_shaded_zwrite(Cpu *c, uint32_t copy) {
    uint32_t z_test = M32(copy + 0x6c), z_write = M32(copy + 0x75), shade = M32(copy + 0x8f), frame = M32(copy + 0x9b);
    Span s;
    if (span_setup(c, copy, WITH_Z | WITH_LIGHT, &s)) {
        do {
            if (z16(&s) <= M16(s.dst + z_test)) {
                M16(s.dst + z_write) = z16(&s);
                M16(s.dst + frame) = (uint16_t)M32(shade_offset(s.light) + shade);
            }
            s.z += s.dz; s.light += s.step; s.dst += 2;
        } while (!(s.light & 0x400));
    }
    span_return(c, 1);
}

/* 0x43c120: z test only. ret 4. */
void span_shaded_ztest(Cpu *c, uint32_t copy) {
    uint32_t z_test = M32(copy + 0x6c), shade = M32(copy + 0x8b), frame = M32(copy + 0x97);
    Span s;
    if (span_setup(c, copy, WITH_Z | WITH_LIGHT, &s)) {
        do {
            if (z16(&s) <= M16(s.dst + z_test))
                M16(s.dst + 2 + frame) = (uint16_t)M32(shade_offset(s.light) + shade);
            s.z += s.dz; s.light += s.step; s.dst += 2;
        } while (!(s.light & 0x400));
    }
    span_return(c, 1);
}

/* 0x43c1f0: z test and write, stippled (pattern kept in a register). ret 8. */
void span_shaded_zwrite_stipple(Cpu *c, uint32_t copy) {
    uint32_t z_test = M32(copy + 0x79), z_write = M32(copy + 0x82), shade = M32(copy + 0x9e), frame = M32(copy + 0xaa);
    Span s;
    if (span_setup(c, copy, WITH_Z | WITH_LIGHT, &s)) {
        uint32_t pattern = stipple_start(&s, M32(c->esp + 8));
        do {
            if (stipple_next(&pattern) && z16(&s) <= M16(s.dst + z_test)) {
                M16(s.dst + z_write) = z16(&s);
                M16(s.dst + frame) = (uint16_t)M32(shade_offset(s.light) + shade);
            }
            s.z += s.dz; s.light += s.step; s.dst += 2;
        } while (!(s.light & 0x400));
    }
    span_return(c, 2);
}

/* 0x43c2d0: z test only, stippled. ret 8. */
void span_shaded_ztest_stipple(Cpu *c, uint32_t copy) {
    uint32_t z_test = M32(copy + 0x79), shade = M32(copy + 0x9a), frame = M32(copy + 0xa6);
    Span s;
    if (span_setup(c, copy, WITH_Z | WITH_LIGHT, &s)) {
        uint32_t pattern = stipple_start(&s, M32(c->esp + 8));
        do {
            if (stipple_next(&pattern) && z16(&s) <= M16(s.dst + z_test))
                M16(s.dst + 2 + frame) = (uint16_t)M32(shade_offset(s.light) + shade);
            s.z += s.dz; s.light += s.step; s.dst += 2;
        } while (!(s.light & 0x400));
    }
    span_return(c, 2);
}

/* ---- Blending with the pixels already there ----------------------------------------------- */

/* One channel of the translucent blend (0x43c3b0), in the routine's order of operations:
 * s = texel channel * factor >> 8, masked; result = s - sub + ((top - s) * (pixel channel + add)
 * >> shift), clamped to the mask (unsigned), masked. 32-bit wrap-around throughout. The mask,
 * add, top, sub and shift are the copy's (`translucent_ztest_channels`). */
typedef struct { uint32_t mask, add, top, sub; uint8_t shift; } Blend;
static uint32_t translucent_channel(uint32_t texel, uint32_t pixel, Blend b, uint32_t factor) {
    uint32_t p = (pixel & b.mask) + b.add;
    uint32_t s = (((texel & b.mask) * factor) >> 8) & b.mask;
    uint32_t r = s - b.sub + (((b.top - s) * p) >> (b.shift & 31));
    if (r > b.mask) r = b.mask;
    return r & b.mask;
}

/* The three channels' constants of 0x43c3b0 at the copy: its patcher writes them for the screen's
 * pixel format (the original's own bytes are 555's, with the game's odd values for the last
 * channel: mask 0x7c1f, add 0x7c01, top 0x7c20; for 565 it writes 0xf800 / 0x7e0 / 0x1f, ...).
 * Offsets of the immediates: mask, add, top, sub, shift. */
static const uint16_t translucent_ztest_channels[3][5] = {
    { 0xb2, 0xbe, 0xcc, 0xd5, 0xde },
    { 0xee, 0xfa, 0x108, 0x111, 0x11a },
    { 0x12a, 0x136, 0x144, 0x14d, 0x156 },
};

static Blend translucent_blend(uint32_t copy, int channel) {
    const uint16_t *o = translucent_ztest_channels[channel];
    return (Blend){ M32(copy + o[0]), M32(copy + o[1]), M32(copy + o[2]), M32(copy + o[3]), M8(copy + o[4]) };
}

/* One channel of the additive blend: texel channel * factor >> 8, plus the pixel channel,
 * clamped to the mask (unsigned), masked. */
static uint32_t additive_channel(uint32_t texel, uint32_t pixel, uint32_t mask, uint32_t factor) {
    uint32_t r = (((texel & mask) * factor) >> 8) + (pixel & mask);
    if (r > mask) r = mask;
    return r & mask;
}

/* 0x43c3b0: translucent texture over the pixels (masks patched for the pixel format), z test
 * only. ret 4. */
void span_translucent_ztest(Cpu *c, uint32_t copy) {
    uint32_t z_test = M32(copy + 0x65), texture = M32(copy + 0x91), palette = M32(copy + 0xa4);
    uint32_t pixels = M32(copy + 0xab), pixels_out = M32(copy + 0x16d);
    uint32_t f1 = M32(copy + 0xc4), f2 = M32(copy + 0x100), f3 = M32(copy + 0x13c);
    uint8_t shift = M8(copy + 0x7e), key = M8(copy + 0x9a);
    Blend b1 = translucent_blend(copy, 0), b2 = translucent_blend(copy, 1), b3 = translucent_blend(copy, 2);
    Span s;
    if (span_setup(c, copy, WITH_Z | WITH_UV, &s)) {
        uint32_t count = s.len;
        do {
            if (z16(&s) <= M16(s.dst + z_test)) {
                uint8_t t = M8(texel_index(s.u, s.v, shift) + texture);
                if (t != key) {
                    uint32_t texel = M32(4u * t + palette), pixel = M16(s.dst + pixels);
                    uint32_t r = translucent_channel(texel, pixel, b1, f1);
                    r |= translucent_channel(texel, pixel, b2, f2);
                    r |= translucent_channel(texel, pixel, b3, f3);
                    M16(s.dst + pixels_out) = (uint16_t)r;
                }
            }
            s.u += s.du; s.v += s.dv; s.z += s.dz; s.dst += 2;
        } while (--count != 0);
    }
    span_return(c, 1);
}

/* 0x43c5c0: additive texture over the pixels (masks patched for the pixel format), z test only.
 * ret 4. */
void span_additive_ztest(Cpu *c, uint32_t copy) {
    uint32_t z_test = M32(copy + 0x65), texture = M32(copy + 0x91), palette = M32(copy + 0xa4);
    uint32_t pixels = M32(copy + 0xab), pixels_out = M32(copy + 0x11f);
    uint32_t m1 = M32(copy + 0xb2), m2 = M32(copy + 0xd0), m3 = M32(copy + 0xf2);
    uint32_t f1 = M32(copy + 0xbc), f2 = M32(copy + 0xde), f3 = M32(copy + 0x100);
    uint8_t shift = M8(copy + 0x7e), key = M8(copy + 0x9a);
    Span s;
    if (span_setup(c, copy, WITH_Z | WITH_UV, &s)) {
        uint32_t count = s.len;
        do {
            if (z16(&s) <= M16(s.dst + z_test)) {
                uint8_t t = M8(texel_index(s.u, s.v, shift) + texture);
                if (t != key) {
                    uint32_t texel = M32(4u * t + palette), pixel = M16(s.dst + pixels);
                    uint32_t r = additive_channel(texel, pixel, m1, f1) | additive_channel(texel, pixel, m2, f2);
                    r |= additive_channel(texel, pixel, m3, f3);
                    M16(s.dst + pixels_out) = (uint16_t)r;
                }
            }
            s.u += s.du; s.v += s.dv; s.z += s.dz; s.dst += 2;
        } while (--count != 0);
    }
    span_return(c, 1);
}

/* 0x43c780: additive texture over the pixels, no z. ret 4. */
void span_additive(Cpu *c, uint32_t copy) {
    uint32_t texture = M32(copy + 0x6d), palette = M32(copy + 0x80);
    uint32_t pixels = M32(copy + 0x87), pixels_out = M32(copy + 0xfb);
    uint32_t m1 = M32(copy + 0x8e), m2 = M32(copy + 0xac), m3 = M32(copy + 0xce);
    uint32_t f1 = M32(copy + 0x98), f2 = M32(copy + 0xba), f3 = M32(copy + 0xdc);
    uint8_t shift = M8(copy + 0x5a), key = M8(copy + 0x76);
    Span s;
    if (span_setup(c, copy, WITH_UV, &s)) {
        uint32_t count = s.len;
        do {
            uint8_t t = M8(texel_index(s.u, s.v, shift) + texture);
            if (t != key) {
                uint32_t texel = M32(4u * t + palette), pixel = M16(s.dst + pixels);
                uint32_t r = additive_channel(texel, pixel, m1, f1) | additive_channel(texel, pixel, m2, f2);
                r |= additive_channel(texel, pixel, m3, f3);
                M16(s.dst + pixels_out) = (uint16_t)r;
            }
            s.u += s.du; s.v += s.dv; s.dst += 2;
        } while (--count != 0);
    }
    span_return(c, 1);
}

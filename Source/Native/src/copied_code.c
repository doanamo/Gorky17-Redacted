/* copied_code.c: the game's self-patching routines, as hand-written C.
 *
 * The game copies 20 routines out of .text into fixed buffers in .data, overwrites bytes inside
 * the copies ("patches": loop counts, offsets, masks, shift directions) and calls the copies
 * through pointers. Late-90s speed trick: constants inside instructions instead of variables.
 * A static recompiler can't translate code that only exists at run time, so each routine is
 * written here in C and reads its patched values, which are really its
 * parameters, from the copy in guest memory: `M32(copy + 0x09)` where the original has a
 * constant there.
 *
 * Study: `analyzer code-copies` (Tools/Analysis/Analyzer/src/code_copies.rs, ANALYSIS.md,
 * "Code copied into `.data`"). The table below lists, per routine, where the original
 * is, where the game copies it, its size and the patch spots the study found. The
 * runtime calls rt_copied_code for every call to an address that isn't a recompiled function:
 * if it's one of the buffers, the routine that was copied there runs.
 *
 * Safety check: before running, every byte of the copy outside the known patch spots must still
 * equal the original. Otherwise something we don't know about changed the code (the study found
 * one such path, a game bug at 0x43d506, which the runtime's span_patch.rs fixes; with
 * --no-span-patch it is left as it was), and the program stops with a message instead of
 * running the wrong thing.
 *
 * Calling convention: each routine says where its arguments are. Like the originals, the C
 * leaves ebx, esi, edi, ebp unchanged and pops the return address (and arguments for `ret N`).
 * eax, ecx, edx and the flags are scratch: the callers reload them before use (checked per call
 * site), so their final values are not reproduced.
 */
#include <stdio.h>
#include <string.h>
#include "copied_code.h"

typedef CopiedRun Routine;
typedef struct { uint16_t offset; uint8_t size; } Patch;
typedef struct {
    const char *name;
    uint32_t original; /* in .text */
    uint32_t buffer;   /* where the game copies it */
    uint32_t size;     /* bytes copied */
    Routine run;
    uint8_t patch_count;
    Patch patches[32];
} CopiedRoutine;

/* ---- Pixels for a locked surface (copied by f_0040cba0, called from f_0040d150) ----------
 * f_0040cba0 copies one of three routines into 0x53d100 by color depth (<= 8, <= 16, else 32
 * bits; 24 bits uses none) and patches the same three spots in each:
 *   +0x09  the number of steps (a width / 4)
 *   +0x14  the offset of the row below, for the first source dword (width * 16)
 *   +0x1a  the same for the second source dword (width * 16 + 4)
 * Arguments in registers: ecx = destination, edx = source. f_0040d150 locks a surface (COM
 * method +0x64) and calls the copy once per row.
 * Each step reads two source dwords and the two dwords one row below, adds each pair, then adds
 * the sum shifted right by 8 (so byte 0 holds bytes 0 + 1, byte 2 holds bytes 2 + 3: a 2x2 block
 * of packed values). Byte 0 and the low 4 bits of byte 2 of each sum are indexes into lookup
 * tables that f_0040cc30 fills (0x53d2e4...); the table values are OR'ed into output pixels. */
enum { TABLE_2E4 = 0x53d2e4u, TABLE_2F8 = 0x53d2f8u, TABLE_30C = 0x53d30cu, TABLE_320 = 0x53d320u };

typedef struct { uint32_t low_a, high_a, low_b, high_b; } Sums;

/* One step's four table indexes from the two source dwords at src and the row below. */
static Sums add_two_rows(uint32_t src, uint32_t below_a, uint32_t below_b) {
    uint32_t a = M32(src) + M32(src + below_a);
    uint32_t b = M32(src + 4) + M32(src + below_b);
    a += a >> 8;
    b += b >> 8;
    return (Sums){ a & 0xff, (a >> 16) & 0xf, b & 0xff, (b >> 16) & 0xf };
}

#define TABLE(t, i) M32((t) + 4 * (i))

/* 0x40ca20, color depth <= 8 bits: one output dword per step, OR of four tables. */
static void pixels_8bit(Cpu *c, uint32_t copy) {
    uint32_t steps = M32(copy + 0x09), below_a = M32(copy + 0x14), below_b = M32(copy + 0x1a);
    uint32_t dst = c->ecx, src = c->edx;
    do { /* like `dec ebp; jne`: 0 steps would mean 2^32 */
        Sums s = add_two_rows(src, below_a, below_b);
        M32(dst) = TABLE(TABLE_320, s.low_a) | TABLE(TABLE_30C, s.high_a) | TABLE(TABLE_2F8, s.low_b) | TABLE(TABLE_2E4, s.high_b);
        src += 8;
        dst += 4;
    } while (--steps != 0);
    c->esp += 4;
}

/* 0x40caa0, color depth <= 16 bits: two output dwords per step. */
static void pixels_16bit(Cpu *c, uint32_t copy) {
    uint32_t steps = M32(copy + 0x09), below_a = M32(copy + 0x14), below_b = M32(copy + 0x1a);
    uint32_t dst = c->ecx, src = c->edx;
    /* The shadows' soft edge (render/shadows/penumbra.rs) writes the row itself when it has one. */
    if (rt_shadow_texels(dst, src, steps)) { c->esp += 4; return; }
    do {
        Sums s = add_two_rows(src, below_a, below_b);
        M32(dst) = TABLE(TABLE_320, s.low_a) | TABLE(TABLE_2F8, s.high_a);
        M32(dst + 4) = TABLE(TABLE_320, s.low_b) | TABLE(TABLE_2F8, s.high_b);
        src += 8;
        dst += 8;
    } while (--steps != 0);
    c->esp += 4;
}

/* 0x40cb20, color depth 32 bits: four output dwords per step, one table. */
static void pixels_32bit(Cpu *c, uint32_t copy) {
    uint32_t steps = M32(copy + 0x09), below_a = M32(copy + 0x14), below_b = M32(copy + 0x1a);
    uint32_t dst = c->ecx, src = c->edx;
    do {
        Sums s = add_two_rows(src, below_a, below_b);
        M32(dst) = TABLE(TABLE_320, s.low_a);
        M32(dst + 4) = TABLE(TABLE_320, s.high_a);
        M32(dst + 8) = TABLE(TABLE_320, s.low_b);
        M32(dst + 12) = TABLE(TABLE_320, s.high_b);
        src += 8;
        dst += 16;
    } while (--steps != 0);
    c->esp += 4;
}

/* ---- Cross-fade of two 16-bit images with MMX (copied and patched by f_00481090) ----------
 * 0x480f90, copied to 0x6b4b40 and called from f_00481810 once per row (`call [0x6b4c60]`) when
 * the CPU has MMX (there's a plain fallback at 0x481904 otherwise). cdecl, 5 arguments:
 * destination, source, pixel count, weight A, weight B; plain `ret` (the caller pops).
 * Per pixel and per color channel: mask the channel out of both images, shift it to a fixed
 * place, multiply by the image's weight, shift right, add the two, mask again; OR the three
 * channels together. Image A is at source + an offset, image B at source; four pixels per step.
 * Patched by f_00481090 for the screen's pixel format (565 or 555):
 *   +0x47        the offset of image A (0x96000 = 640 * 480 * 2: one screen further)
 *   per channel  two shifts `psrlw/psllw mm, n` (ModRM byte: right or left; count byte) and two
 *                counts of the `psrlw` after the multiply
 * The masks are data, not code: f_00481090 writes them to 0x6b4b08, 0x6b4b10, 0x6b4b18.
 * The weights become 16-bit lanes the way the routine builds them: x = w | w << 16, lanes
 * x & 0xffff, x >> 16, again x & 0xffff, x >> 16 (the same weight in every lane when w < 0x10000).
 * All 16-bit arithmetic wraps like MMX's; shifts by more than 15 give 0. */
typedef struct { uint32_t mask; uint16_t shift_a, shift_b, after_a, after_b; } FadeChannel;
static const FadeChannel fade_channels[3] = {
    { 0x6b4b18u, 0x66, 0x6a, 0x75, 0x79 },
    { 0x6b4b10u, 0x98, 0x9c, 0xa7, 0xab },
    { 0x6b4b08u, 0xca, 0xce, 0xd9, 0xdd },
};

typedef struct { int left; uint8_t count; } Shift;

/* A patched `psrlw/psllw mmR, n` at copy + at: ModRM 0xD0 + R (right) or 0xF0 + R (left). */
static Shift patched_shift(Cpu *c, uint32_t copy, uint32_t at, uint8_t r) {
    uint8_t modrm = M8(copy + at);
    if (modrm != (0xd0 | r) && modrm != (0xf0 | r)) rt_fatal(c, copy + at, "cross-fade: unexpected patched shift instruction");
    return (Shift){ modrm == (0xf0 | r), M8(copy + at + 1) };
}

static uint16_t shift16(uint16_t v, int left, uint8_t n) {
    if (n > 15) return 0;
    return left ? (uint16_t)(v << n) : (uint16_t)(v >> n);
}

static void cross_fade(Cpu *c, uint32_t copy) {
    uint32_t dst = M32(c->esp + 4), src = M32(c->esp + 8);
    int32_t steps = (int32_t)M32(c->esp + 12) >> 2; /* four pixels per step */
    uint32_t weight_a = M32(c->esp + 16), weight_b = M32(c->esp + 20);
    if (steps > 0) {
        uint32_t image_a = M32(copy + 0x47);
        uint32_t wa = weight_a | weight_a << 16, wb = weight_b | weight_b << 16;
        Shift shift_a[3], shift_b[3];
        uint8_t after_a[3], after_b[3];
        for (int k = 0; k < 3; k++) {
            shift_a[k] = patched_shift(c, copy, fade_channels[k].shift_a, 0);
            shift_b[k] = patched_shift(c, copy, fade_channels[k].shift_b, 1);
            after_a[k] = M8(copy + fade_channels[k].after_a);
            after_b[k] = M8(copy + fade_channels[k].after_b);
        }
        do {
            uint64_t a = M64(src + image_a), b = M64(src), out = 0;
            for (int lane = 0; lane < 4; lane++) {
                uint16_t pa = (uint16_t)(a >> 16 * lane), pb = (uint16_t)(b >> 16 * lane), pixel = 0;
                uint16_t w_a = (uint16_t)(lane & 1 ? wa >> 16 : wa), w_b = (uint16_t)(lane & 1 ? wb >> 16 : wb);
                for (int k = 0; k < 3; k++) {
                    uint16_t mask = (uint16_t)(M64(fade_channels[k].mask) >> 16 * lane);
                    uint16_t x = shift16(pa & mask, shift_a[k].left, shift_a[k].count);
                    uint16_t y = shift16(pb & mask, shift_b[k].left, shift_b[k].count);
                    x = shift16((uint16_t)(x * (uint32_t)w_a), 0, after_a[k]);
                    y = shift16((uint16_t)(y * (uint32_t)w_b), 0, after_b[k]);
                    pixel |= (uint16_t)(x + y) & mask;
                }
                out |= (uint64_t)pixel << 16 * lane;
            }
            M64(dst) = out;
            src += 8;
            dst += 8;
        } while (--steps > 0);
        mmx_emms(c);
    }
    c->esp += 4;
}

#define SURFACE_PATCHES 3, { { 0x09, 4 }, { 0x14, 4 }, { 0x1a, 4 } }
#define FADE_PATCHES 19, { { 0x47, 4 }, { 0x66, 1 }, { 0x67, 1 }, { 0x6a, 1 }, { 0x6b, 1 }, { 0x75, 1 }, { 0x79, 1 }, \
                           { 0x98, 1 }, { 0x99, 1 }, { 0x9c, 1 }, { 0x9d, 1 }, { 0xa7, 1 }, { 0xab, 1 },            \
                           { 0xca, 1 }, { 0xcb, 1 }, { 0xce, 1 }, { 0xcf, 1 }, { 0xd9, 1 }, { 0xdd, 1 } }
static const CopiedRoutine routines[] = {
    { "pixels_8bit",  0x40ca20u, 0x53d100u, 118, pixels_8bit,  SURFACE_PATCHES },
    { "pixels_16bit", 0x40caa0u, 0x53d100u, 122, pixels_16bit, SURFACE_PATCHES },
    { "pixels_32bit", 0x40cb20u, 0x53d100u, 124, pixels_32bit, SURFACE_PATCHES },
    { "cross_fade",   0x480f90u, 0x6b4b40u, 249, cross_fade,   FADE_PATCHES },
    /* The span routines of the software 3D renderer (copied_spans.c), copied by f_0043b500. */
    { "span_lit_zwrite",            0x43b6c0u, 0x63de20u, 297, span_lit_zwrite,            7, { { 0x89, 4 }, { 0x92, 4 }, { 0x9a, 1 }, { 0xa2, 4 }, { 0xbb, 4 }, { 0xd4, 4 }, { 0xe2, 4 } } },
    { "span_lit_ztest",             0x43b7f0u, 0x63dc20u, 290, span_lit_ztest,             6, { { 0x89, 4 }, { 0x93, 1 }, { 0x9b, 4 }, { 0xb4, 4 }, { 0xcd, 4 }, { 0xdb, 4 } } },
    { "span_lit",                   0x43b920u, 0x63da20u, 190, span_lit,                   4, { { 0x7b, 1 }, { 0x8b, 4 }, { 0xa7, 4 }, { 0xae, 4 } } },
    { "span_keyed_ztest",           0x43b9e0u, 0x63d820u, 214, span_keyed_ztest,           6, { { 0x63, 4 }, { 0x78, 1 }, { 0x8a, 4 }, { 0x98, 1 }, { 0x9e, 4 }, { 0xa6, 4 } } },
    { "span_darken_ztest",          0x43bac0u, 0x63d620u, 226, span_darken_ztest,          6, { { 0x63, 4 }, { 0x78, 1 }, { 0x8a, 4 }, { 0x97, 4 }, { 0x9f, 4 }, { 0xa8, 4 } } },
    { "span_lit_zwrite_stipple",    0x43bbb0u, 0x63d420u, 322, span_lit_zwrite_stipple,    7, { { 0x9a, 4 }, { 0xa7, 4 }, { 0xaf, 1 }, { 0xb7, 4 }, { 0xd0, 4 }, { 0xe9, 4 }, { 0xf7, 4 } } },
    { "span_lit_ztest_stipple",     0x43bd00u, 0x63d220u, 314, span_lit_ztest_stipple,     6, { { 0x9a, 4 }, { 0xa8, 1 }, { 0xb0, 4 }, { 0xc9, 4 }, { 0xe2, 4 }, { 0xf0, 4 } } },
    /* Only the spots of its own patcher f_0043d8d0 (the study also lists the four that the game
     * bug at 0x43d506 writes with f_0043d880: changed bytes there stop the program; span_patch.rs
     * runs f_0043d8d0 there instead unless --no-span-patch). */
    { "span_lit_stipple",           0x43be40u, 0x63d020u, 246, span_lit_stipple,           4, { { 0x90, 1 }, { 0xa0, 4 }, { 0xbc, 4 }, { 0xc7, 4 } } },
    { "span_keyed_ztest_stipple",   0x43bf40u, 0x63ce20u, 260, span_keyed_ztest_stipple,   6, { { 0x74, 4 }, { 0x8d, 1 }, { 0x9f, 4 }, { 0xad, 1 }, { 0xb3, 4 }, { 0xbb, 4 } } },
    { "span_shaded_zwrite",         0x43c050u, 0x63cd20u, 202, span_shaded_zwrite,         4, { { 0x6c, 4 }, { 0x75, 4 }, { 0x8f, 4 }, { 0x9b, 4 } } },
    { "span_shaded_ztest",          0x43c120u, 0x63cc20u, 196, span_shaded_ztest,          3, { { 0x6c, 4 }, { 0x8b, 4 }, { 0x97, 4 } } },
    { "span_shaded_zwrite_stipple", 0x43c1f0u, 0x63cb20u, 220, span_shaded_zwrite_stipple, 4, { { 0x79, 4 }, { 0x82, 4 }, { 0x9e, 4 }, { 0xaa, 4 } } },
    { "span_shaded_ztest_stipple",  0x43c2d0u, 0x63ca20u, 213, span_shaded_ztest_stipple,  3, { { 0x79, 4 }, { 0x9a, 4 }, { 0xa6, 4 } } },
    { "span_translucent_ztest",     0x43c3b0u, 0x63c7c0u, 526, span_translucent_ztest,     25, { { 0x65, 4 }, { 0x7e, 1 }, { 0x91, 4 }, { 0x9a, 1 }, { 0xa4, 4 }, { 0xab, 4 }, { 0xb2, 4 }, { 0xbe, 4 }, { 0xc4, 4 }, { 0xcc, 4 }, { 0xd5, 4 }, { 0xde, 1 }, { 0xee, 4 }, { 0xfa, 4 }, { 0x100, 4 }, { 0x108, 4 }, { 0x111, 4 }, { 0x11a, 1 }, { 0x12a, 4 }, { 0x136, 4 }, { 0x13c, 4 }, { 0x144, 4 }, { 0x14d, 4 }, { 0x156, 1 }, { 0x16d, 4 } } },
    { "span_additive_ztest",        0x43c5c0u, 0x63c5c0u, 448, span_additive_ztest,        13, { { 0x65, 4 }, { 0x7e, 1 }, { 0x91, 4 }, { 0x9a, 1 }, { 0xa4, 4 }, { 0xab, 4 }, { 0xb2, 4 }, { 0xbc, 4 }, { 0xd0, 4 }, { 0xde, 4 }, { 0xf2, 4 }, { 0x100, 4 }, { 0x11f, 4 } } },
    { "span_additive",              0x43c780u, 0x63c3c0u, 322, span_additive,              12, { { 0x5a, 1 }, { 0x6d, 4 }, { 0x76, 1 }, { 0x80, 4 }, { 0x87, 4 }, { 0x8e, 4 }, { 0x98, 4 }, { 0xac, 4 }, { 0xba, 4 }, { 0xce, 4 }, { 0xdc, 4 }, { 0xfb, 4 } } },
};
enum { ROUTINES = sizeof routines / sizeof routines[0] };

/* Is every byte of the copy outside the patch spots still the original's? */
static int unchanged(const CopiedRoutine *r, uint32_t copy) {
    for (uint32_t i = 0; i < r->size; i++) {
        int patched = 0;
        for (int p = 0; p < r->patch_count; p++)
            patched |= i >= r->patches[p].offset && i < r->patches[p].offset + r->patches[p].size;
        if (!patched && M8(copy + i) != M8(r->original + i)) return 0;
    }
    return 1;
}

/* The bytes each routine's buffer held when `unchanged` last passed, so a call with the same
 * bytes (the usual case: the shadows' copy runs once per row of every used cell, thousands of
 * times a frame at 1024 x 1024: render/shadows/resolution.rs) needs one memcmp instead of the byte-by-byte
 * check. Any change (a new patch value, or anything else) falls back to that check. */
enum { MAX_COPY = 1024 };
static uint8_t verified[ROUTINES][MAX_COPY];
static uint8_t verified_ok[ROUTINES];

int rt_copied_code(Cpu *c, uint32_t addr) {
    int buffer = 0;
    for (int i = 0; i < ROUTINES; i++) {
        if (routines[i].buffer != addr) continue;
        if (verified_ok[i] && memcmp(verified[i], (const void *)&M8(addr), routines[i].size) == 0) {
            routines[i].run(c, addr);
            return 1;
        }
    }
    for (int i = 0; i < ROUTINES; i++) {
        if (routines[i].buffer != addr) continue;
        buffer = 1;
        if (unchanged(&routines[i], addr)) {
            if (routines[i].size <= MAX_COPY) {
                memcpy(verified[i], (const void *)&M8(addr), routines[i].size);
                verified_ok[i] = 1;
            }
            routines[i].run(c, addr);
            return 1;
        }
        verified_ok[i] = 0;
    }
    if (buffer) rt_fatal(c, addr, "copied code changed outside its known patch spots");
    return 0;
}

void rt_copied_code_print(void) {
    for (int i = 0; i < ROUTINES; i++) {
        const CopiedRoutine *r = &routines[i];
        printf("copy %#x: %u bytes to %#x (%s)\n", r->original, r->size, r->buffer, r->name);
        for (int p = 0; p < r->patch_count; p++)
            printf("  patch +%#x (%u bytes)\n", r->patches[p].offset, r->patches[p].size);
    }
}

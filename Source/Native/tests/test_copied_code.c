/* test_copied_code.c: the hand-written C for code the game copies and patches
 * (Source/Native/src/copied_code.c) against a reference: the recompiler's translation of the
 * original routines with the same patch values written into the exe (TestCopiedCode.sh makes
 * that patched exe in its output folder and translates it into ref.c, linked with this).
 *
 * Usage: test_copied_code <gorky17.exe> <steps> <below_a> <below_b> <image_a> <18 fade bytes> <span set>
 *        test_copied_code --table          (prints the C's table of routines and patch spots)
 *        test_copied_code --span-patches <set>   (the span routines' patch values for that set)
 * The exe is the original: guest memory gets its .text, the copies are made from it and patched
 * with the values given, the way f_0040cba0 and f_00481090 do. For each routine, both versions
 * run on the same random data and registers; the output memory (plus a margin, to catch stray
 * writes), esp and the registers the routine must keep (and for MMX the x87/MMX state) are
 * compared. Then the safety checks: a copy changed outside its patch spots, or a patched shift
 * that isn't one of the two expected instructions, must stop the program (rt_fatal).
 * Prints "ok"/"FAIL" lines; exit code 1 on failure.
 */
#include <setjmp.h>
#include "test_support.h"

uint8_t *mem;

/* References: translated from the patched exe. */
void f_0040ca20(Cpu *c);
void f_0040caa0(Cpu *c);
void f_0040cb20(Cpu *c);
void f_00480f90(Cpu *c);

void rt_dispatch_external(Cpu *c, uint32_t addr) {
    rt_fatal(c, addr, "unexpected call out of a copied routine");
}

static jmp_buf fatal_jump;
static int expect_fatal;
_Noreturn void rt_fatal(Cpu *c, uint32_t addr, const char *what) {
    (void)c;
    if (expect_fatal) longjmp(fatal_jump, 1);
    printf("  FAIL fatal at %#x: %s\n", addr, what);
    exit(1);
}

static int failures;
static void check(const char *what, int good, const char *detail) {
    printf("  %-4s %-50s  %s\n", good ? "ok" : "FAIL", what, detail);
    failures += !good;
}

static void fill(uint32_t addr, uint32_t bytes) { for (uint32_t i = 0; i < bytes; i += 4) M32(addr + i) = rnd(); }

enum { SRC = 0x20000000u, DST_REF = 0x21000000u, DST_C = 0x22000000u, MARGIN = 64 };

/* Did the routine leave the same results? out = bytes to compare at both destinations. */
static void compare(const char *name, const char *scenario, const Cpu *ref, const Cpu *nat, uint32_t ref_dst, uint32_t nat_dst, uint32_t out, int fpu) {
    char what[96], detail[96];
    uint32_t first = out;
    for (uint32_t i = 0; i < out; i++)
        if (M8(ref_dst + i) != M8(nat_dst + i)) { first = i; break; }
    snprintf(what, sizeof what, "%s%s: output memory", name, scenario);
    snprintf(detail, sizeof detail, first == out ? "%u bytes equal" : "first difference at byte %u", first == out ? out : first);
    check(what, first == out, detail);
    snprintf(what, sizeof what, "%s%s: esp, ebx, esi, edi, ebp%s", name, scenario, fpu ? ", x87 state" : "");
    int same = ref->esp == nat->esp && ref->ebx == nat->ebx && ref->esi == nat->esi && ref->edi == nat->edi && ref->ebp == nat->ebp;
    if (fpu) same = same && ref->fpu.top == nat->fpu.top && ref->fpu.full == nat->fpu.full;
    snprintf(detail, sizeof detail, "esp %#x / %#x", ref->esp, nat->esp);
    check(what, same, detail);
}

static Cpu start(void) {
    Cpu c;
    memset(&c, 0, sizeof c);
    c.ebx = 0x11111111u; c.esi = 0x22222222u; c.edi = 0x33333333u; c.ebp = 0x44444444u;
    c.esp = STACK;
    c.fpu.control = 0x27f;
    c.fpu.top = 5; c.fpu.full = 0x60; /* something on the x87 stack: MMX resets it, an early return doesn't */
    return c;
}

/* ---- Pixels for a locked surface (copied by f_0040cba0) ---------------------------------- */
enum { SURFACE = 0x53d100u, TABLES = 0x53d2e4u, TABLES_END = 0x53d720u };
typedef struct { const char *name; uint32_t original, size, bytes_per_step; void (*ref)(Cpu *); } SurfaceCase;
static const SurfaceCase surface_cases[] = {
    { "pixels_8bit",  0x40ca20u, 118, 4,  f_0040ca20 },
    { "pixels_16bit", 0x40caa0u, 122, 8,  f_0040caa0 },
    { "pixels_32bit", 0x40cb20u, 124, 16, f_0040cb20 },
};
static uint32_t steps, below_a, below_b;

static void surface_copy(const SurfaceCase *k) { /* what f_0040cba0 does */
    memcpy(mem + SURFACE, mem + k->original, k->size);
    M32(SURFACE + 0x09) = steps;
    M32(SURFACE + 0x14) = below_a;
    M32(SURFACE + 0x1a) = below_b;
}

static void surface_case(const SurfaceCase *k) {
    char what[64];
    uint32_t out = steps * k->bytes_per_step + MARGIN;
    fill(TABLES, TABLES_END - TABLES);
    fill(SRC, steps * 8 + (below_a > below_b ? below_a : below_b) + 8);
    fill(DST_REF, out);
    memcpy(mem + DST_C, mem + DST_REF, out);

    Cpu ref = start();
    ref.ecx = DST_REF; ref.edx = SRC;
    push32(&ref, 0xdeadbeefu); /* the call's return address */
    k->ref(&ref);

    surface_copy(k);
    Cpu nat = start();
    nat.ecx = DST_C; nat.edx = SRC;
    push32(&nat, 0xdeadbeefu);
    int handled = rt_copied_code(&nat, SURFACE);
    snprintf(what, sizeof what, "%s: runs from the buffer", k->name);
    check(what, handled, "");
    compare(k->name, "", &ref, &nat, DST_REF, DST_C, out, 0);
}

/* ---- Cross-fade (copied and patched by f_00481090) ---------------------------------------- */
enum { FADE = 0x6b4b40u, FADE_ORIGINAL = 0x480f90u, FADE_SIZE = 249, MASKS = 0x6b4b08u };
static const uint8_t fade_offsets[18] = { 0x66, 0x67, 0x6a, 0x6b, 0x75, 0x79, 0x98, 0x99, 0x9c, 0x9d, 0xa7, 0xab,
                                          0xca, 0xcb, 0xce, 0xcf, 0xd9, 0xdd };
static uint32_t image_a;
static uint8_t fade_bytes[18];

static void fade_copy(void) { /* what f_00481090 does */
    memcpy(mem + FADE, mem + FADE_ORIGINAL, FADE_SIZE);
    M32(FADE + 0x47) = image_a;
    for (int i = 0; i < 18; i++) M8(FADE + fade_offsets[i]) = fade_bytes[i];
}

/* Arguments as f_00481810 pushes them: destination, source, pixels, weight A, weight B. */
static void push_fade_args(Cpu *c, uint32_t dst, uint32_t src, uint32_t pixels, uint32_t wa, uint32_t wb) {
    push32(c, wb); push32(c, wa); push32(c, pixels); push32(c, src); push32(c, dst);
    push32(c, 0xdeadbeefu);
}

static void fade_case(const char *scenario, int32_t pixels, uint32_t wa, uint32_t wb, int in_place) {
    char what[64];
    int32_t n = pixels > 0 ? pixels : 0;
    uint32_t out = (uint32_t)n * 2 + MARGIN;
    fill(MASKS, 24);
    fill(SRC, (uint32_t)n * 2 + image_a + 16);
    /* In place: destination = source, so the source must be restored between the two runs. */
    uint32_t ref_dst = in_place ? SRC : DST_REF, nat_dst = in_place ? SRC : DST_C;
    static uint8_t saved[1 << 21];
    uint32_t keep = (uint32_t)n * 2 + image_a + 16;
    if (keep > sizeof saved) keep = sizeof saved;
    memcpy(saved, mem + SRC, keep);
    fill(DST_REF, out);
    memcpy(mem + DST_C, mem + DST_REF, out);

    Cpu ref = start();
    push_fade_args(&ref, ref_dst, SRC, (uint32_t)pixels, wa, wb);
    f_00480f90(&ref);
    static uint8_t ref_result[1 << 21];
    memcpy(ref_result, mem + ref_dst, out);
    if (in_place) memcpy(mem + SRC, saved, keep);

    fade_copy();
    Cpu nat = start();
    push_fade_args(&nat, nat_dst, SRC, (uint32_t)pixels, wa, wb);
    int handled = rt_copied_code(&nat, FADE);
    snprintf(what, sizeof what, "cross_fade%s: runs from the buffer", scenario);
    check(what, handled, "");
    if (in_place) { /* compare against the saved reference result */
        memcpy(mem + DST_REF, ref_result, out);
        compare("cross_fade", scenario, &ref, &nat, DST_REF, nat_dst, out, 1);
    } else {
        compare("cross_fade", scenario, &ref, &nat, ref_dst, nat_dst, out, 1);
    }
}


/* ---- Span routines of the software 3D renderer (copied by f_0043b500) ---------------------
 * Each set of patch values points every base at a region of its own and picks texture size,
 * color key, blend factors and pixel-format masks. TestCopiedCode.sh asks for the values
 * (--span-patches) to write them into the patched exe; the copies get the same values here. */
void f_0043b6c0(Cpu *c); void f_0043b7f0(Cpu *c); void f_0043b920(Cpu *c); void f_0043b9e0(Cpu *c);
void f_0043bac0(Cpu *c); void f_0043bbb0(Cpu *c); void f_0043bd00(Cpu *c); void f_0043be40(Cpu *c);
void f_0043bf40(Cpu *c); void f_0043c050(Cpu *c); void f_0043c120(Cpu *c); void f_0043c1f0(Cpu *c);
void f_0043c2d0(Cpu *c); void f_0043c3b0(Cpu *c); void f_0043c5c0(Cpu *c); void f_0043c780(Cpu *c);

enum { ZBUF = 0x30000000u, FRAME = 0x31000000u, TEXTURE = 0x32000000u, LIGHT = 0x33000000u,
       PALETTE = 0x33100000u, SHADE = 0x33200000u, PIXELS = 0x34000000u, TABLE = 0x35000000u,
       POINTS = 0x36000000u, REGION = 0x20000u };
/* What a patch spot holds: a base (FRAME_2: the frame buffer - 2, for routines that write after
 * stepping), or a parameter. */
typedef enum { K_ZBUF, K_FRAME, K_FRAME_2, K_TEXTURE, K_LIGHT, K_PALETTE, K_SHADE, K_PIXELS, K_TABLE,
               K_SHIFT, K_MASK, K_KEY, K_F1, K_F2, K_F3, K_M1, K_M2, K_M3,
               /* 0x43c3b0's channels: mask, add, top, sub, shift (translucent_ztest_channels) */
               K_TM1, K_TA1, K_TT1, K_TS1, K_TH1, K_TM2, K_TA2, K_TT2, K_TS2, K_TH2, K_TM3, K_TA3, K_TT3, K_TS3, K_TH3 } Kind;
typedef struct { uint16_t offset; uint8_t size; Kind kind; } Spot;
typedef struct { const char *name; uint32_t original, size, buffer; int args; void (*ref)(Cpu *); int spots; Spot spot[32]; } SpanCase;
static const SpanCase span_cases[] = {
    { "span_lit_zwrite", 0x43b6c0u, 297, 0x63de20u, 1, f_0043b6c0, 7, { {0x89,4,K_ZBUF}, {0x92,4,K_ZBUF}, {0x9a,1,K_SHIFT}, {0xa2,4,K_MASK}, {0xbb,4,K_TEXTURE}, {0xd4,4,K_LIGHT}, {0xe2,4,K_FRAME_2} } },
    { "span_lit_ztest", 0x43b7f0u, 290, 0x63dc20u, 1, f_0043b7f0, 6, { {0x89,4,K_ZBUF}, {0x93,1,K_SHIFT}, {0x9b,4,K_MASK}, {0xb4,4,K_TEXTURE}, {0xcd,4,K_LIGHT}, {0xdb,4,K_FRAME_2} } },
    { "span_lit", 0x43b920u, 190, 0x63da20u, 1, f_0043b920, 4, { {0x7b,1,K_SHIFT}, {0x8b,4,K_TEXTURE}, {0xa7,4,K_LIGHT}, {0xae,4,K_FRAME_2} } },
    { "span_keyed_ztest", 0x43b9e0u, 214, 0x63d820u, 1, f_0043b9e0, 6, { {0x63,4,K_ZBUF}, {0x78,1,K_SHIFT}, {0x8a,4,K_TEXTURE}, {0x98,1,K_KEY}, {0x9e,4,K_PALETTE}, {0xa6,4,K_FRAME_2} } },
    { "span_darken_ztest", 0x43bac0u, 226, 0x63d620u, 1, f_0043bac0, 6, { {0x63,4,K_ZBUF}, {0x78,1,K_SHIFT}, {0x8a,4,K_TEXTURE}, {0x97,4,K_PIXELS}, {0x9f,4,K_TABLE}, {0xa8,4,K_PIXELS} } },
    { "span_lit_zwrite_stipple", 0x43bbb0u, 322, 0x63d420u, 2, f_0043bbb0, 7, { {0x9a,4,K_ZBUF}, {0xa7,4,K_ZBUF}, {0xaf,1,K_SHIFT}, {0xb7,4,K_MASK}, {0xd0,4,K_TEXTURE}, {0xe9,4,K_LIGHT}, {0xf7,4,K_FRAME_2} } },
    { "span_lit_ztest_stipple", 0x43bd00u, 314, 0x63d220u, 2, f_0043bd00, 6, { {0x9a,4,K_ZBUF}, {0xa8,1,K_SHIFT}, {0xb0,4,K_MASK}, {0xc9,4,K_TEXTURE}, {0xe2,4,K_LIGHT}, {0xf0,4,K_FRAME_2} } },
    { "span_lit_stipple", 0x43be40u, 246, 0x63d020u, 2, f_0043be40, 4, { {0x90,1,K_SHIFT}, {0xa0,4,K_TEXTURE}, {0xbc,4,K_LIGHT}, {0xc7,4,K_FRAME_2} } },
    { "span_keyed_ztest_stipple", 0x43bf40u, 260, 0x63ce20u, 2, f_0043bf40, 6, { {0x74,4,K_ZBUF}, {0x8d,1,K_SHIFT}, {0x9f,4,K_TEXTURE}, {0xad,1,K_KEY}, {0xb3,4,K_PALETTE}, {0xbb,4,K_FRAME_2} } },
    { "span_shaded_zwrite", 0x43c050u, 202, 0x63cd20u, 1, f_0043c050, 4, { {0x6c,4,K_ZBUF}, {0x75,4,K_ZBUF}, {0x8f,4,K_SHADE}, {0x9b,4,K_FRAME} } },
    { "span_shaded_ztest", 0x43c120u, 196, 0x63cc20u, 1, f_0043c120, 3, { {0x6c,4,K_ZBUF}, {0x8b,4,K_SHADE}, {0x97,4,K_FRAME_2} } },
    { "span_shaded_zwrite_stipple", 0x43c1f0u, 220, 0x63cb20u, 2, f_0043c1f0, 4, { {0x79,4,K_ZBUF}, {0x82,4,K_ZBUF}, {0x9e,4,K_SHADE}, {0xaa,4,K_FRAME} } },
    { "span_shaded_ztest_stipple", 0x43c2d0u, 213, 0x63ca20u, 2, f_0043c2d0, 3, { {0x79,4,K_ZBUF}, {0x9a,4,K_SHADE}, {0xa6,4,K_FRAME_2} } },
    { "span_translucent_ztest", 0x43c3b0u, 526, 0x63c7c0u, 1, f_0043c3b0, 25, { {0x65,4,K_ZBUF}, {0x7e,1,K_SHIFT}, {0x91,4,K_TEXTURE}, {0x9a,1,K_KEY}, {0xa4,4,K_PALETTE}, {0xab,4,K_PIXELS}, {0xb2,4,K_TM1}, {0xbe,4,K_TA1}, {0xc4,4,K_F1}, {0xcc,4,K_TT1}, {0xd5,4,K_TS1}, {0xde,1,K_TH1}, {0xee,4,K_TM2}, {0xfa,4,K_TA2}, {0x100,4,K_F2}, {0x108,4,K_TT2}, {0x111,4,K_TS2}, {0x11a,1,K_TH2}, {0x12a,4,K_TM3}, {0x136,4,K_TA3}, {0x13c,4,K_F3}, {0x144,4,K_TT3}, {0x14d,4,K_TS3}, {0x156,1,K_TH3}, {0x16d,4,K_PIXELS} } },
    { "span_additive_ztest", 0x43c5c0u, 448, 0x63c5c0u, 1, f_0043c5c0, 13, { {0x65,4,K_ZBUF}, {0x7e,1,K_SHIFT}, {0x91,4,K_TEXTURE}, {0x9a,1,K_KEY}, {0xa4,4,K_PALETTE}, {0xab,4,K_PIXELS}, {0xb2,4,K_M1}, {0xbc,4,K_F1}, {0xd0,4,K_M2}, {0xde,4,K_F2}, {0xf2,4,K_M3}, {0x100,4,K_F3}, {0x11f,4,K_PIXELS} } },
    { "span_additive", 0x43c780u, 322, 0x63c3c0u, 1, f_0043c780, 12, { {0x5a,1,K_SHIFT}, {0x6d,4,K_TEXTURE}, {0x76,1,K_KEY}, {0x80,4,K_PALETTE}, {0x87,4,K_PIXELS}, {0x8e,4,K_M1}, {0x98,4,K_F1}, {0xac,4,K_M2}, {0xba,4,K_F2}, {0xce,4,K_M3}, {0xdc,4,K_F3}, {0xfb,4,K_PIXELS} } },
};
enum { SPAN_CASES = sizeof span_cases / sizeof span_cases[0] };

/* The set's parameters: texture width 2^bits (odd sets 256, even sets 64), color key, factors,
 * pixel-format masks (odd sets 555, even sets 565). */
static int span_set;
static uint32_t texture_bits(void) { return span_set % 2 ? 8 : 6; }
static uint32_t spot_value(Kind k) {
    uint32_t bits = texture_bits();
    switch (k) {
    case K_ZBUF: return ZBUF;
    case K_FRAME: return FRAME;
    case K_FRAME_2: return FRAME - 2;
    case K_TEXTURE: return TEXTURE;
    case K_LIGHT: return LIGHT;
    case K_PALETTE: return PALETTE;
    case K_SHADE: return SHADE;
    case K_PIXELS: return PIXELS;
    case K_TABLE: return TABLE;
    case K_SHIFT: return 16 - bits;
    case K_MASK: return ~((1u << bits) - 1);
    case K_KEY: return 0x0eu + (uint32_t)span_set;
    case K_F1: return 0x30u * (uint32_t)span_set + 0x1au;
    case K_F2: return 0xfau;
    case K_F3: return 0x200u - 0x25u * (uint32_t)span_set;
    case K_M1: return span_set % 2 ? 0x7c00u : 0xf800u;
    case K_M2: return span_set % 2 ? 0x3e0u : 0x7e0u;
    case K_M3: return span_set % 2 ? 0x7c1fu : 0xf81fu;
    /* 0x43c3b0's own bytes (555), and what its patcher wrote for a 565 screen (seen in a game
     * drawing with the Software Renderer beside Direct3D on Metal). */
    case K_TM1: return span_set % 2 ? 0x7c00u : 0xf800u;
    case K_TA1: case K_TS1: return span_set % 2 ? 0x400u : 0x800u;
    case K_TT1: return span_set % 2 ? 0x8000u : 0x10000u;
    case K_TH1: return 15;
    case K_TM2: return span_set % 2 ? 0x3e0u : 0x7e0u;
    case K_TA2: case K_TS2: return span_set % 2 ? 0x7c20u : 0x20u;
    case K_TT2: return span_set % 2 ? 0x400u : 0x800u;
    case K_TH2: return 10;
    case K_TM3: return span_set % 2 ? 0x7c1fu : 0x1fu;
    case K_TA3: case K_TS3: return span_set % 2 ? 0x7c01u : 0x1u;
    case K_TT3: return span_set % 2 ? 0x7c20u : 0x20u;
    case K_TH3: return 5;
    }
    return 0;
}

static void span_copy(const SpanCase *k) { /* what f_0043b500 and the patchers do */
    memcpy(mem + k->buffer, mem + k->original, k->size);
    for (int i = 0; i < k->spots; i++) {
        if (k->spot[i].size == 4) M32(k->buffer + k->spot[i].offset) = spot_value(k->spot[i].kind);
        else M8(k->buffer + k->spot[i].offset) = (uint8_t)spot_value(k->spot[i].kind);
    }
}

/* Region contents: depth, pixels, texels (mostly small, sometimes negative as signed bytes, so
 * the color key and the darkening counts come up), tables. */
static void span_fill(void) {
    fill(ZBUF, REGION); fill(FRAME, REGION); fill(PIXELS, REGION);
    for (uint32_t i = 0; i < (1u << 16); i++) M8(TEXTURE + i) = (uint8_t)((rnd() & 0x1f) | ((rnd() & 7) == 0 ? 0x80 : 0));
    M8(TEXTURE + 0x10000) = 0;
    fill(LIGHT, 32 * 1024); fill(PALETTE, 1024); fill(SHADE, 128); fill(TABLE, 0x20000);
}

/* An end point at POINTS + 32 * i: x, z, u, v, light (u and v inside the texture). */
static void span_point(int i, uint32_t x) {
    uint32_t a = POINTS + 32u * (uint32_t)i, size = (1u << texture_bits()) << 16;
    M32(a) = x; M32(a + 8) = rnd(); M32(a + 0xc) = rnd() % size; M32(a + 0x10) = rnd() % size;
    M32(a + 0x14) = rnd() % (32u << 16);
}

static void span_run(const SpanCase *k, const char *scenario, uint32_t x0, uint32_t x1, int swap) {
    char what[96], detail[64];
    uint32_t row = (rnd() % 0x4000) * 2, pattern = rnd();
    span_point(0, x0); span_point(1, x1);
    uint32_t first = POINTS, second = POINTS + 32;
    if (swap) { uint32_t t = first; first = second; second = t; }
    uint64_t saved = rng;
    span_fill();
    Cpu ref = start();
    ref.ecx = first; ref.edx = second;
    if (k->args == 2) push32(&ref, pattern);
    push32(&ref, row); push32(&ref, 0xdeadbeefu);
    uint32_t entry = ref.esp;
    k->ref(&ref);
    static uint8_t got[3][REGION];
    memcpy(got[0], mem + ZBUF, REGION); memcpy(got[1], mem + FRAME, REGION); memcpy(got[2], mem + PIXELS, REGION);
    uint32_t ref_slot = M32(entry + 8);

    rng = saved;
    span_fill();
    span_copy(k);
    Cpu nat = start();
    nat.ecx = first; nat.edx = second;
    if (k->args == 2) push32(&nat, pattern);
    push32(&nat, row); push32(&nat, 0xdeadbeefu);
    int handled = rt_copied_code(&nat, k->buffer);
    snprintf(what, sizeof what, "%s %s: runs from the buffer", k->name, scenario);
    check(what, handled, "");
    const uint32_t bases[3] = { ZBUF, FRAME, PIXELS };
    const char *names[3] = { "z-buffer", "frame", "pixels" };
    int same = 1;
    snprintf(detail, sizeof detail, "z-buffer, frame, pixels equal");
    for (int r = 0; r < 3 && same; r++)
        for (uint32_t i = 0; i < REGION; i++)
            if (M8(bases[r] + i) != got[r][i]) { same = 0; snprintf(detail, sizeof detail, "%s differs at byte %#x", names[r], i); break; }
    snprintf(what, sizeof what, "%s %s: memory", k->name, scenario);
    check(what, same, detail);
    snprintf(what, sizeof what, "%s %s: registers and stack", k->name, scenario);
    int regs = ref.esp == nat.esp && ref.ebx == nat.ebx && ref.esi == nat.esi && ref.edi == nat.edi && ref.ebp == nat.ebp && ref_slot == M32(entry + 8);
    snprintf(detail, sizeof detail, "esp %#x / %#x, slot %#x / %#x", ref.esp, nat.esp, ref_slot, M32(entry + 8));
    check(what, regs, detail);
}

static void span_tests(void) {
    for (int i = 0; i < SPAN_CASES; i++) {
        const SpanCase *k = &span_cases[i];
        uint32_t x = rnd() % 400, len = 1 + rnd() % 200;
        span_run(k, "random", x, x + len, 0);
        x = rnd() % 400; len = 1 + rnd() % 200;
        span_run(k, "swapped", x, x + len, 1);
        span_run(k, "zero length", 100, 100, 0);
        span_run(k, "640 pixels", 0, 640, 0);
    }
}

/* The game bug at 0x43d506: 0x43bd00's patcher (f_0043d880) applied to the 0x43be40 copy. */
static void span_bug_path(void) {
    span_copy(&span_cases[7]);
    const uint16_t spots[6] = { 0x9a, 0xe2, 0xc9, 0xf0, 0xa8, 0xb0 };
    for (int i = 0; i < 6; i++) { if (spots[i] == 0xa8) M8(span_cases[7].buffer + spots[i]) = 8; else M32(span_cases[7].buffer + spots[i]) = ZBUF; }
}

/* For TestCopiedCode.sh: the addresses in the exe and the values of every span patch spot. */
static void span_patches(void) {
    for (int i = 0; i < SPAN_CASES; i++)
        for (int j = 0; j < span_cases[i].spots; j++) {
            const Spot *p = &span_cases[i].spot[j];
            printf("%#x %u %#x\n", span_cases[i].original + p->offset, p->size, p->size == 4 ? spot_value(p->kind) : spot_value(p->kind) & 0xffu);
        }
}

static int stops(void (*prepare)(void), uint32_t buffer, int fade) {
    prepare();
    Cpu c = start();
    if (fade == 2) {
        span_point(0, 10); span_point(1, 50);
        c.ecx = POINTS; c.edx = POINTS + 32;
        push32(&c, rnd()); push32(&c, 0); push32(&c, 0xdeadbeefu);
    } else if (fade) {
        fill(MASKS, 24);
        push_fade_args(&c, DST_C, SRC, 64, 128, 128);
    } else {
        c.ecx = DST_C; c.edx = SRC;
        push32(&c, 0xdeadbeefu);
    }
    int stopped = 0;
    expect_fatal = 1;
    if (setjmp(fatal_jump) == 0) rt_copied_code(&c, buffer);
    else stopped = 1;
    expect_fatal = 0;
    return stopped;
}
static void surface_changed(void) { surface_copy(&surface_cases[0]); M8(SURFACE) ^= 0xff; }
static void fade_changed(void) { fade_copy(); M8(FADE + 0x10) ^= 0xff; }
static void fade_wrong_shift(void) { fade_copy(); M8(FADE + 0x66) = 0xe0; /* psraw: not one of the two */ }

int main(int argc, char **argv) {
    if (argc == 2 && strcmp(argv[1], "--table") == 0) {
        rt_copied_code_print();
        return 0;
    }
    if (argc == 3 && strcmp(argv[1], "--span-patches") == 0) {
        span_set = atoi(argv[2]);
        span_patches();
        return 0;
    }
    if (argc != 25 || !load_exe(argv[1])) {
        fprintf(stderr, "usage: test_copied_code <gorky17.exe> <steps> <below_a> <below_b> <image_a> <18 fade bytes> <span set>\n");
        return 2;
    }
    span_set = atoi(argv[24]);
    steps = (uint32_t)strtoul(argv[2], NULL, 0);
    below_a = (uint32_t)strtoul(argv[3], NULL, 0);
    below_b = (uint32_t)strtoul(argv[4], NULL, 0);
    image_a = (uint32_t)strtoul(argv[5], NULL, 0);
    for (int i = 0; i < 18; i++) fade_bytes[i] = (uint8_t)strtoul(argv[6 + i], NULL, 16);
    printf("patch values: steps %u, below_a %#x, below_b %#x; image_a %#x\n", steps, below_a, below_b, image_a);

    for (size_t i = 0; i < sizeof surface_cases / sizeof surface_cases[0]; i++) surface_case(&surface_cases[i]);

    fade_case(" 640 pixels", 640, 160, 96, 0);
    fade_case(" 64 pixels, random weights", 64, rnd(), rnd(), 0);
    fade_case(" 7 pixels (one step)", 7, 200, 56, 0);
    fade_case(" 3 pixels (no step)", 3, 128, 128, 0);
    fade_case(" -8 pixels (no step)", -8, 128, 128, 0);
    fade_case(" in place", 64, 77, 179, 1);

    span_tests();

    check("safety: changed surface copy stops", stops(surface_changed, SURFACE, 0), "");
    check("safety: the game bug at 0x43d506 stops", stops(span_bug_path, span_cases[7].buffer, 2), "");
    check("safety: changed cross-fade copy stops", stops(fade_changed, FADE, 1), "");
    check("safety: unexpected patched shift stops", stops(fade_wrong_shift, FADE, 1), "");
    Cpu d = start();
    check("not a buffer: left to the runtime", rt_copied_code(&d, SURFACE + 4) == 0, "");
    return failures != 0;
}

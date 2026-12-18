/* test_generated_code.c: the hand-written C for the pixel converters the game generates at run
 * time (Source/Native/src/generated_code.c), against the game's own generator.
 *
 * The generator, pixel_converter_generate (f_0043fae0) and the helpers that write its templates,
 * is the recompiler's translation of the original (TestRuntime.sh translates them into ref.c,
 * linked with this). So the bytes the C reads are the bytes the game writes. For many random
 * pairs of pixel formats (every source kind: 1-4 bytes per pixel and palette; every destination
 * size; zero and non-zero masks, both shift directions, constants), the generator writes a
 * converter, the C runs it on random pixels, and the result must equal a reference computed
 * straight from the two format descriptions (not from the bytes). Also checked: the registers
 * the converter keeps, the stack, no writes outside the row, count 0, identical formats (the
 * game's ready-made copy functions, no generated code), that a changed byte stops the program,
 * and the 8-bit colours rt_generated_code_wide reads for the two 8-bit-to-565 converters the
 * game uses (JPEG rows, texture palettes), none for any other.
 *
 * Format description (40 dwords, what the generator reads): [0] bytes per pixel, [1] the value
 * the output starts from, [2] a palette's address (source only; 0 if none), four channels with
 * (shift, mask) at [5,6], [9,10], [13,14], [17,18], and [19] the fourth channel's constant.
 * Usage: test_generated_code      Prints "ok"/"FAIL" lines; exit code 1 on failure.
 */
#include <setjmp.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include "guest.h"

uint8_t *mem;
void f_0043fae0(Cpu *c);

void rt_dispatch_external(Cpu *c, uint32_t addr) { rt_fatal(c, addr, "unexpected call out of the generator"); }
void rt_entered(Cpu *c, uint32_t function) { (void)c; (void)function; }
int rt_replaced(Cpu *c, uint32_t function) { (void)c; (void)function; return 0; }
uint32_t rt_frame_extra(void) { return 0; }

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

static uint64_t rng = 0x853c49e6748fea9bu;
static uint32_t rnd(void) { rng ^= rng << 13; rng ^= rng >> 7; rng ^= rng << 17; return (uint32_t)rng; }

enum {
    STACK = 0x00200000u, BUFFER = 0x00180000u, DST_FORMAT = 0x10000000u, SRC_FORMAT = 0x10001000u,
    PALETTE = 0x10002000u, SRC = 0x20000000u, DST = 0x21000000u, MARGIN = 64, MAX_COUNT = 700,
};
static const int SHIFT[4] = { 5, 9, 13, 17 }, MASK[4] = { 6, 10, 14, 18 };

/* The generator: thiscall, ecx = the buffer, then the destination and source formats (ret 8). */
static uint32_t generate(Cpu *c) {
    c->esp = STACK;
    c->ecx = BUFFER;
    c->esp -= 4; M32(c->esp) = SRC_FORMAT;
    c->esp -= 4; M32(c->esp) = DST_FORMAT;
    c->esp -= 4; M32(c->esp) = 0xdeadbeef;
    f_0043fae0(c);
    return c->eax;
}

/* Shifts as the CPU does them: the generator writes the shift as one byte and the CPU uses its
 * low 5 bits. A source shift < 0 shifts left, a destination shift < 0 shifts right. */
static uint32_t shift_by(uint32_t v, uint32_t s, int left) { uint32_t n = (uint8_t)s & 31; return left ? v << n : v >> n; }

/* The reference: one pixel from the descriptions. ebx carries the bytes a short load leaves. */
static uint32_t reference_pixel(const uint32_t *d, const uint32_t *s, uint32_t *ebx, uint32_t at) {
    switch (s[0]) {
    case 1: *ebx = (*ebx & ~0xffu) | M8(at); break;
    case 2: *ebx = (*ebx & ~0xffffu) | M16(at); break;
    case 3: *ebx = ((*ebx >> 16) & 0xff) << 24 | (uint32_t)M8(at + 2) << 16 | (uint32_t)M8(at + 1) << 8 | M8(at); break;
    default: *ebx = M32(at); break;
    }
    if (s[2]) *ebx = M32(s[2] + 4 * M8(at));
    uint32_t out = d[1];
    for (int k = 0; k < 4; k++) {
        if (!d[MASK[k]]) continue;
        uint32_t v;
        if (s[2]) v = k < 3 ? (*ebx & 0xffu << 8 * k) >> 8 * k : d[19];
        else if (!s[MASK[k]]) v = k == 3 ? d[19] : 0;
        else v = s[SHIFT[k]] ? shift_by(*ebx & s[MASK[k]], s[SHIFT[k]], (int32_t)s[SHIFT[k]] < 0) : *ebx & s[MASK[k]];
        if (d[SHIFT[k]]) v = shift_by(v, d[SHIFT[k]], (int32_t)d[SHIFT[k]] >= 0);
        out |= v & d[MASK[k]];
    }
    return out;
}

static uint32_t random_shift(void) { return rnd() % 4 == 0 ? 0 : (uint32_t)((int32_t)(rnd() % 63) - 31); }
static uint32_t random_mask(void) { return rnd() % 5 == 0 ? 0 : rnd() & rnd(); }

static void random_formats(int source_kind, int destination_bytes) {
    for (int i = 0; i < 40; i++) { M32(DST_FORMAT + 4 * i) = 0; M32(SRC_FORMAT + 4 * i) = 0; }
    M32(DST_FORMAT) = (uint32_t)destination_bytes;
    M32(DST_FORMAT + 4) = rnd() % 3 == 0 ? rnd() : 0;
    M32(DST_FORMAT + 4 * 19) = rnd();
    M32(SRC_FORMAT) = source_kind ? (uint32_t)source_kind : 1;
    M32(SRC_FORMAT + 8) = source_kind ? 0 : PALETTE;
    for (int k = 0; k < 4; k++) {
        M32(DST_FORMAT + 4 * SHIFT[k]) = random_shift();
        M32(DST_FORMAT + 4 * MASK[k]) = random_mask();
        M32(SRC_FORMAT + 4 * SHIFT[k]) = random_shift();
        M32(SRC_FORMAT + 4 * MASK[k]) = random_mask();
    }
}

/* Runs the converter at BUFFER through the C and compares with the reference. */
static int run_case(uint32_t count, char *why, size_t why_size) {
    uint32_t d[40], s[40];
    for (int i = 0; i < 40; i++) { d[i] = M32(DST_FORMAT + 4 * i); s[i] = M32(SRC_FORMAT + 4 * i); }
    uint32_t sb = s[2] ? 1 : s[0], db = d[0];
    for (uint32_t i = 0; i < MAX_COUNT * 4 + 2 * MARGIN; i += 4) { M32(SRC + i) = rnd(); M32(DST + i) = rnd(); }
    static uint8_t before[MAX_COUNT * 4 + 2 * MARGIN];
    memcpy(before, &M8(DST), sizeof before);

    Cpu c = { 0 };
    c.eax = rnd(); c.ebx = rnd(); c.ecx = rnd(); c.edx = rnd(); c.esi = rnd(); c.edi = rnd(); c.ebp = rnd();
    Cpu kept = c;
    c.esp = STACK;
    c.esp -= 4; M32(c.esp) = count;
    c.esp -= 4; M32(c.esp) = SRC;
    c.esp -= 4; M32(c.esp) = DST + MARGIN;
    c.esp -= 4; M32(c.esp) = 0xdeadbeef;
    if (!rt_generated_code(&c, BUFFER)) { snprintf(why, why_size, "not recognized"); return 0; }

    uint32_t ebx = kept.ebx;
    for (uint32_t i = 0; i < count; i++) {
        uint32_t want = reference_pixel(d, s, &ebx, SRC + i * sb), at = DST + MARGIN + i * db;
        uint32_t got = db == 1 ? M8(at) : db == 2 ? M16(at) : db == 3 ? (M32(at) & 0xffffff) : M32(at);
        uint32_t keep = db == 4 ? 0xffffffffu : (1u << 8 * db) - 1;
        if (got != (want & keep)) { snprintf(why, why_size, "pixel %u: %#x, want %#x", i, got, want & keep); return 0; }
    }
    for (uint32_t i = 0; i < sizeof before; i++)
        if ((i < MARGIN || i >= MARGIN + count * db) && M8(DST + i) != before[i]) { snprintf(why, why_size, "write outside the row at %u", i); return 0; }
    if (c.ebx != kept.ebx || c.esi != kept.esi || c.edi != kept.edi || c.ebp != kept.ebp) { snprintf(why, why_size, "a kept register changed"); return 0; }
    if (c.esp != STACK - 12) { snprintf(why, why_size, "esp %#x", c.esp); return 0; }
    return 1;
}

int main(void) {
    mem = mmap(NULL, 1ull << 32, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANON, -1, 0);
    if (mem == MAP_FAILED) { perror("mmap"); return 1; }
    for (uint32_t i = 0; i < 256; i++) M32(PALETTE + 4 * i) = rnd();
    char detail[160], why[120];

    /* Random formats: every source kind (0 = palette) with every destination size. */
    int cases = 0, bad = 0, generated = 0;
    why[0] = 0;
    for (int round = 0; round < 100; round++)
        for (int source_kind = 0; source_kind <= 4; source_kind++)
            for (int destination_bytes = 1; destination_bytes <= 4; destination_bytes++) {
                random_formats(source_kind, destination_bytes);
                Cpu g = { 0 };
                uint32_t f = generate(&g);
                if (f != BUFFER || g.esp != STACK) { bad++; snprintf(why, sizeof why, "generator returned %#x, esp %#x", f, g.esp); continue; }
                generated++;
                char w[120];
                if (!run_case(1 + rnd() % MAX_COUNT, w, sizeof w)) { if (!bad++) snprintf(why, sizeof why, "%s", w); }
                cases++;
            }
    snprintf(detail, sizeof detail, "%d converters, %s", generated, bad ? why : "all pixels equal");
    check("random formats: C equals the reference", bad == 0 && cases == 2000, detail);

    /* The two formats the game uses for its JPEG and BMP pictures (traced in TestRuntime), here
     * as 24-bit RGB to 16-bit 565: pure 0-255 ramps must give the 565 values. */
    random_formats(3, 2);
    for (int k = 0; k < 4; k++) { M32(DST_FORMAT + 4 * SHIFT[k]) = 0; M32(DST_FORMAT + 4 * MASK[k]) = 0; M32(SRC_FORMAT + 4 * SHIFT[k]) = 0; M32(SRC_FORMAT + 4 * MASK[k]) = 0; }
    M32(DST_FORMAT + 4) = 0;
    M32(SRC_FORMAT + 4 * 6) = 0xff0000; M32(SRC_FORMAT + 4 * 5) = 16; M32(DST_FORMAT + 4 * 6) = 0xf800; M32(DST_FORMAT + 4 * 5) = 8;
    M32(SRC_FORMAT + 4 * 10) = 0xff00; M32(SRC_FORMAT + 4 * 9) = 8; M32(DST_FORMAT + 4 * 10) = 0x7e0; M32(DST_FORMAT + 4 * 9) = 3;
    M32(SRC_FORMAT + 4 * 14) = 0xff; M32(SRC_FORMAT + 4 * 13) = 0; M32(DST_FORMAT + 4 * 14) = 0x1f; M32(DST_FORMAT + 4 * 13) = (uint32_t)-29;
    { Cpu g = { 0 }; generate(&g); }
    for (uint32_t i = 0; i < 256; i++) { M8(SRC + 3 * i) = (uint8_t)i; M8(SRC + 3 * i + 1) = (uint8_t)i; M8(SRC + 3 * i + 2) = (uint8_t)i; }
    {
        Cpu c = { 0 };
        c.esp = STACK - 16; M32(c.esp + 4) = DST; M32(c.esp + 8) = SRC; M32(c.esp + 12) = 256;
        rt_generated_code(&c, BUFFER);
        int good = 1;
        for (uint32_t i = 0; i < 256; i++) good &= M16(DST + 2 * i) == (uint16_t)((i >> 3) << 11 | (i >> 2) << 5 | (i >> 3));
        check("24-bit grey ramp to 565", good, "256 pixels");
        uint32_t wide[256], destination = 0;
        c.esp = STACK - 16;
        int n = rt_generated_code_wide(&c, BUFFER, &destination, wide, 256);
        good = n == 256 && destination == DST;
        for (int i = 0; i < n; i++) good &= wide[i] == (uint32_t)i * 0x010101u;
        check("24-bit rows' 8-bit colours", good, "256 pixels");
    }

    /* The textures' palettes (traced in TestRuntime): 4-byte entries, red in the low byte, to
     * 565. The 8-bit colours are the entries' bytes, and narrowed they give the converter's. */
    random_formats(0, 2);
    for (int k = 0; k < 4; k++) { M32(DST_FORMAT + 4 * SHIFT[k]) = 0; M32(DST_FORMAT + 4 * MASK[k]) = 0; }
    M32(DST_FORMAT + 4) = 0;
    M32(DST_FORMAT + 4 * 6) = 0xf800; M32(DST_FORMAT + 4 * 5) = 8;
    M32(DST_FORMAT + 4 * 10) = 0x7e0; M32(DST_FORMAT + 4 * 9) = 3;
    M32(DST_FORMAT + 4 * 14) = 0x1f; M32(DST_FORMAT + 4 * 13) = (uint32_t)-29;
    { Cpu g = { 0 }; generate(&g); }
    for (uint32_t i = 0; i < 256; i++) { M32(PALETTE + 4 * i) = rnd() & 0xffffff; M8(SRC + i) = (uint8_t)(255 - i); }
    {
        Cpu c = { 0 };
        c.esp = STACK - 16; M32(c.esp + 4) = DST; M32(c.esp + 8) = SRC; M32(c.esp + 12) = 256;
        uint32_t wide[256], destination = 0;
        int n = rt_generated_code_wide(&c, BUFFER, &destination, wide, 256);
        rt_generated_code(&c, BUFFER);
        int good = n == 256 && destination == DST;
        char found[96];
        snprintf(found, sizeof found, "256 pixels (%d, at %#x)", n, destination);
        for (int i = 0; i < n; i++) {
            uint32_t e = M32(PALETTE + 4 * (255 - (uint32_t)i)), r = e & 0xff, g = e >> 8 & 0xff, b = e >> 16 & 0xff;
            int same = wide[i] == (r << 16 | g << 8 | b) && M16(DST + 2 * i) == (uint16_t)((r >> 3) << 11 | (g >> 2) << 5 | (b >> 3));
            if (!same && good) snprintf(found, sizeof found, "pixel %d: %#x and %#x, entry %#x", i, wide[i], M16(DST + 2 * i), e);
            good &= same;
        }
        check("palette rows' 8-bit colours", good, found);
    }
    /* Any other converter has none. */
    {
        int none = 1;
        for (int i = 0; i < 50; i++) {
            random_formats(1 + (int)(rnd() % 4), 1 + (int)(rnd() % 4));
            Cpu g = { 0 };
            if (generate(&g) != BUFFER) continue;
            Cpu c = { 0 };
            c.esp = STACK - 16; M32(c.esp + 4) = DST; M32(c.esp + 8) = SRC; M32(c.esp + 12) = 8;
            uint32_t wide[8], destination;
            none &= rt_generated_code_wide(&c, BUFFER, &destination, wide, 8) == 0;
        }
        check("other converters: no 8-bit colours", none, "50 formats");
    }

    /* count 0: nothing written (the generated jz over the loop). */
    random_formats(4, 4);
    { Cpu g = { 0 }; generate(&g); }
    int zero_ok = run_case(0, why, sizeof why);
    check("count 0 writes nothing", zero_ok, zero_ok ? "" : why);

    /* Identical formats: the game's ready-made copy functions for 1-4 bytes per pixel. */
    static const uint32_t copies[5] = { 0, 0x440346, 0x4403ad, 0x440414, 0x440448 };
    int same = 1;
    for (int b = 1; b <= 4; b++) {
        random_formats(b, b);
        memcpy(&M8(SRC_FORMAT), &M8(DST_FORMAT), 160);
        Cpu g = { 0 };
        same &= generate(&g) == copies[b];
    }
    check("identical formats: the game's copy functions", same, "0x440346 0x4403ad 0x440414 0x440448");

    /* Safety: a changed template byte stops the program (bytes 17-25: the jump over the loop,
     * push ebx, the 2-byte load, mov edx; and the 7-byte loop end and epilogue). A change in the
     * first 17 bytes makes it no converter at all (returns 0; the runtime then stops with its
     * "neither game code nor a Windows function" message). */
    random_formats(2, 2);
    { Cpu g = { 0 }; generate(&g); }
    uint32_t length = 19;
    while (length < 200 && !(M8(BUFFER + length) == 0x49 && M8(BUFFER + length + 1) == 0x75 && M8(BUFFER + length + 6) == 0xc3)) length++;
    length += 7;
    int caught = 0, tried = 0, ignored = 0;
    for (uint32_t at = 0; at < length; at++) {
        if (!(at <= 25 || at >= length - 7)) continue;
        uint8_t keep = M8(BUFFER + at);
        M8(BUFFER + at) = (uint8_t)(keep ^ 0x5a);
        Cpu c = { 0 };
        c.esp = STACK - 16; M32(c.esp + 4) = DST; M32(c.esp + 8) = SRC; M32(c.esp + 12) = 1;
        expect_fatal = 1;
        int result = setjmp(fatal_jump) ? -1 : rt_generated_code(&c, BUFFER);
        expect_fatal = 0;
        M8(BUFFER + at) = keep;
        if (at < 17) ignored += result == 0;
        else { tried++; caught += result == -1; }
    }
    snprintf(detail, sizeof detail, "%d of %d stop it; %d of 17 prologue changes not taken", caught, tried, ignored);
    check("changed converter bytes stop the program", caught == tried && tried == 16 && ignored == 17, detail);
    M8(BUFFER) = 0x90;
    Cpu other = { 0 };
    check("other code is not taken", rt_generated_code(&other, BUFFER) == 0, "returns 0");

    printf("%s\n", failures ? "FAILED" : "all ok");
    return failures != 0;
}

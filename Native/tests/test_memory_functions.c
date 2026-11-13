/* test_memory_functions.c: the game's own memset, memcpy and memmove (from its copy of
 * Microsoft's C runtime) against the Mac's, linked against the whole recompiled game.
 *
 * These are the game's main users of string instructions: `rep stosd` and `rep movsd` for the
 * bulk, hand-written jump tables for the 0-3 leftover bytes, and for memmove's overlapping
 * backward copy `std` + `rep movsd` (the direction flag set). Random sizes, alignments and
 * overlaps exercise every path; the whole area around the destination is compared, so writing
 * one byte too many is caught too.
 * Prints "ok"/"FAIL" lines; exit code 1 on any mismatch.
 *
 * Usage: test_memory_functions <gorky17.exe>
 */
#include "test_support.h"

uint8_t *mem;

void rt_dispatch_external(Cpu *c, uint32_t addr) { rt_fatal(c, addr, "unexpected call outside the game"); }
_Noreturn void rt_fatal(Cpu *c, uint32_t addr, const char *what) {
    (void)c;
    fprintf(stderr, "rt_fatal at 0x%x: %s\n", addr, what);
    exit(2);
}

enum { AREA = 1024, N = 20000 };
static const uint32_t BUF = 0x10000000; /* guest area; the host copy below mirrors it */
static uint8_t host[AREA];

static void fill_random(void) {
    for (int i = 0; i < AREA; i++) host[i] = (uint8_t)rnd();
    memcpy(&M8(BUF), host, AREA);
}
static int same(void) { return memcmp(&M8(BUF), host, AREA) == 0; }

/* A size that hits every path: small (only the byte tables), medium, and large (rep). */
static uint32_t random_size(void) {
    switch (rnd() % 3) {
    case 0: return rnd() % 8;
    case 1: return rnd() % 64;
    default: return rnd() % 400;
    }
}

int main(int argc, char **argv) {
    if (argc != 2) { fprintf(stderr, "usage: %s <gorky17.exe>\n", argv[0]); return 2; }
    if (!load_exe(argv[1])) return 1;
    int bad;

    /* memset(dest, value, n) -> dest */
    bad = 0;
    for (int i = 0; i < N; i++) {
        fill_random();
        uint32_t off = 16 + rnd() % 64, n = random_size(), v = rnd() % 4 ? rnd() & 0xff : rnd();
        memset(host + off, (int)v, n);
        if (call_at(0x4f9330, 0, 3, (uint32_t[]){BUF + off, v, n}) != BUF + off || !same()) bad++;
    }
    report("memset (0x4f9330)", bad, N);

    /* memcpy(dest, src, n) -> dest, areas apart */
    bad = 0;
    for (int i = 0; i < N; i++) {
        fill_random();
        uint32_t src = 16 + rnd() % 64, dst = 512 + rnd() % 64, n = random_size();
        memcpy(host + dst, host + src, n);
        if (call_at(0x4f6a90, 0, 3, (uint32_t[]){BUF + dst, BUF + src, n}) != BUF + dst || !same()) bad++;
    }
    report("memcpy (0x4f6a90)", bad, N);

    /* memmove(dest, src, n) -> dest, areas overlapping in both directions (dest after src
     * needs the backward copy with the direction flag set) */
    bad = 0;
    int backward = 0;
    for (int i = 0; i < N; i++) {
        fill_random();
        uint32_t src = 200 + rnd() % 64, n = random_size(), dst = src + rnd() % 81 - 40;
        backward += dst > src && dst < src + n;
        memmove(host + dst, host + src, n);
        if (call_at(0x4f95d0, 0, 3, (uint32_t[]){BUF + dst, BUF + src, n}) != BUF + dst || !same()) bad++;
        if (cpu.df != 0) bad++; /* the function must leave the direction flag clear */
    }
    report("memmove (0x4f95d0)", bad, N);
    report("memmove: backward copies tested", backward < N / 10, backward);

    report("stack after every call", bad_stack, 0);
    printf("%s\n", failures ? "test_memory_functions: FAILED" : "test_memory_functions: all checks ok");
    return failures != 0;
}

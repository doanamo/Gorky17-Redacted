/* test_library_functions.c: runs C library functions translated from gorky17.exe and compares
 * them with the Mac's own C library.
 *
 * The game contains its own copy of Microsoft's C runtime (strlen, strcmp, 64-bit division...).
 * These are hand-optimized integer code with loops, branches and bit tricks, so they test the
 * translation of instructions, flags and jumps together. Each test calls the translated function
 * the way x86 code would (arguments and return address on the guest stack) on thousands of
 * random inputs, and checks the result and the stack pointer afterwards.
 * Prints "ok"/"FAIL" lines; exit code 1 on any mismatch.
 */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include "guest.h"

uint8_t *mem;

void dispatch(Cpu *c, uint32_t addr) { rt_fatal(c, addr, "dispatch is not available in this test"); }
_Noreturn void rt_fatal(Cpu *c, uint32_t addr, const char *what) {
    (void)c;
    fprintf(stderr, "rt_fatal at 0x%x: %s\n", addr, what);
    exit(2);
}

void f_004f6e00(Cpu *c); /* strncpy  */
void f_004f6fc0(Cpu *c); /* strchr   */
void f_004f72b0(Cpu *c); /* memchr   */
void f_004f9990(Cpu *c); /* strcmp   */
void f_004fb0d0(Cpu *c); /* strlen   */
void f_004fca60(Cpu *c); /* __aulldiv: unsigned 64-bit division  (stdcall) */
void f_004fcad0(Cpu *c); /* __allmul:  64-bit multiplication     (stdcall) */
void f_00500d10(Cpu *c); /* __aullrem: unsigned 64-bit remainder (stdcall) */
void f_00501740(Cpu *c); /* __allshl:  edx:eax << cl             (registers) */

static Cpu cpu;
static const uint32_t STACK = 0x00200000;          /* guest stack top */
static const uint32_t STRINGS = 0x10000000;        /* guest buffers for strings */
static int failures, bad_stack;

/* Call like x86 code: push the arguments right to left, push a return address, call.
 * `callee_pops` says whether the function removes its arguments (stdcall) or not (cdecl). */
static uint32_t call(void (*fn)(Cpu *), int callee_pops, int n, const uint32_t *args) {
    Cpu *c = &cpu;
    c->esp = STACK;
    for (int i = n - 1; i >= 0; i--) push32(c, args[i]);
    push32(c, 0xdeadbeef);
    fn(c);
    uint32_t expected = callee_pops ? STACK : STACK - 4u * (uint32_t)n;
    if (c->esp != expected) bad_stack++;
    return c->eax;
}

/* A random string at a random (often unaligned) guest address; the same bytes on the host. */
static uint64_t rng = 0x2545f4914f6cdd1du;
static uint32_t rnd(void) { rng ^= rng << 13; rng ^= rng >> 7; rng ^= rng << 17; return (uint32_t)rng; }
static uint32_t random_string(uint32_t slot, char *host, int max) {
    int len = (int)(rnd() % (uint32_t)max);
    for (int i = 0; i < len; i++) host[i] = (char)(rnd() % 4 ? 'a' + rnd() % 4 : 1 + rnd() % 255);
    host[len] = 0;
    uint32_t g = STRINGS + slot * 0x1000 + rnd() % 8; /* misaligned starts test the 4-byte tricks */
    memcpy(&M8(g), host, (size_t)len + 1);
    return g;
}

static void report(const char *name, int bad, int cases) {
    printf("  %-4s %-9s %d cases\n", bad ? "FAIL" : "ok", name, cases);
    failures += bad != 0;
}

static int sign(int x) { return (x > 0) - (x < 0); }

int main(void) {
    mem = mmap(NULL, 1ull << 32, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANON, -1, 0);
    if (mem == MAP_FAILED) { perror("mmap"); return 1; }
    enum { N = 20000 };
    char a[80] = {0}, b[80] = {0};
    int bad;

    bad = 0;
    for (int i = 0; i < N; i++) {
        uint32_t g = random_string(0, a, 70);
        if (call(f_004fb0d0, 0, 1, (uint32_t[]){g}) != strlen(a)) bad++;
    }
    report("strlen", bad, N);

    bad = 0;
    for (int i = 0; i < N; i++) {
        uint32_t ga = random_string(0, a, 12), gb;
        if (rnd() % 3 == 0) { strcpy(b, a); gb = STRINGS + 0x1000 + rnd() % 8; memcpy(&M8(gb), b, strlen(b) + 1); }
        else gb = random_string(1, b, 12);
        int got = (int)call(f_004f9990, 0, 2, (uint32_t[]){ga, gb});
        if (sign(got) != sign(strcmp(a, b))) bad++;
    }
    report("strcmp", bad, N);

    bad = 0;
    for (int i = 0; i < N; i++) {
        uint32_t g = random_string(0, a, 70);
        int ch = rnd() % 5 == 0 ? 0 : (int)(rnd() % 2 ? a[rnd() % (strlen(a) + 1)] : 'a' + rnd() % 6) & 0xff;
        uint32_t got = call(f_004f6fc0, 0, 2, (uint32_t[]){g, (uint32_t)ch});
        char *host = strchr(a, ch);
        uint32_t expected = host ? g + (uint32_t)(host - a) : 0;
        if (got != expected) bad++;
    }
    report("strchr", bad, N);

    bad = 0;
    for (int i = 0; i < N; i++) {
        uint32_t g = random_string(0, a, 70);
        memcpy(&M8(g), a, sizeof a); /* memchr reads past the terminator: same bytes on both sides */
        uint32_t n = rnd() % 72, ch = 'a' + rnd() % 6;
        uint32_t got = call(f_004f72b0, 0, 3, (uint32_t[]){g, ch, n});
        char *host = memchr(a, (int)ch, n);
        uint32_t expected = host ? g + (uint32_t)(host - a) : 0;
        if (got != expected) bad++;
    }
    report("memchr", bad, N);

    bad = 0;
    for (int i = 0; i < N; i++) {
        uint32_t gs = random_string(0, a, 40);
        uint32_t n = rnd() % 48, gd = STRINGS + 0x2000 + rnd() % 8;
        char host[64];
        memset(&M8(gd), 0x55, 64);
        memset(host, 0x55, 64);
        strncpy(host, a, n);
        uint32_t got = call(f_004f6e00, 0, 3, (uint32_t[]){gd, gs, n});
        if (got != gd || memcmp(&M8(gd), host, 64) != 0) bad++;
    }
    report("strncpy", bad, N);

    /* 64-bit helpers: values with all kinds of sizes, so both the fast and slow paths run. */
    int bad_div = 0, bad_rem = 0, bad_mul = 0, bad_shl = 0;
    for (int i = 0; i < N; i++) {
        uint64_t x = ((uint64_t)rnd() << 32 | rnd()) >> (rnd() % 64);
        uint64_t y = ((uint64_t)rnd() << 32 | rnd()) >> (rnd() % 64);
        if (y == 0) y = 1;
        uint32_t args[4] = {(uint32_t)x, (uint32_t)(x >> 32), (uint32_t)y, (uint32_t)(y >> 32)};
        uint64_t r;
        r = call(f_004fca60, 1, 4, args); r |= (uint64_t)cpu.edx << 32;
        if (r != x / y) bad_div++;
        r = call(f_00500d10, 1, 4, args); r |= (uint64_t)cpu.edx << 32;
        if (r != x % y) bad_rem++;
        r = call(f_004fcad0, 1, 4, args); r |= (uint64_t)cpu.edx << 32;
        if (r != x * y) bad_mul++;
        uint32_t n = rnd() % 64;
        cpu.eax = (uint32_t)x; cpu.edx = (uint32_t)(x >> 32); cpu.ecx = n;
        r = call(f_00501740, 0, 0, NULL); r |= (uint64_t)cpu.edx << 32;
        if (r != x << n) bad_shl++;
    }
    report("__aulldiv", bad_div, N);
    report("__aullrem", bad_rem, N);
    report("__allmul", bad_mul, N);
    report("__allshl", bad_shl, N);

    report("stack", bad_stack, 0);
    printf("%s\n", failures ? "test_library_functions: FAILED" : "test_library_functions: all checks ok");
    return failures != 0;
}

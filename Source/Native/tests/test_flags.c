/* test_flags.c: checks the flag helpers in guest.h against real x86 instructions.
 *
 * Compiled for x86_64 and run under Rosetta (or on an Intel Mac): every case runs the real
 * instruction with inline assembly and the C helper, then compares the result and the flags.
 * Flags the Intel manual calls "undefined" for an instruction are not compared.
 * Prints one line per instruction and "ok"/"FAIL"; exit code 1 on any mismatch.
 */
#include <inttypes.h>
#include <stdio.h>
#include <stdlib.h>
#include "guest.h"

uint8_t *mem;
void dispatch(Cpu *c, uint32_t addr) { (void)c; (void)addr; }
_Noreturn void rt_fatal(Cpu *c, uint32_t addr, const char *what) {
    (void)c;
    fprintf(stderr, "rt_fatal at 0x%x: %s\n", addr, what);
    exit(2);
}

/* x86 RFLAGS bits */
enum { CF = 1 << 0, PF = 1 << 2, AF = 1 << 4, ZF = 1 << 6, SF = 1 << 7, OF = 1 << 11 };
#define ALL (CF | PF | AF | ZF | SF | OF)

static uint64_t to_rflags(const Flags *f) {
    return (f->cf ? CF : 0) | (f->pf ? PF : 0) | (f->af ? AF : 0) | (f->zf ? ZF : 0) |
           (f->sf ? SF : 0) | (f->of ? OF : 0);
}
static Flags from_rflags(uint64_t r) {
    Flags f = {(r & CF) != 0, (r & PF) != 0, (r & AF) != 0, (r & ZF) != 0, (r & SF) != 0, (r & OF) != 0};
    return f;
}

/* ---- The real instructions -------------------------------------------------------------- */
/* Load the flags, run the instruction, read the flags back. 0x202 keeps the interrupt flag and
 * the always-1 bit set. */
#define X86_BIN(name, insn, T)                                                                  \
    static T x86_##name(T a, T b, uint64_t *fl) {                                              \
        uint64_t f = *fl | 0x202;                                                              \
        __asm__("pushq %1; popfq; " insn " %2, %0; pushfq; popq %1"                            \
                : "+r"(a), "+r"(f) : "r"(b) : "cc");                                           \
        *fl = f; return a;                                                                     \
    }
#define X86_UN(name, insn, T)                                                                   \
    static T x86_##name(T a, T b, uint64_t *fl) {                                              \
        (void)b; uint64_t f = *fl | 0x202;                                                     \
        __asm__("pushq %1; popfq; " insn " %0; pushfq; popq %1" : "+r"(a), "+r"(f) : : "cc");  \
        *fl = f; return a;                                                                     \
    }
#define X86_SHIFT(name, insn, T)                                                                \
    static T x86_##name(T a, T b, uint64_t *fl) {                                              \
        uint64_t f = *fl | 0x202; uint8_t n = (uint8_t)b;                                      \
        __asm__("pushq %1; popfq; " insn " %%cl, %0; pushfq; popq %1"                          \
                : "+r"(a), "+r"(f) : "c"(n) : "cc");                                           \
        *fl = f; return a;                                                                     \
    }

#define X86_SIZES(op, kind) \
    X86_##kind(op##8, #op "b", uint8_t) X86_##kind(op##16, #op "w", uint16_t) X86_##kind(op##32, #op "l", uint32_t)

X86_SIZES(add, BIN) X86_SIZES(adc, BIN) X86_SIZES(sub, BIN) X86_SIZES(sbb, BIN)
X86_SIZES(and, BIN) X86_SIZES(or, BIN) X86_SIZES(xor, BIN)
X86_SIZES(inc, UN) X86_SIZES(dec, UN) X86_SIZES(neg, UN)
X86_SIZES(shl, SHIFT) X86_SIZES(shr, SHIFT) X86_SIZES(sar, SHIFT)
X86_SIZES(rol, SHIFT) X86_SIZES(ror, SHIFT) X86_SIZES(rcr, SHIFT)
X86_BIN(imul32, "imull", uint32_t)
X86_BIN(imul16, "imulw", uint16_t)

static uint32_t x86_shld32(uint32_t a, uint32_t b, uint8_t n, uint64_t *fl) {
    uint64_t f = *fl | 0x202;
    __asm__("pushq %1; popfq; shldl %%cl, %2, %0; pushfq; popq %1" : "+r"(a), "+r"(f) : "r"(b), "c"(n) : "cc");
    *fl = f; return a;
}
static uint64_t x86_mul32(uint32_t a, uint32_t b, uint64_t *fl) {
    uint64_t f = *fl | 0x202; uint32_t lo = a, hi;
    __asm__("pushq %2; popfq; mull %3; pushfq; popq %2" : "+a"(lo), "=d"(hi), "+r"(f) : "r"(b) : "cc");
    *fl = f; return ((uint64_t)hi << 32) | lo;
}
static uint64_t x86_imul32_wide(uint32_t a, uint32_t b, uint64_t *fl) {
    uint64_t f = *fl | 0x202; uint32_t lo = a, hi;
    __asm__("pushq %2; popfq; imull %3; pushfq; popq %2" : "+a"(lo), "=d"(hi), "+r"(f) : "r"(b) : "cc");
    *fl = f; return ((uint64_t)hi << 32) | lo;
}
static uint16_t x86_mul8(uint8_t a, uint8_t b, uint64_t *fl) {
    uint64_t f = *fl | 0x202; uint16_t ax = a;
    __asm__("pushq %1; popfq; mulb %2; pushfq; popq %1" : "+a"(ax), "+r"(f) : "q"(b) : "cc");
    *fl = f; return ax;
}

/* ---- Our C versions, with the same shape ------------------------------------------------ */
#define C_BIN(name, T) \
    static T c_##name(T a, T b, uint64_t *fl) { Flags f = from_rflags(*fl); T r = name(&f, a, b); *fl = to_rflags(&f); return r; }
#define C_UN(name, T) \
    static T c_##name(T a, T b, uint64_t *fl) { (void)b; Flags f = from_rflags(*fl); T r = name(&f, a); *fl = to_rflags(&f); return r; }
#define C_LOGIC(name, opch, T) \
    static T c_##name(T a, T b, uint64_t *fl) { Flags f = from_rflags(*fl); T r = logic##_##T(&f, (T)(a opch b)); *fl = to_rflags(&f); return r; }
#define C_SIZES(op, kind) C_##kind(op##8, uint8_t) C_##kind(op##16, uint16_t) C_##kind(op##32, uint32_t)

C_SIZES(add, BIN) C_SIZES(adc, BIN) C_SIZES(sub, BIN) C_SIZES(sbb, BIN)
C_SIZES(inc, UN) C_SIZES(dec, UN) C_SIZES(neg, UN)
C_SIZES(shl, BIN) C_SIZES(shr, BIN) C_SIZES(sar, BIN) C_SIZES(rol, BIN) C_SIZES(ror, BIN) C_SIZES(rcr, BIN)
C_BIN(imul32, uint32_t) C_BIN(imul16, uint16_t)

#define logic_uint8_t logic8
#define logic_uint16_t logic16
#define logic_uint32_t logic32
C_LOGIC(and8, &, uint8_t) C_LOGIC(and16, &, uint16_t) C_LOGIC(and32, &, uint32_t)
C_LOGIC(or8, |, uint8_t) C_LOGIC(or16, |, uint16_t) C_LOGIC(or32, |, uint32_t)
C_LOGIC(xor8, ^, uint8_t) C_LOGIC(xor16, ^, uint16_t) C_LOGIC(xor32, ^, uint32_t)

/* ---- Test driver ------------------------------------------------------------------------ */
static uint64_t rng = 0x9e3779b97f4a7c15u;
static uint32_t next_random(void) { /* xorshift64 */
    rng ^= rng << 13; rng ^= rng >> 7; rng ^= rng << 17; return (uint32_t)rng;
}
static const uint32_t EDGES[] = {0, 1, 2, 3, 7, 8, 15, 16, 31, 32, 33, 0x7f, 0x80, 0x81, 0xfe, 0xff,
                                 0x100, 0x7fff, 0x8000, 0x8001, 0xffff, 0x10000, 0x7fffffff,
                                 0x80000000, 0x80000001, 0xfffffffe, 0xffffffff};
#define NEDGES (sizeof EDGES / sizeof EDGES[0])
#define RANDOM_CASES 20000

static int failures;

/* Which flags to compare. `shift` says b is a shift count: for counts above 1 the manual leaves
 * of undefined, and for counts larger than the operand size also cf (shl/shr). */
enum Kind { ARITH, LOGIC, SHIFT, ROTATE, MUL };

static uint64_t defined_flags(enum Kind kind, int bits, uint32_t b) {
    uint32_t n = b & 31;
    switch (kind) {
    case ARITH: return ALL;
    case LOGIC: return ALL & ~AF;
    case SHIFT: return n == 0 ? ALL : (ALL & ~AF & ~(n > 1 ? OF : 0) & ~(n > (uint32_t)bits ? CF : 0));
    case ROTATE: return ALL & ~(n > 1 ? OF : 0); /* others unchanged: compared too */
    case MUL: return CF | OF;
    }
    return ALL;
}

#define CHECK_OP(name, T, bits, kind)                                                           \
    do {                                                                                       \
        int bad = 0; long cases = 0;                                                           \
        for (long i = 0; i < (long)(NEDGES * NEDGES) + RANDOM_CASES; i++) {                    \
            uint32_t a32 = i < (long)(NEDGES * NEDGES) ? EDGES[i / NEDGES] : next_random();    \
            uint32_t b32 = i < (long)(NEDGES * NEDGES) ? EDGES[i % NEDGES] : next_random();    \
            if (kind == SHIFT || kind == ROTATE) b32 &= 0xff;                                  \
            uint64_t start = next_random() & ALL;                                              \
            uint64_t fx = start, fc = start;                                                   \
            T rx = x86_##name((T)a32, (T)b32, &fx), rc = c_##name((T)a32, (T)b32, &fc);        \
            uint64_t mask = defined_flags(kind, bits, b32);                                    \
            cases++;                                                                           \
            if (rx != rc || (fx & mask) != (fc & mask)) {                                      \
                if (bad++ < 3)                                                                 \
                    printf("    %s a=0x%x b=0x%x flags=0x%03" PRIx64 ": x86 0x%x/0x%03" PRIx64 \
                           ", ours 0x%x/0x%03" PRIx64 "\n", #name, (T)a32, (T)b32, start,      \
                           (uint32_t)rx, fx & mask, (uint32_t)rc, fc & mask);                  \
            }                                                                                  \
        }                                                                                      \
        printf("  %-4s %-10s %ld cases\n", bad ? "FAIL" : "ok", #name, cases);                 \
        failures += bad != 0;                                                                  \
    } while (0)
#define CHECK_SIZES(op, kind) \
    CHECK_OP(op##8, uint8_t, 8, kind); CHECK_OP(op##16, uint16_t, 16, kind); CHECK_OP(op##32, uint32_t, 32, kind)

static void check_wide(void) { /* mul, imul one-operand, shld: special shapes */
    int bad = 0;
    for (long i = 0; i < (long)(NEDGES * NEDGES) + RANDOM_CASES; i++) {
        uint32_t a = i < (long)(NEDGES * NEDGES) ? EDGES[i / NEDGES] : next_random();
        uint32_t b = i < (long)(NEDGES * NEDGES) ? EDGES[i % NEDGES] : next_random();
        uint64_t start = next_random() & ALL;
        Cpu cpu = {0};
        Flags f;

        uint64_t fx = start; uint64_t rx = x86_mul32(a, b, &fx);
        cpu.eax = a; f = from_rflags(start); mul32(&cpu, &f, b);
        if (rx != (((uint64_t)cpu.edx << 32) | cpu.eax) || (fx & (CF | OF)) != (to_rflags(&f) & (CF | OF))) bad++;

        fx = start; rx = x86_imul32_wide(a, b, &fx);
        cpu.eax = a; f = from_rflags(start); imul32_wide(&cpu, &f, b);
        if (rx != (((uint64_t)cpu.edx << 32) | cpu.eax) || (fx & (CF | OF)) != (to_rflags(&f) & (CF | OF))) bad++;

        fx = start; uint16_t r16 = x86_mul8((uint8_t)a, (uint8_t)b, &fx);
        cpu.eax = (uint8_t)a; f = from_rflags(start); mul8(&cpu, &f, (uint8_t)b);
        if (r16 != cpu.ax || (fx & (CF | OF)) != (to_rflags(&f) & (CF | OF))) bad++;

        uint8_t n = (uint8_t)(b & 31);
        fx = start; uint32_t r32 = x86_shld32(a, ~b, n, &fx);
        f = from_rflags(start); uint32_t rc = shld32(&f, a, ~b, n);
        uint64_t mask = n == 0 ? ALL : (ALL & ~AF & ~(n > 1 ? OF : 0));
        if (r32 != rc || (fx & mask) != (to_rflags(&f) & mask)) bad++;
    }
    printf("  %-4s %-10s mul32, imul32_wide, mul8, shld32\n", bad ? "FAIL" : "ok", "wide");
    failures += bad != 0;
}

int main(void) {
    CHECK_SIZES(add, ARITH); CHECK_SIZES(adc, ARITH); CHECK_SIZES(sub, ARITH); CHECK_SIZES(sbb, ARITH);
    CHECK_SIZES(and, LOGIC); CHECK_SIZES(or, LOGIC); CHECK_SIZES(xor, LOGIC);
    CHECK_SIZES(inc, ARITH); CHECK_SIZES(dec, ARITH); CHECK_SIZES(neg, ARITH);
    CHECK_SIZES(shl, SHIFT); CHECK_SIZES(shr, SHIFT); CHECK_SIZES(sar, SHIFT);
    CHECK_SIZES(rol, ROTATE); CHECK_SIZES(ror, ROTATE); CHECK_SIZES(rcr, ROTATE);
    CHECK_OP(imul32, uint32_t, 32, MUL); CHECK_OP(imul16, uint16_t, 16, MUL);
    check_wide();
    printf("%s\n", failures ? "test_flags: FAILED" : "test_flags: all checks ok");
    return failures != 0;
}

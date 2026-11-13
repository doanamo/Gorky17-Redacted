/* test_string_instructions.c: the string-instruction helpers in guest.h against the real x86
 * instructions. Built for x86_64 and run under Rosetta (like test_flags.c).
 *
 * For each instruction (movs, stos, scas, cmps), size (8, 16, 32 bits) and prefix (none, rep,
 * repe, repne), in both directions (cld/std), random cases are run twice on identical memory:
 *   - the helper on guest memory `mem` with guest addresses in esi/edi;
 *   - the real instruction on a second buffer, with rsi/rdi pointing at the same offsets.
 * Compared afterwards: all memory, esi/edi (as offsets), ecx, and the six flags.
 * Counts include 0 and the data uses few different values, so repe/repne stop early often;
 * movs gets overlapping source and destination, where element-by-element copying matters.
 * Prints "ok"/"FAIL" lines; exit code 1 on any mismatch.
 */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "guest.h"

enum { SIZE = 1 << 12, CASES = 4000 };
static uint8_t guest[SIZE], real[SIZE];
uint8_t *mem = guest; /* guest addresses below SIZE only */

void dispatch(Cpu *c, uint32_t addr) { rt_fatal(c, addr, "dispatch is not available in this test"); }
_Noreturn void rt_fatal(Cpu *c, uint32_t addr, const char *what) {
    (void)c;
    fprintf(stderr, "rt_fatal at 0x%x: %s\n", addr, what);
    exit(2);
}

/* Registers going into and out of the real instruction. */
typedef struct { uint64_t rsi, rdi, rcx, rax, flags; } Regs;

/* The real instruction: load all flags (including the direction flag) with popfq, run it, save
 * the flags with pushfq, and clear the direction flag again (the C calling convention needs it
 * clear). */
#define REAL(NAME, INSN)                                                                        \
    static void NAME(Regs *r) {                                                                 \
        uint64_t in = r->flags, out;                                                            \
        __asm__ volatile("pushq %5\n\tpopfq\n\t" INSN "\n\tpushfq\n\tpopq %4\n\tcld"            \
                         : "+S"(r->rsi), "+D"(r->rdi), "+c"(r->rcx), "+a"(r->rax), "=&r"(out)   \
                         : "r"(in) : "memory", "cc");                                           \
        r->flags = out;                                                                         \
    }
#define REAL_SIZES(NAME, INSN) REAL(NAME##8, INSN "b") REAL(NAME##16, INSN "w") REAL(NAME##32, INSN "l")
REAL_SIZES(real_movs, "movs")
REAL_SIZES(real_rep_movs, "rep movs")
REAL_SIZES(real_stos, "stos")
REAL_SIZES(real_rep_stos, "rep stos")
REAL_SIZES(real_scas, "scas")
REAL_SIZES(real_repe_scas, "repe scas")
REAL_SIZES(real_repne_scas, "repne scas")
REAL_SIZES(real_cmps, "cmps")
REAL_SIZES(real_repe_cmps, "repe cmps")
REAL_SIZES(real_repne_cmps, "repne cmps")

/* Helpers with one signature, so the table below can hold them all. */
#define WRAP(NAME) static void w_##NAME(Cpu *c, Flags *f) { (void)f; NAME(c); }
#define WRAP_F(NAME) static void w_##NAME(Cpu *c, Flags *f) { NAME(c, f); }
#define WRAP_SIZES(W, NAME) W(NAME##8) W(NAME##16) W(NAME##32)
WRAP_SIZES(WRAP, movs)
WRAP_SIZES(WRAP, rep_movs)
WRAP_SIZES(WRAP, stos)
WRAP_SIZES(WRAP, rep_stos)
WRAP_SIZES(WRAP_F, scas)
WRAP_SIZES(WRAP_F, repe_scas)
WRAP_SIZES(WRAP_F, repne_scas)
WRAP_SIZES(WRAP_F, cmps)
WRAP_SIZES(WRAP_F, repe_cmps)
WRAP_SIZES(WRAP_F, repne_cmps)

typedef struct {
    const char *name;
    void (*helper)(Cpu *, Flags *);
    void (*real)(Regs *);
    int repeats; /* uses ecx as a count */
} Case;

#define ENTRY(NAME, REP) {#NAME "8", w_##NAME##8, real_##NAME##8, REP}, {#NAME "16", w_##NAME##16, real_##NAME##16, REP}, {#NAME "32", w_##NAME##32, real_##NAME##32, REP}
static const Case cases[] = {
    ENTRY(movs, 0), ENTRY(rep_movs, 1), ENTRY(stos, 0), ENTRY(rep_stos, 1),
    ENTRY(scas, 0), ENTRY(repe_scas, 1), ENTRY(repne_scas, 1),
    ENTRY(cmps, 0), ENTRY(repe_cmps, 1), ENTRY(repne_cmps, 1),
};

static uint64_t rng = 0x9e3779b97f4a7c15u;
static uint32_t rnd(void) { rng ^= rng << 13; rng ^= rng >> 7; rng ^= rng << 17; return (uint32_t)rng; }

/* Flag bits in RFLAGS: cf 0, pf 2, af 4, zf 6, sf 7, df 10, of 11. */
static uint32_t pack(const Flags *f) {
    return f->cf | f->pf << 2 | f->af << 4 | f->zf << 6 | f->sf << 7 | f->of << 11;
}
static void unpack(Flags *f, uint32_t v) {
    f->cf = v & 1; f->pf = (v >> 2) & 1; f->af = (v >> 4) & 1;
    f->zf = (v >> 6) & 1; f->sf = (v >> 7) & 1; f->of = (v >> 11) & 1;
}

int main(void) {
    int failures = 0;
    for (size_t k = 0; k < sizeof cases / sizeof cases[0]; k++) {
        const Case *t = &cases[k];
        int bad = 0;
        for (int i = 0; i < CASES; i++) {
            /* Few different byte values, so comparisons often match and often don't. */
            for (int j = 0; j < SIZE; j++) guest[j] = (uint8_t)(rnd() % 3);
            memcpy(real, guest, SIZE);
            uint32_t df = rnd() & 1, flags = rnd() & 0x8d5; /* random cf pf af zf sf of */
            uint32_t count = rnd() % 4 == 0 ? 0 : rnd() % 40;
            /* Start in the middle so both directions stay inside the buffer; for movs, half the
             * cases put the destination a few bytes from the source (overlapping copies). */
            uint32_t esi = 0x400 + rnd() % 0x100;
            uint32_t edi = rnd() % 2 ? esi + rnd() % 9 - 4 : 0x900 + rnd() % 0x100;
            uint32_t eax = rnd() % 4 ? rnd() % 3 * 0x01010101u : rnd();

            Cpu c = {0};
            Flags f;
            unpack(&f, flags);
            c.esi = esi; c.edi = edi; c.ecx = t->repeats ? count : 0x7777; c.eax = eax; c.df = df;
            t->helper(&c, &f);

            Regs r = {(uint64_t)(uintptr_t)(real + esi), (uint64_t)(uintptr_t)(real + edi),
                      t->repeats ? count : 0x7777, eax, flags | df << 10 | 2};
            t->real(&r);

            uint32_t mask = 0x8d5;
            if (memcmp(guest, real, SIZE) != 0 || c.esi != (uint32_t)(r.rsi - (uintptr_t)real) ||
                c.edi != (uint32_t)(r.rdi - (uintptr_t)real) || c.ecx != (uint32_t)r.rcx ||
                c.eax != (uint32_t)r.rax || (pack(&f) & mask) != (r.flags & mask)) {
                if (bad++ == 0)
                    fprintf(stderr, "%s: df=%u count=%u esi=%x edi=%x: esi %x/%x edi %x/%x ecx %x/%x flags %x/%x\n",
                            t->name, df, count, esi, edi, c.esi, (uint32_t)(r.rsi - (uintptr_t)real), c.edi,
                            (uint32_t)(r.rdi - (uintptr_t)real), c.ecx, (uint32_t)r.rcx, pack(&f) & mask,
                            (uint32_t)r.flags & mask);
            }
        }
        printf("  %-4s %-14s %d cases\n", bad ? "FAIL" : "ok", t->name, CASES);
        failures += bad != 0;
    }
    printf("%s\n", failures ? "test_string_instructions: FAILED" : "test_string_instructions: all checks ok");
    return failures != 0;
}

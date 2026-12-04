/* test_locals.c: generated code with the general registers and the x87 stack in locals (guest.h,
 * GPR_LOCALS and X87_LOCALS) against the same code working on the Cpu. Runs natively, without
 * Rosetta.
 *
 * Instructions: `recompiler snippets` writes every case of fpu_cases.h (every x87 form the game
 * uses) and gpr_cases.h (integer instructions) twice: snippet_<name> works on the Cpu (the form
 * test_fpu.c tests against the real x87), snippet_local_<name> on locals, as a generated function
 * does. Both run from the same random state: random values in every register, x87 registers with
 * a random top and some empty, a random rounding mode and flags, test memory and a test stack of
 * random bytes. Afterwards the whole Cpu and the test memory must be the same, bit for bit.
 *
 * Calls: hand-written callers in both styles call helpers that change the x87 stack the way game
 * functions do (return a float, pop their argument like _ftol, change a register below the top),
 * with X87_OUT before and X87_IN / X87_IN_AFTER after the call. The hint X87_IN_AFTER gets must
 * not matter for the result: the callers also run with wrong hints.
 * Prints "ok"/"FAIL" lines; exit code 1 on any mismatch.
 */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "guest.h"

enum { RUNS = 2000, TEST_MEMORY = 0x1000, TEST_MEMORY_END = 0x9000 };
static uint8_t guest[1 << 16];
uint8_t *mem = guest;
static const uint32_t GBUF = 0x1000;                 /* x87 cases: [eax] */
static const uint32_t IBUF = 0x4000, SRC = 0x5200, DST = 0x6200, STACK = 0x8000; /* integer cases */

void dispatch(Cpu *c, uint32_t addr) { rt_fatal(c, addr, "dispatch is not available in this test"); }
_Noreturn void rt_fatal(Cpu *c, uint32_t addr, const char *what) {
    (void)c;
    fprintf(stderr, "rt_fatal at 0x%x: %s\n", addr, what);
    exit(2);
}

enum { V_ANY, V_TRIG, V_UNIT, V_POS, V_SCALE };
enum { M_NONE, M_F32, M_F64, M_F80, M_I32, M_I64, M_CW, M_ENV, M_SAVE };
enum { K_EXACT, K_C1, K_RC, K_APPROX, K_STATUS, K_ENV, K_MMX };
enum { S_ANY, S_STRING, S_DIV, S_IDIV };

#define CASE(name, form, values, memory, compare, ...) void snippet_##name(Cpu *c); void snippet_local_##name(Cpu *c);
#include "fpu_cases.h"
#undef CASE

typedef struct {
    const char *name;
    int values, memory;
    void (*global)(Cpu *);
    void (*local)(Cpu *);
} Case;
#define CASE(name, form, values, memory, compare, ...) {#name, values, memory, snippet_##name, snippet_local_##name},
static const Case cases[] = {
#include "fpu_cases.h"
};
#undef CASE

#define CASE(name, form, setup, ...) void snippet_##name(Cpu *c); void snippet_local_##name(Cpu *c);
#include "gpr_cases.h"
#undef CASE
typedef struct {
    const char *name;
    int setup;
    void (*global)(Cpu *);
    void (*local)(Cpu *);
} IntegerCase;
#define CASE(name, form, setup, ...) {#name, setup, snippet_##name, snippet_local_##name},
static const IntegerCase integer_cases[] = {
#include "gpr_cases.h"
};
#undef CASE

static uint64_t rng = 0x13198a2e03707344u;
static uint32_t rnd(void) { rng ^= rng << 13; rng ^= rng >> 7; rng ^= rng << 17; return (uint32_t)rng; }
static double rnd01(void) { return (rnd() >> 8) / 16777216.0; }

/* A random value of the kind a case asks for, with zeros, integers, infinities and NaN. */
static double value(int kind) {
    double sign = rnd() % 2 ? -1.0 : 1.0, frac = 1.0 + rnd01();
    switch (kind) {
    case V_TRIG: return sign * rnd01() * 100;
    case V_UNIT: return sign * rnd01();
    case V_POS: return ldexp(frac, (int)(rnd() % 41) - 20);
    default:
        switch (rnd() % 16) {
        case 0: return sign * 0.0;
        case 1: case 2: return (double)((int)(rnd() % 201) - 100);
        case 3: return sign * INFINITY;
        case 4: return NAN;
        default: return sign * ldexp(frac, (int)(rnd() % 41) - 20);
        }
    }
}

/* A random state: every register holds a value, a random top, a few registers empty. */
static void random_state(Cpu *c, int kind, int memory) {
    memset(c, 0, sizeof *c);
    for (uint32_t *p = &c->eax; p <= &c->edi; p++) *p = rnd();
    c->esp = STACK - 4 * (rnd() % 16);
    c->ebx = IBUF + rnd() % 64;
    uint32_t *flags = &c->flags.cf;
    for (int i = 0; i < 6; i++) flags[i] = rnd() % 2;
    c->eflags_other = rnd() & (1u << 18 | 1u << 21);
    for (uint32_t a = TEST_MEMORY; a < TEST_MEMORY_END; a += 4) M32(a) = rnd();
    fpu_init(c);
    c->fpu.control = (uint16_t)(0x27f | (rnd() % 4) << 10);
    c->fpu.status = (uint16_t)(rnd() & FPU_CC);
    c->fpu.top = rnd() % 8;
    for (int i = 0; i < 8; i++) ST(i) = value(kind);
    if (kind == V_SCALE) ST(1) = (double)((int)(rnd() % 81) - 40) + rnd01();
    if (rnd() % 4 == 0) ST(1) = ST(0);
    c->fpu.full = 0xff & ~(rnd() % 4 == 0 ? 1u << (rnd() % 8) : 0) & ~(rnd() % 4 == 0 ? 0xf0u : 0);
    c->eax = GBUF;
    switch (memory) {
    case M_F32: MF32(GBUF) = (float)(rnd() % 4 ? value(kind) : ST(0)); break;
    case M_F64: MF64(GBUF) = rnd() % 4 ? value(kind) : ST(0); break;
    case M_F80: M64(GBUF) = 1ull << 63 | ((uint64_t)rnd() << 32 | rnd()); M16(GBUF + 8) = (uint16_t)((rnd() % 2) << 15 | (16383 + rnd() % 41 - 20)); break;
    case M_I32: M32(GBUF) = rnd() % 2 ? rnd() : (uint32_t)((int)(rnd() % 2001) - 1000); break;
    case M_I64: M64(GBUF) = (uint64_t)rnd() << 32 | rnd(); break;
    case M_CW: M16(GBUF) = (uint16_t)(0x7f | (rnd() % 4) << 8 | (rnd() % 4) << 10); break;
    case M_ENV: case M_SAVE: {
        Cpu s = *c;
        if (memory == M_ENV) fpu_fnstenv(&s, GBUF); else fpu_fnsave(&s, GBUF);
        break;
    }
    }
}

/* The integer cases' setups (gpr_cases.h) on top of a random state. */
static void integer_state(Cpu *c, int setup) {
    random_state(c, V_ANY, M_NONE);
    c->eax = rnd();
    c->df = rnd() % 2;
    switch (setup) {
    case S_STRING: c->esi = SRC + rnd() % 64; c->edi = DST + rnd() % 64; c->ecx = rnd() % 40; break;
    case S_DIV: c->ecx = 1 + rnd() % 100000; c->edx = rnd() % c->ecx; break;
    case S_IDIV: c->ecx = (uint32_t)((int32_t)(1 + rnd() % 1000) * (rnd() % 2 ? -1 : 1)); c->edx = (uint32_t)((int32_t)c->eax >> 31); break;
    }
}

/* Runs both versions from the same state; 1 if anything differs. */
static int run_both(void (*global)(Cpu *), void (*local)(Cpu *), const Cpu *start) {
    enum { SIZE = TEST_MEMORY_END - TEST_MEMORY };
    static uint8_t before[SIZE], after_global[SIZE];
    Cpu a = *start, b = *start;
    memcpy(before, &M8(TEST_MEMORY), SIZE);
    global(&a);
    memcpy(after_global, &M8(TEST_MEMORY), SIZE);
    memcpy(&M8(TEST_MEMORY), before, SIZE);
    local(&b);
    return memcmp(&a, &b, sizeof a) != 0 || memcmp(after_global, &M8(TEST_MEMORY), SIZE) != 0;
}
static int differs(void (*global)(Cpu *), void (*local)(Cpu *), int kind, int memory) {
    Cpu start;
    random_state(&start, kind, memory);
    return run_both(global, local, &start);
}

/* Callees, written with the stack in c->fpu like every function as its callers see it. */
static void returns_float(Cpu *c) { fpu_push(c, ST(0) * 2 + 1); }            /* leaves 1 value */
static void pops_argument(Cpu *c) { c->eax = fpu_fist32(c, ST(0)); fpu_pop(c); } /* _ftol: -1 */
static void changes_below(Cpu *c) { ST(1) = ST(1) - 3; fpu_compare(c, ST(0), ST(2)); }

/* The same caller three times: stack in c->fpu, in locals with the right hints, with wrong ones. */
static void caller_global(Cpu *c) {
    for (int n = 0; n < 3; n++) {
        fpu_push(c, 1.5);
        returns_float(c);
        ST(0) = ST(0) + ST(1);
        fpu_push(c, ST(2));
        pops_argument(c);
        changes_below(c);
        ST(1) = ST(1) * ST(0);
        fpu_pop(c);
        c->ebx = fpu_status(c);
        fpu_pop(c);
    }
}
#define CALLER(name, hint_float, hint_pop)                       \
    static void name(Cpu *c) {                                   \
        X87_LOCALS;                                              \
        for (int n = 0; n < 3; n++) {                            \
            LPUSH(1.5);                                          \
            X87_OUT(); returns_float(c); X87_IN_AFTER(hint_float); \
            LST(0) = LST(0) + LST(1);                            \
            LPUSH(LST(2));                                       \
            X87_OUT(); pops_argument(c); X87_IN_AFTER(hint_pop); \
            X87_OUT(); changes_below(c); X87_IN();               \
            LST(1) = LST(1) * LST(0);                            \
            LPOP();                                              \
            c->ebx = fpu_status_top(c, LTOP);                    \
            LPOP();                                              \
        }                                                        \
        X87_OUT();                                               \
    }
CALLER(caller_local, 1, -1)
CALLER(caller_wrong_hints, 0, 2)

int main(void) {
    int failures = 0;
    for (size_t k = 0; k < sizeof cases / sizeof cases[0]; k++) {
        const Case *t = &cases[k];
        int bad = 0;
        for (int n = 0; n < RUNS; n++) bad += differs(t->global, t->local, t->values, t->memory);
        printf("  %s %s", bad ? "FAIL" : "ok", t->name);
        if (bad) printf(" (%d of %d runs differ)", bad, RUNS);
        printf("\n");
        failures += bad != 0;
    }
    for (size_t k = 0; k < sizeof integer_cases / sizeof integer_cases[0]; k++) {
        const IntegerCase *t = &integer_cases[k];
        int bad = 0;
        for (int n = 0; n < RUNS; n++) {
            Cpu start;
            integer_state(&start, t->setup);
            bad += run_both(t->global, t->local, &start);
        }
        printf("  %s %s", bad ? "FAIL" : "ok", t->name);
        if (bad) printf(" (%d of %d runs differ)", bad, RUNS);
        printf("\n");
        failures += bad != 0;
    }
    struct { const char *name; void (*local)(Cpu *); } calls[] = {
        {"calls_with_hints", caller_local},
        {"calls_with_wrong_hints", caller_wrong_hints},
    };
    for (size_t k = 0; k < sizeof calls / sizeof calls[0]; k++) {
        int bad = 0;
        for (int n = 0; n < RUNS; n++) bad += differs(caller_global, calls[k].local, V_ANY, M_NONE);
        printf("  %s %s\n", bad ? "FAIL" : "ok", calls[k].name);
        failures += bad != 0;
    }
    return failures != 0;
}

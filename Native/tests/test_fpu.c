/* test_fpu.c: every x87 instruction form the game uses, translated by the recompiler, against
 * the real x87. Built for x86_64 and run under Rosetta (like test_flags.c).
 *
 * The cases come from fpu_cases.h: `recompiler snippets` turns each case's bytes into a C
 * function snippet_<name>() (fpu_snippets.c), and the same bytes run here on the real x87 in
 * inline assembly. Each run starts from the same state on both sides:
 *   - all 8 physical registers hold the same random background values (fninit only marks
 *     registers empty, it doesn't clear them; fnsave saves them and fldenv can expose them);
 *   - control word 0x27f (Windows' default: round to nearest, 53-bit precision, exceptions
 *     masked), or a random rounding mode for the K_RC cases;
 *   - four random values on the stack (ST(0)..ST(3)), of the kind the case asks for;
 *   - [eax] pointing at test memory holding a random value of the case's memory type.
 * Afterwards the real state is read with fnsave and compared with the recompiled one: stack
 * top, which registers are full, every value, the control word, condition codes, the test
 * memory, and ax for fnstsw ax. Values from the real x87's 80-bit registers are converted with
 * x86's own `long double` (the 80-bit format), independently of guest.h.
 * Prints "ok"/"FAIL" lines; exit code 1 on any mismatch.
 */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "guest.h"

enum { CASES = 2000, AREA = 128 };
static uint8_t guest[1 << 16];
uint8_t *mem = guest;
static const uint32_t GBUF = 0x1000; /* the guest's test memory */
static uint8_t real_buf[AREA];        /* the real x87's test memory */

void dispatch(Cpu *c, uint32_t addr) { rt_fatal(c, addr, "dispatch is not available in this test"); }
_Noreturn void rt_fatal(Cpu *c, uint32_t addr, const char *what) {
    (void)c;
    fprintf(stderr, "rt_fatal at 0x%x: %s\n", addr, what);
    exit(2);
}

enum { V_ANY, V_TRIG, V_UNIT, V_POS, V_SCALE };
enum { M_NONE, M_F32, M_F64, M_F80, M_I32, M_I64, M_CW, M_ENV, M_SAVE };
enum { K_EXACT, K_C1, K_RC, K_APPROX, K_STATUS, K_ENV, K_MMX };

/* The real x87: start from the given state, run the case's bytes, save everything with fnsave
 * (which also empties the stack again, as the C calling convention needs). */
typedef struct { uint8_t save[108]; uint64_t rax; } RealOut;
#define CASE(name, form, values, memory, compare, ...)                                          \
    static void real_##name(const double *st, const uint16_t *cw, uint8_t *buf, RealOut *o) {   \
        uint64_t rax = (uint64_t)(uintptr_t)buf;                                                \
        /* st[4..11]: background for physical registers 0..7 (the first push lands in 7) */     \
        __asm__ volatile("fninit\n\tfldl 88(%[st])\n\tfldl 80(%[st])\n\tfldl 72(%[st])\n\t"     \
                         "fldl 64(%[st])\n\tfldl 56(%[st])\n\tfldl 48(%[st])\n\tfldl 40(%[st])\n\t" \
                         "fldl 32(%[st])\n\t"                                                     \
                         "fninit\n\tfldcw (%[cw])\n\t"                                          \
                         "fldl 24(%[st])\n\tfldl 16(%[st])\n\tfldl 8(%[st])\n\tfldl (%[st])\n\t" \
                         ".byte " #__VA_ARGS__ "\n\t"                                           \
                         "fnsave (%[save])"                                                     \
                         : "+a"(rax)                                                            \
                         : [cw] "r"(cw), [st] "r"(st), [save] "r"(o->save)                      \
                         : "memory");                                                           \
        o->rax = rax;                                                                           \
    }                                                                                           \
    void snippet_##name(Cpu *c);
#include "fpu_cases.h"
#undef CASE

typedef struct {
    const char *name;
    int values, memory, compare;
    void (*real)(const double *, const uint16_t *, uint8_t *, RealOut *);
    void (*snippet)(Cpu *);
} Case;
#define CASE(name, form, values, memory, compare, ...) {#name, values, memory, compare, real_##name, snippet_##name},
static const Case cases[] = {
#include "fpu_cases.h"
};
#undef CASE

static uint64_t rng = 0x243f6a8885a308d3u;
static uint32_t rnd(void) { rng ^= rng << 13; rng ^= rng >> 7; rng ^= rng << 17; return (uint32_t)rng; }
static double rnd01(void) { return (rnd() >> 8) / 16777216.0; }

/* A random value: mostly numbers of moderate size (so x87's larger exponent range never
 * matters), with zeros, small integers, infinities and NaN mixed in. */
static double value(int kind) {
    double sign = rnd() % 2 ? -1.0 : 1.0, frac = 1.0 + rnd01() + rnd01() / 16777216.0;
    switch (kind) {
    case V_TRIG: return sign * rnd01() * 100;
    case V_UNIT: return sign * rnd01();
    case V_POS: return ldexp(frac, (int)(rnd() % 41) - 20);
    default:
        switch (rnd() % 32) {
        case 0: case 1: return sign * 0.0;
        case 2: case 3: case 4: case 5: return (double)((int)(rnd() % 201) - 100) + (rnd() % 2 ? 0.5 : 0);
        case 6: return sign * INFINITY;
        case 7: return NAN;
        default: return sign * ldexp(frac, (int)(rnd() % 41) - 20);
        }
    }
}

/* 80-bit value at p (x86's long double) as a double. */
static double from80(const uint8_t *p) { long double v = 0; memcpy(&v, p, 10); return (double)v; }

static int same_value(double a, double b, int approx) {
    if (isnan(a) || isnan(b)) return isnan(a) && isnan(b);
    if (approx) return a == b || fabs(a - b) <= 1e-13 * fmax(fabs(a), fabs(b));
    return memcmp(&a, &b, 8) == 0; /* every bit, including the sign of zero */
}

/* Test memory: random bytes, then a value of the case's type at offset 0. */
static void fill_memory(int type, double st0) {
    for (int i = 0; i < AREA; i++) M8(GBUF + i) = (uint8_t)rnd();
    int equal = rnd() % 4 == 0; /* often equal to ST(0), for the compares */
    switch (type) {
    case M_F32: MF32(GBUF) = (float)(equal ? st0 : value(V_ANY)); break;
    case M_F64: MF64(GBUF) = equal ? st0 : value(V_ANY); break;
    case M_F80: { /* a full 64-bit mantissa, moderate exponent */
        M64(GBUF) = 1ull << 63 | ((uint64_t)rnd() << 32 | rnd());
        M16(GBUF + 8) = (uint16_t)((rnd() % 2) << 15 | (16383 + rnd() % 41 - 20));
        break;
    }
    case M_I32: M32(GBUF) = rnd() % 2 ? rnd() : (uint32_t)((int)(rnd() % 2001) - 1000); break;
    case M_I64: M64(GBUF) = (uint64_t)rnd() << 32 | rnd(); break;
    case M_CW: M16(GBUF) = (uint16_t)(0x7f | (rnd() % 4) << 8 | (rnd() % 4) << 10); break;
    case M_ENV: case M_SAVE: { /* a random state, written by our own fnstenv/fnsave */
        Cpu s;
        memset(&s, 0, sizeof s);
        fpu_init(&s);
        s.fpu.control = (uint16_t)(0x27f | (rnd() % 4) << 10);
        for (uint32_t n = rnd() % 9; n > 0; n--) fpu_push(&s, value(V_ANY));
        s.fpu.status = (uint16_t)(rnd() & FPU_CC);
        if (type == M_ENV) fpu_fnstenv(&s, GBUF); else fpu_fnsave(&s, GBUF);
        break;
    }
    }
    memcpy(real_buf, &M8(GBUF), AREA);
}

int main(void) {
    int failures = 0;
    for (size_t k = 0; k < sizeof cases / sizeof cases[0]; k++) {
        const Case *t = &cases[k];
        int bad = 0;
        for (int n = 0; n < CASES; n++) {
            double st[12]; /* ST(0)..ST(3), then the background of physical registers 0..7 */
            for (int i = 0; i < 4; i++) st[i] = value(t->values);
            for (int i = 4; i < 12; i++) st[i] = value(V_ANY);
            if (t->values == V_SCALE) st[1] = (double)((int)(rnd() % 81) - 40) + rnd01();
            if (t->values == V_ANY && rnd() % 4 == 0) st[1] = st[0]; /* equal pairs for compares */
            uint16_t cw = (uint16_t)(0x27f | (t->compare == K_RC ? (rnd() % 4) << 10 : 0));
            fill_memory(t->memory, st[0]);

            Cpu state, *c = &state;
            memset(c, 0, sizeof *c);
            fpu_init(c);
            c->fpu.control = cw;
            for (int i = 0; i < 8; i++) c->fpu.st[i] = st[4 + i];
            for (int i = 3; i >= 0; i--) fpu_push(c, st[i]);
            c->eax = GBUF;
            t->snippet(c);

            RealOut o;
            t->real(st, &cw, real_buf, &o);

            /* The real state from fnsave: control, status (with top), tag word, ST(0)..ST(7). */
            uint16_t r_cw, r_sw, r_tw;
            memcpy(&r_cw, o.save, 2); memcpy(&r_sw, o.save + 4, 2); memcpy(&r_tw, o.save + 8, 2);
            uint32_t r_top = (r_sw >> 11) & 7, r_full = 0;
            for (int i = 0; i < 8; i++) if (((r_tw >> (2 * i)) & 3) != 3) r_full |= 1u << i;

            uint16_t cc = FPU_C0 | FPU_C2 | FPU_C3 | (t->compare == K_C1 ? FPU_C1 : 0);
            const char *why = NULL;
            if (c->fpu.top != r_top && t->compare != K_MMX) why = "stack top";
            else if (c->fpu.full != r_full) why = "full registers";
            else if (c->fpu.control != r_cw) why = "control word";
            else if ((c->fpu.status & cc) != (r_sw & cc)) why = "condition codes";
            for (int i = 0; i < 8 && !why; i++)
                if (c->fpu.full >> ((c->fpu.top + (uint32_t)i) & 7) & 1)
                    if (!same_value(ST(i), from80(o.save + 28 + 10 * i), t->compare == K_APPROX)) why = "register value";
            if (!why && t->compare == K_STATUS) {
                uint16_t mask = 0x7f00, g = M16(GBUF), r;
                memcpy(&r, real_buf, 2);
                if (t->memory == M_NONE && memcmp(t->name, "fnstsw_ax", 9) == 0) { g = c->ax; r = (uint16_t)o.rax; }
                if ((g & mask) != (r & mask)) why = "status word";
            } else if (!why && t->compare == K_ENV) {
                /* control, status (no exception bits), tag word; then the registers for fnsave.
                 * The instruction and operand pointers (bytes 12-27) are not compared. */
                uint16_t g[3], r[3];
                for (int i = 0; i < 3; i++) { g[i] = M16(GBUF + 4 * i); memcpy(&r[i], real_buf + 4 * i, 2); }
                if (g[0] != r[0] || (g[1] & 0x7f00) != (r[1] & 0x7f00) || g[2] != r[2]) why = "environment";
                if (!why && memcmp(t->name, "fnsave", 6) == 0 && memcmp(&M8(GBUF + 28), real_buf + 28, 80) != 0) why = "saved registers";
            } else if (!why && memcmp(&M8(GBUF), real_buf, AREA) != 0) why = "memory";

            if (why && bad++ == 0) {
                fprintf(stderr, "%s: %s differs; ST0..3 = %a %a %a %a, cw %x; top %u/%u, ST(0) %a/%a, sw %x/%x\n",
                        t->name, why, st[0], st[1], st[2], st[3], cw, c->fpu.top, r_top, ST(0),
                        from80(o.save + 28), fpu_status(c), r_sw);
            }
        }
        printf("  %-4s %-16s %d cases\n", bad ? "FAIL" : "ok", t->name, CASES);
        failures += bad != 0;
    }
    printf("%s\n", failures ? "test_fpu: FAILED" : "test_fpu: all checks ok");
    return failures != 0;
}

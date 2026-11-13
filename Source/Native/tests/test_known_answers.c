/* test_known_answers.c: known-answer tests for the recompiler's MMX rules and fldl2e (cases and
 * expected values in known_answer_cases.h, translated by `recompiler snippets
 * known_answer_cases.h <Out.c>`, linked with this).
 * Each snippet runs with [eax] = MMX_A, [eax+8] = MMX_B; [eax+16] must equal the expected value
 * and the MMX/x87 state must be empty again afterwards (emms, or the fstp's pop). Prints "ok"/"FAIL" lines; exit code 1
 * on failure.
 */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "guest.h"

static uint8_t guest[1 << 16];
uint8_t *mem = guest;
static const uint32_t BUF = 0x1000, STACK_TOP = 0x8000;

void dispatch(Cpu *c, uint32_t addr) { rt_fatal(c, addr, "dispatch is not available in this test"); }
_Noreturn void rt_fatal(Cpu *c, uint32_t addr, const char *what) {
    (void)c;
    fprintf(stderr, "rt_fatal at 0x%x: %s\n", addr, what);
    exit(2);
}

#define CASE(name, form, ...) void snippet_##name(Cpu *c);
#define EXPECT(name, value)
#include "known_answer_cases.h"
#undef CASE
#undef EXPECT

typedef struct { const char *name; void (*snippet)(Cpu *); uint64_t expected; } Test;
static const Test tests[] = {
#define CASE(name, form, ...)
#define EXPECT(name, value) { #name, snippet_##name, value },
#include "known_answer_cases.h"
#undef CASE
#undef EXPECT
};

int main(void) {
    int failures = 0;
    for (size_t i = 0; i < sizeof tests / sizeof tests[0]; i++) {
        const Test *t = &tests[i];
        Cpu state, *c = &state;
        memset(c, 0, sizeof *c);
        memset(guest, 0, sizeof guest);
        c->eax = BUF;
        c->edx = 0x12345678u;
        c->esp = STACK_TOP;
        M64(BUF) = MMX_A;
        M64(BUF + 8) = MMX_B;
        t->snippet(c);
        uint64_t got = M64(BUF + 16);
        int good = got == t->expected && c->eax == BUF && c->esp == STACK_TOP && c->fpu.full == 0;
        printf("  %-4s %-12s got 0x%016llx, expected 0x%016llx\n", good ? "ok" : "FAIL", t->name,
               (unsigned long long)got, (unsigned long long)t->expected);
        failures += !good;
    }
    return failures != 0;
}

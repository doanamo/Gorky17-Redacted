/* test_control_flow.c: runs translated game code that needs the M3 control-flow features, linked
 * against the whole recompiled game (game.o from BuildGame.sh).
 *
 * The exe's sections are loaded into guest memory at their original addresses, the way the
 * runtime will (switch tables and constants are read from there). Then:
 *   - switch tables: a two-level switch (0x40a000) for every input, checked against an answer
 *     computed independently from the exe's own bytes; a state machine (0x4b4400);
 *   - shared code: strstr (0x4f7aa0) jumps into the middle of strchr, against the Mac's strstr;
 *   - dispatch: calling through guest addresses, and handing unknown ones to the runtime.
 * Prints "ok"/"FAIL" lines; exit code 1 on any mismatch.
 *
 * Shared loading and calling code: test_support.h.
 *
 * Usage: test_control_flow <gorky17.exe>
 */
#include "test_support.h"

uint8_t *mem;
static uint32_t external_calls, last_external;

/* The runtime's part, reduced to what this test needs. */
void rt_dispatch_external(Cpu *c, uint32_t addr) {
    (void)c;
    external_calls++;
    last_external = addr;
}
_Noreturn void rt_fatal(Cpu *c, uint32_t addr, const char *what) {
    (void)c;
    fprintf(stderr, "rt_fatal at 0x%x: %s\n", addr, what);
    exit(2);
}

void f_0040a000(Cpu *c);
void f_004b4400(Cpu *c);
void f_004f7aa0(Cpu *c); /* strstr */

int main(int argc, char **argv) {
    if (argc != 2) { fprintf(stderr, "usage: %s <gorky17.exe>\n", argv[0]); return 2; }
    if (!load_exe(argv[1])) return 1;
    int bad;

    /* 0x40a000: x - 2 indexes a byte table (0x40a074), which picks an address in a jump table
     * (0x40a050); each target is `mov eax, N; ret` (or `xor eax, eax; ret`). The expected value
     * follows the same tables in the loaded exe bytes, independently of the generated code. */
    bad = 0;
    for (uint32_t x = 0; x < 300; x++) {
        uint32_t i = x - 2, expected = 0;
        if (i <= 0xfe) {
            uint32_t target = M32(0x40a050 + 4u * M8(0x40a074 + i));
            expected = M8(target) == 0xb8 ? M32(target + 1) : 0; /* B8 = mov eax, imm32 */
        }
        if (call_at(0x40a000, 0, 1, (uint32_t[]){x}) != expected) bad++;
    }
    report("two-level switch (0x40a000)", bad, 300);

    /* 0x4b4400 (this in ecx, one argument, ret 4): if *this->[0x304] != 0, set *this->[0x300]
     * to 1. Otherwise switch on the state *this->[0x300] (0..3, table 0x4b4458): its targets
     * set a new state unless the argument matches, as read from the code below. */
    bad = 0;
    int cases = 0;
    const uint32_t obj = 0x30000000, flag = 0x30001000, state = 0x30002000;
    for (uint32_t blocked = 0; blocked < 2; blocked++)
        for (uint32_t s = 0; s < 6; s++)
            for (uint32_t arg = 0; arg < 4; arg++) {
                M32(obj + 0x304) = flag; M32(obj + 0x300) = state; M32(obj + 0x2d8) = 77;
                M32(flag) = blocked; M32(state) = s;
                uint32_t expected = s;
                if (blocked) expected = 1;
                else if (s <= 3) {
                    uint32_t target = M32(0x4b4458 + 4 * s);
                    if (target == 0x4b4438 && arg != 1) expected = 1;
                    if (target == 0x4b4448 && arg != 2) expected = 3;
                }
                cpu.ecx = obj;
                call_at(0x4b4400, 1, 1, (uint32_t[]){arg});
                cases++;
                if (M32(state) != expected || M32(obj + 0x2d8) != 0) bad++;
            }
    report("state machine switch (0x4b4400)", bad, cases);

    /* strstr: its loop jumps into the middle of strchr (shared code copied by the recompiler). */
    bad = 0;
    char hay[64], needle[8];
    for (int k = 0; k < 20000; k++) {
        int hl = (int)(rnd() % 40), nl = (int)(rnd() % 4);
        for (int i = 0; i < hl; i++) hay[i] = (char)('a' + rnd() % 3);
        for (int i = 0; i < nl; i++) needle[i] = (char)('a' + rnd() % 3);
        hay[hl] = 0; needle[nl] = 0;
        uint32_t gh = 0x10000000 + rnd() % 8, gn = 0x10001000 + rnd() % 8;
        memcpy(&M8(gh), hay, (size_t)hl + 1);
        memcpy(&M8(gn), needle, (size_t)nl + 1);
        char *host = strstr(hay, needle);
        uint32_t expected = host ? gh + (uint32_t)(host - hay) : 0;
        if (call_at(0x4f7aa0, 0, 2, (uint32_t[]){gh, gn}) != expected) bad++;
    }
    report("strstr (shared code)", bad, 20000);

    /* dispatch: a recompiled function by address; an unknown address goes to the runtime. */
    bad = 0;
    M8(0x10000000) = 0;
    strcpy((char *)&M8(0x10000000), "Gorky 17");
    if (call_at(0x4fb0d0, 0, 1, (uint32_t[]){0x10000000}) != 8) bad++; /* strlen */
    Cpu *c = &cpu;
    c->esp = STACK;
    dispatch(c, 0xffff0005);
    if (external_calls != 1 || last_external != 0xffff0005) bad++;
    report("dispatch", bad, 2);

    report("stack after every call", bad_stack, 0);
    printf("%s\n", failures ? "test_control_flow: FAILED" : "test_control_flow: all checks ok");
    return failures != 0;
}

/* test_cpu_detection.c: the game's own CPU detection, recompiled and linked against the whole
 * game, sees the CPU we report (guest.h: cpuid, and the EFLAGS ID bit kept by popfd/pushfd).
 *
 *   - 0x470750 flips EFLAGS bit 21 (ID) with popfd and checks with pushfd whether it stuck:
 *     the classic test for "this CPU has cpuid". Must return 1.
 *   - 0x4707a0 is the whole detection ("Examining CPU type"): cpuid leaves 0 and 1, then it
 *     stores three bytes: Pentium II or newer (0x659110), MMX (0x659114), SSE (0x659118, only
 *     after testing that Windows supports SSE with xorps inside a try block). Expected for our
 *     Pentium II: 1, 1, 0. Logging is switched off (byte 0x54c466 = 0), so no file is written.
 *   - cpuid leaf 0 spells "GenuineIntel" in ebx, edx, ecx.
 * Prints "ok"/"FAIL" lines; exit code 1 on any mismatch.
 *
 * Usage: test_cpu_detection <gorky17.exe>
 */
#include "test_support.h"

uint8_t *mem;
static int external_calls;

void rt_dispatch_external(Cpu *c, uint32_t addr) {
    (void)c;
    external_calls++;
    fprintf(stderr, "unexpected call outside the game: 0x%x\n", addr);
}
_Noreturn void rt_fatal(Cpu *c, uint32_t addr, const char *what) {
    (void)c;
    fprintf(stderr, "rt_fatal at 0x%x: %s\n", addr, what);
    exit(2);
}

int main(int argc, char **argv) {
    if (argc != 2) { fprintf(stderr, "usage: %s <gorky17.exe>\n", argv[0]); return 2; }
    if (!load_exe(argv[1])) return 1;
    /* The thread's data block: fs:[0] heads the exception handler chain (empty: -1). */
    cpu.fs_base = 0x00300000;
    M32(cpu.fs_base) = 0xffffffffu;
    M8(0x54c466) = 0; /* logging off */

    report("cpuid available (ID bit, 0x470750)", call_at(0x470750, 0, 0, NULL) != 1, 1);

    M8(0x659110) = M8(0x659114) = M8(0x659118) = 0x55;
    call_at(0x4707a0, 0, 0, NULL);
    report("detects a Pentium II", M8(0x659110) != 1, 1);
    report("detects MMX", M8(0x659114) != 1, 1);
    report("detects no SSE", M8(0x659118) != 0, 1);
    report("exception chain restored", M32(cpu.fs_base) != 0xffffffffu, 1);

    Cpu c = {0};
    cpuid(&c);
    char vendor[13] = {0};
    memcpy(vendor, &c.ebx, 4); memcpy(vendor + 4, &c.edx, 4); memcpy(vendor + 8, &c.ecx, 4);
    report("vendor GenuineIntel", strcmp(vendor, "GenuineIntel") != 0 || c.eax != 1, 1);

    report("no calls outside the game", external_calls, 0);
    report("stack after every call", bad_stack, 0);
    printf("%s\n", failures ? "test_cpu_detection: FAILED" : "test_cpu_detection: all checks ok");
    return failures != 0;
}

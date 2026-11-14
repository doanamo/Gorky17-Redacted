/* Test of memory_guard.c: guest null pointers stop the program with a report.
 * Each run makes one access, chosen by the argument, in a function of its own (so the report can
 * name it), the way recompiled code does: through guest.h's M8/M32 on `mem`.
 *   null_read    reads guest address 0x10                -> report, exit code 2
 *   guard_write  writes the last guarded byte, 0xffff    -> report, exit code 2
 *   first_free   reads 0x10000, just past the guard      -> prints "ok", exit code 0
 *   host_crash   reads native address 0, not guest memory -> the system's own crash (signal)
 * Run by Source/Runtime/TestRuntime.sh. */
#include "guest.h"

#include <stdio.h>
#include <string.h>
#include <sys/mman.h>

uint8_t *mem;

/* Not used here; memory_guard.c only needs guest.h's declarations. */
_Noreturn void rt_fatal(Cpu *c, uint32_t addr, const char *what) {
    (void)c;
    (void)addr;
    (void)what;
    __builtin_trap();
}

__attribute__((noinline)) uint32_t null_read(void) { return M32(0x10); }
__attribute__((noinline)) void guard_write(void) { M8(0xffff) = 1; }
__attribute__((noinline)) uint32_t first_free(void) { return M32(0x10000); }
__attribute__((noinline)) int host_crash(volatile int *p) { return *p; }

int main(int argc, char **argv) {
    mem = mmap(NULL, (size_t)1 << 32, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANON, -1, 0);
    if (mem == MAP_FAILED || argc != 2) return 3;
    rt_guard_low_memory();
    if (!strcmp(argv[1], "null_read")) printf("%u\n", null_read());
    else if (!strcmp(argv[1], "guard_write")) guard_write();
    else if (!strcmp(argv[1], "first_free")) printf("ok %u\n", first_free());
    else if (!strcmp(argv[1], "host_crash")) printf("%d\n", host_crash(NULL));
    else return 3;
    return 0;
}

/* memory_guard.c: guest null pointers crash, the way they do on Windows (Phase 3, R0).
 * Hand-written C, part of the native layer: it needs the exact layout of the crash information
 * macOS hands a signal handler (<signal.h>, <sys/ucontext.h>), and dladdr to name the function.
 *
 * The 4 GB guest memory is one mmap, readable and writable everywhere, so a game bug that reads
 * guest address 0 would quietly get zeros. Windows never maps the lowest 64 KB (0x0-0xffff):
 * touching it stops the program. rt_guard_low_memory does the same here: it makes those pages
 * inaccessible and installs a handler for the fault. When the faulting address is inside guest
 * memory, the handler prints the guest address, whether it was a read or a write, and the native
 * function that did it (a recompiled game function is named f_<guest address>), then exits with
 * code 2 like rt_fatal. A fault anywhere else is a crash of our own code: the handler puts the
 * system's default back and returns, so it crashes as usual (with the macOS crash report).
 *
 * The handler runs on its own stack (sigaltstack), so it still works when the fault is a native
 * stack overflow. It formats with snprintf and writes with write(2), and never returns into the
 * faulting code. Before exiting it hands the line to the runtime's crash report
 * (rt_set_fault_report), which is not async-signal-safe: the fault is synchronous, on the thread
 * that touched the address, and the program ends right after. */
#include "guest.h"

#include <dlfcn.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <unistd.h>

#define GUARD_END 0x10000u /* first guest address the program may touch (Windows: 64 KB) */

static void (*fault_report)(const char *line) = NULL;

void rt_set_fault_report(void (*report)(const char *line)) {
    fault_report = report;
}

static void fault(int sig, siginfo_t *info, void *context) {
    uint8_t *host = (uint8_t *)info->si_addr;
    if (mem == NULL || host < mem || host >= mem + ((uint64_t)1 << 32)) {
        signal(sig, SIG_DFL); /* not guest memory: our own crash; fault again, without us */
        return;
    }
    uint32_t guest = (uint32_t)(host - mem);
    ucontext_t *uc = (ucontext_t *)context;
    uint64_t pc = uc->uc_mcontext->__ss.__pc;
    /* arm64 exception syndrome: a data abort (class 0x24/0x25) says in bit 6 (WnR) if it wrote. */
    uint32_t esr = uc->uc_mcontext->__es.__esr;
    uint32_t class = esr >> 26;
    const char *access = class == 0x24 || class == 0x25 ? (esr & 0x40 ? "write" : "read") : "access";

    Dl_info where;
    char function[160];
    if (dladdr((void *)pc, &where) && where.dli_sname)
        snprintf(function, sizeof function, "%s+%#llx", where.dli_sname,
                 (unsigned long long)(pc - (uint64_t)where.dli_saddr));
    else
        snprintf(function, sizeof function, "unknown function");

    char line[400];
    int n = snprintf(line, sizeof line,
                     "gorky17: fatal: guest %s at guest address %#010x (%s) in %s (native pc %#llx)\n",
                     access, guest, guest < GUARD_END ? "null pointer" : "protected memory",
                     function, (unsigned long long)pc);
    if (n > 0) write(2, line, (size_t)n < sizeof line ? (size_t)n : sizeof line - 1);
    if (fault_report) fault_report(line);
    _exit(2);
}

void rt_guard_low_memory(void) {
    if (mprotect(mem, GUARD_END, PROT_NONE) != 0) {
        perror("gorky17: cannot protect guest addresses 0x0-0xffff");
        exit(3);
    }
    static uint8_t stack[64 * 1024];
    stack_t alt = {.ss_sp = stack, .ss_size = sizeof stack, .ss_flags = 0};
    struct sigaction sa;
    memset(&sa, 0, sizeof sa);
    sa.sa_sigaction = fault;
    sa.sa_flags = SA_SIGINFO | SA_ONSTACK;
    sigemptyset(&sa.sa_mask);
    /* macOS reports a protected page as SIGBUS, an unmapped address as SIGSEGV: catch both. */
    if (sigaltstack(&alt, NULL) != 0 || sigaction(SIGBUS, &sa, NULL) != 0 || sigaction(SIGSEGV, &sa, NULL) != 0) {
        perror("gorky17: cannot install the guest memory fault handler");
        exit(3);
    }
}

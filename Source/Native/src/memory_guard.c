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
 * code 2 like rt_fatal. A fault anywhere else, and an illegal instruction, trap, arithmetic fault
 * or abort, is a crash of our own code: the handler prints a line and hands it to the runtime's
 * report too, then puts the system's default back and lets the crash happen again, so it ends as
 * usual (with the macOS crash report). A report that hangs is given up after 5 s.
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

static void (*crash_report)(int guest, const char *line) = NULL;

void rt_set_fault_report(void (*report)(int guest, const char *line)) {
    crash_report = report;
}

/* The native function at pc, as "name+offset" (a recompiled game function is f_<address>). */
static void name_function(uint64_t pc, char *out, size_t size) {
    Dl_info where;
    if (dladdr((void *)pc, &where) && where.dli_sname)
        snprintf(out, size, "%s+%#llx", where.dli_sname, (unsigned long long)(pc - (uint64_t)where.dli_saddr));
    else
        snprintf(out, size, "unknown function");
}

/* The signal being reported by a native crash, for the watchdog. */
static volatile sig_atomic_t crashing = 0;

/* The watchdog: a report that hangs (the crash came inside a lock the report needs, such as
 * malloc's) is given up, and the crash goes on to the system's handling. */
static void report_timeout(int unused) {
    (void)unused;
    signal(crashing, SIG_DFL);
    raise(crashing);
}

/* A crash of our own native code (not guest memory): the runtime's report, then the system's
 * own handling, which writes macOS' crash report. A fault returns and faults again without us,
 * at the same instruction; a raised signal (abort) is raised again. */
static void native_crash(int sig, siginfo_t *info, void *context) {
    ucontext_t *uc = (ucontext_t *)context;
    uint64_t pc = uc ? uc->uc_mcontext->__ss.__pc : 0;
    char function[160];
    name_function(pc, function, sizeof function);
    char line[400];
    int n = snprintf(line, sizeof line, "gorky17: crash: %s at native address %p in %s (native pc %#llx)\n",
                     strsignal(sig), info->si_addr, function, (unsigned long long)pc);
    if (n > 0) write(2, line, (size_t)n < sizeof line ? (size_t)n : sizeof line - 1);
    if (crash_report && !crashing) {
        crashing = sig;
        signal(SIGALRM, report_timeout);
        alarm(5);
        crash_report(0, line);
        alarm(0);
    }
    signal(sig, SIG_DFL);
    if (sig == SIGABRT) raise(sig);
}

static void fault(int sig, siginfo_t *info, void *context) {
    uint8_t *host = (uint8_t *)info->si_addr;
    if (sig != SIGBUS && sig != SIGSEGV) {
        native_crash(sig, info, context);
        return;
    }
    if (mem == NULL || host < mem || host >= mem + ((uint64_t)1 << 32)) {
        native_crash(sig, info, context);
        return;
    }
    uint32_t guest = (uint32_t)(host - mem);
    ucontext_t *uc = (ucontext_t *)context;
    uint64_t pc = uc->uc_mcontext->__ss.__pc;
    /* arm64 exception syndrome: a data abort (class 0x24/0x25) says in bit 6 (WnR) if it wrote. */
    uint32_t esr = uc->uc_mcontext->__es.__esr;
    uint32_t class = esr >> 26;
    const char *access = class == 0x24 || class == 0x25 ? (esr & 0x40 ? "write" : "read") : "access";

    char function[160];
    name_function(pc, function, sizeof function);

    char line[400];
    int n = snprintf(line, sizeof line,
                     "gorky17: fatal: guest %s at guest address %#010x (%s) in %s (native pc %#llx)\n",
                     access, guest, guest < GUARD_END ? "null pointer" : "protected memory",
                     function, (unsigned long long)pc);
    if (n > 0) write(2, line, (size_t)n < sizeof line ? (size_t)n : sizeof line - 1);
    if (crash_report) crash_report(1, line);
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
    /* Also our own crashes, for the runtime's report before the system's: an illegal or trap
     * instruction (Rust's and the system's checks), an arithmetic fault, abort. */
    if (sigaltstack(&alt, NULL) != 0 || sigaction(SIGBUS, &sa, NULL) != 0 || sigaction(SIGSEGV, &sa, NULL) != 0 ||
        sigaction(SIGILL, &sa, NULL) != 0 || sigaction(SIGTRAP, &sa, NULL) != 0 || sigaction(SIGFPE, &sa, NULL) != 0 ||
        sigaction(SIGABRT, &sa, NULL) != 0) {
        perror("gorky17: cannot install the guest memory fault handler");
        exit(3);
    }
}

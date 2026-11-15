/* threads.c: starting and ending game threads (CreateThread, ExitThread; the runtime's
 * threads.rs schedules them). Hand-written, not derived from the game.
 *
 * Each game thread runs on a host thread of its own. ExitThread can be called anywhere deep in
 * the game's code, so the thread's start keeps a jump point and ExitThread jumps back to it,
 * over the game's C frames and the runtime's (which hold nothing that needs cleanup there:
 * Recompiler Design section 15). */
#include "guest.h"

static _Thread_local jmp_buf *thread_start;

/* Runs the thread's start function (its argument and return address already pushed);
 * returns 0 when it returned, 1 when it called ExitThread. */
int rt_run_thread(Cpu *c, uint32_t start) {
    jmp_buf jb;
    thread_start = &jb;
    if (_setjmp(jb) != 0) {
        return 1;
    }
    dispatch(c, start);
    return 0;
}

/* ExitThread: back to rt_run_thread of this host thread. */
_Noreturn void rt_exit_thread(void) {
    _longjmp(*thread_start, 1);
}

/* exceptions.c: C++ exceptions and Windows SEH for the recompiled game (Design section 9).
 * Hand-written C, part of the native layer: too close to the CPU and the call stack for Rust.
 *
 * How a throw reaches its catch, and which part does what:
 *   1. The game calls the C runtime's _CxxThrowException (recompiled game code), which calls
 *      Windows' RaiseException: rt_RaiseException below.
 *   2. rt_RaiseException walks the thread's handler chain at fs:[0], exactly like Windows, and
 *      calls each handler through dispatch(). The handlers are the C runtime's (recompiled)
 *      __CxxFrameHandler: it finds the matching catch, calls RtlUnwind (rt_RtlUnwind below) to
 *      unwind the newer frames, runs destructors, then calls the catch block.
 *   3. The catch block returns the address to continue at; the C runtime's _JumpToContinuation
 *      restores the catching function's esp and ebp and jumps there. The recompiler turns that
 *      jump into rt_continue(), which goes back to the catching function's C frame with
 *      _longjmp (its resume point), leaving every newer C function at once.
 *
 * Windows structures in guest memory (32-bit):
 *   EXCEPTION_RECORD (80 bytes): code, flags, nested record, address, parameter count,
 *     15 parameters (for C++: magic 0x19930520, the thrown object, its ThrowInfo).
 *   CONTEXT (0x2cc bytes): the registers at the time of the exception.
 *   A handler is called as handler(record, frame, context, dispatcher context), cdecl, and
 *   returns 0 "continue execution", 1 "continue search" (2, 3: nested cases, not used here).
 *
 * Windows' own record: around every handler call, Windows puts a registration record of its
 * own on top of the fs:[0] chain and removes it afterwards. The C runtime relies on that: after
 * RtlUnwind it re-links "the head of the chain when the handler started" (Windows' record) on
 * top, and _JumpToContinuation removes exactly one record (that one again). Without it, the
 * catching function's own record ends up pointing to itself (found by test_exceptions).
 */
#include <stdint.h>
#include <string.h>
#include "guest.h"

enum {
    RECORD_SIZE = 80,
    CONTEXT_SIZE = 0x2cc,
    CHAIN_END = 0xffffffffu,
    EXCEPTION_NONCONTINUABLE = 1,
    EXCEPTION_UNWINDING = 2,
    EXCEPTION_EXIT_UNWIND = 4,
    STATUS_UNWIND = 0xc0000027u,
    CONTINUE_EXECUTION = 0,
    CONTINUE_SEARCH = 1,
};

/* ---- Resume points ----------------------------------------------------------------------- */

void rt_resume_push(Cpu *c, Resume *r, uint32_t function) {
    r->function = function;
    r->entry_esp = c->esp;
    r->older = c->resume;
    c->resume = r;
}

void rt_resume_pop(Cpu *c, Resume *r) {
    if (c->resume != r) rt_fatal(c, r->function, "resume points left in the wrong order");
    c->resume = r->older;
}

/* The C runtime has set esp and ebp to the catching function's frame. Its resume point is the
 * one whose function started with esp = ebp + 4 (push ebp; mov ebp, esp). Newer resume points
 * belong to functions that are being left; they are dropped, and so are the runtime's hooks and
 * calls below the frame (rt_continuing). */
_Noreturn void rt_continue(Cpu *c, uint32_t target) {
    for (Resume *r = c->resume; r; r = r->older) {
        if (r->entry_esp == c->ebp + 4) {
            rt_continuing(c, r->function, target);
            c->resume = r;
            _longjmp(r->jb, (int)target);
        }
    }
    rt_fatal(c, target, "continuation without a resume point");
}

/* ---- Calling the handlers --------------------------------------------------------------- */

/* Windows' record's handler, for exceptions raised while a handler runs: let the search go on.
 * (Windows answers "nested exception" here, which skips the frames the outer search already
 * visited; not needed by the paths tested so far.) Called cdecl: only the return address. */
void rt_nested_handler(Cpu *c) {
    c->eax = CONTINUE_SEARCH;
    c->esp += 4;
}

/* Call an exception handler (cdecl, 4 arguments) the way Windows does: with a record of
 * Windows' own on top of the chain while it runs (see the top of this file). Returns eax. */
static uint32_t call_handler(Cpu *c, uint32_t handler, uint32_t record, uint32_t frame, uint32_t context, uint32_t dispatcher) {
    uint32_t esp = c->esp;
    push32(c, RT_NESTED_HANDLER);
    push32(c, M32(c->fs_base));
    uint32_t own = c->esp;
    M32(c->fs_base) = own;
    push32(c, dispatcher); push32(c, context); push32(c, frame); push32(c, record);
    push32(c, 0); /* return address: the handler returns to this C function */
    dispatch(c, handler);
    M32(c->fs_base) = M32(own); /* remove our record (its "next" may have been re-linked) */
    c->esp = esp;
    return c->eax;
}

/* Room below the current guest stack for the records, like Windows' own stack frames. */
typedef struct { uint32_t record, context, dispatcher, below; } Records;

static Records make_records(Cpu *c, uint32_t eip) {
    Records r;
    r.record = (c->esp - 0x400) & ~15u;
    r.context = r.record + RECORD_SIZE;
    r.dispatcher = r.context + CONTEXT_SIZE;
    r.below = r.record - 16;
    memset(&M8(r.record), 0, RECORD_SIZE + CONTEXT_SIZE + 4);
    uint32_t ctx = r.context;
    M32(ctx + 0x00) = 0x10007; /* CONTEXT_FULL: integer, control and segment registers */
    M32(ctx + 0x9c) = c->edi; M32(ctx + 0xa0) = c->esi; M32(ctx + 0xa4) = c->ebx;
    M32(ctx + 0xa8) = c->edx; M32(ctx + 0xac) = c->ecx; M32(ctx + 0xb0) = c->eax;
    M32(ctx + 0xb4) = c->ebp; M32(ctx + 0xb8) = eip; M32(ctx + 0xc4) = c->esp;
    return r;
}

/* ---- Windows functions ------------------------------------------------------------------- */

/* VOID RaiseException(DWORD code, DWORD flags, DWORD count, const ULONG_PTR *args), stdcall. */
void rt_RaiseException(Cpu *c) {
    uint32_t ret = M32(c->esp), code = M32(c->esp + 4), flags = M32(c->esp + 8);
    uint32_t count = M32(c->esp + 12), args = M32(c->esp + 16);
    uint32_t esp = c->esp, ebx = c->ebx, esi = c->esi, edi = c->edi, ebp = c->ebp;
    Records r = make_records(c, ret);
    if (count > 15) count = 15;
    M32(r.record + 0) = code;
    M32(r.record + 4) = flags & EXCEPTION_NONCONTINUABLE;
    M32(r.record + 12) = ret; /* where it happened: right after the call */
    M32(r.record + 16) = count;
    for (uint32_t i = 0; i < count; i++) M32(r.record + 20 + 4 * i) = M32(args + 4 * i);
    c->esp = r.below;

    for (uint32_t frame = M32(c->fs_base); frame != CHAIN_END; frame = M32(frame)) {
        uint32_t result = call_handler(c, M32(frame + 4), r.record, frame, r.context, r.dispatcher);
        if (result == CONTINUE_SEARCH) continue;
        if (result == CONTINUE_EXECUTION && !(flags & EXCEPTION_NONCONTINUABLE)) {
            /* A handler fixed the problem: return to the caller (stdcall: 4 arguments). */
            c->ebx = ebx; c->esi = esi; c->edi = edi; c->ebp = ebp;
            c->esp = esp + 20;
            return;
        }
        rt_fatal(c, ret, "exception handler returned an unexpected result");
    }
    /* No handler took it: on Windows the program would end with an error box. */
    c->esp = esp;
    rt_fatal(c, ret, code == 0xe06d7363u ? "C++ exception not caught" : "exception not handled");
}

/* VOID RtlUnwind(PVOID target_frame, PVOID target_ip, PEXCEPTION_RECORD record, PVOID value),
 * stdcall. Calls the handlers of every frame newer than target_frame with the "unwinding" flag
 * (they run their cleanup), removes them from the chain, then returns with eax = value and the
 * caller's registers. Windows "returns" by jumping to target_ip with the registers as they were
 * at the call; the C runtime always passes the return address there, which is checked. */
void rt_RtlUnwind(Cpu *c) {
    uint32_t ret = M32(c->esp), target = M32(c->esp + 4), target_ip = M32(c->esp + 8);
    uint32_t record = M32(c->esp + 12), value = M32(c->esp + 16);
    uint32_t esp = c->esp, ebx = c->ebx, esi = c->esi, edi = c->edi, ebp = c->ebp;
    Records r = make_records(c, ret);
    if (!record) {
        record = r.record;
        M32(record + 0) = STATUS_UNWIND;
        M32(record + 12) = ret;
    }
    M32(record + 4) |= target ? EXCEPTION_UNWINDING : EXCEPTION_UNWINDING | EXCEPTION_EXIT_UNWIND;
    c->esp = r.below;

    uint32_t frame = M32(c->fs_base);
    while (frame != CHAIN_END && frame != target) {
        uint32_t result = call_handler(c, M32(frame + 4), record, frame, r.context, r.dispatcher);
        if (result != CONTINUE_SEARCH) rt_fatal(c, ret, "unwind handler returned an unexpected result");
        frame = M32(frame);
        M32(c->fs_base) = frame; /* unlink the handler that just ran */
    }
    if (target && frame != target) rt_fatal(c, ret, "RtlUnwind: target frame not on the handler chain");
    if (target_ip && target_ip != ret) rt_fatal(c, ret, "RtlUnwind: target is not the return address");
    c->ebx = ebx; c->esi = esi; c->edi = edi; c->ebp = ebp;
    c->eax = value;
    c->esp = esp + 20; /* return address and 4 arguments */
}

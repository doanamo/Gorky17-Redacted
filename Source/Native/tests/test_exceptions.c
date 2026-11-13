/* test_exceptions.c: one C++ throw/catch path of the game, end to end (milestone M5), linked
 * against the whole recompiled game (game.o) and our exception code (native.o).
 *
 * The path: the game's resource cache, Cache::get(name) at 0x410bb0 (this in ecx, ret 4).
 * If the name isn't cached, it allocates an entry and a resource object, then calls the
 * cache's virtual load method (vtable slot 0) inside a try block. Its catch(Exception)
 * (0x410cb4) destroys the half-built object, frees the entry and continues at 0x410ce0.
 *
 * Here the load method is a function of this test (reached through rt_dispatch_external, like
 * a runtime function would be). To fail, it throws the game's Exception through the game's own
 * _CxxThrowException (0x4f6dc5). Then everything else is real: RaiseException and RtlUnwind
 * (native.o) walk the fs:[0] chain, the C runtime's __CxxFrameHandler finds the catch, the
 * catch block runs, and rt_continue jumps back into Cache::get, over this test's own C frame.
 *
 * Checked: the failed load returns 0 with the stack, the handler chain and the resume points as
 * before, every allocation freed, RaiseException called once and RtlUnwind at least once, and
 * the load method never gets control back (its C frame was jumped over); a later successful
 * load is cached; asking again finds it. The Windows heap is a stand-in (test only).
 * Prints "ok"/"FAIL" lines; exit code 1 on any mismatch.
 *
 * Usage: test_exceptions <gorky17.exe>
 */
#include "test_support.h"

uint8_t *mem;
static int unknown_calls, raise_calls, unwind_calls, load_returned_after_throw;

_Noreturn void rt_fatal(Cpu *c, uint32_t addr, const char *what) {
    (void)c;
    fprintf(stderr, "rt_fatal at 0x%x: %s\n", addr, what);
    exit(2);
}

/* ---- Stand-ins for the Windows heap (the C runtime's malloc ends up here) --------------- */
static const uint32_t HEAP_START = 0x20000000;
static uint32_t heap_next = 0x20000000;
static int heap_live; /* allocations not freed yet */

static uint32_t heap_alloc(uint32_t size, int zero) {
    uint32_t p = heap_next + 16;
    M32(p - 4) = size;
    heap_next = (p + size + 15) & ~15u;
    if (zero) memset(&M8(p), 0, size);
    heap_live++;
    return p;
}

/* VirtualAlloc(address, size, type, protection): the C runtime's small-block heap reserves
 * regions, then commits pages inside them. Guest memory is all usable and zeroed already, so
 * reserving hands out a new region and committing just returns the address. */
static uint32_t regions_next = 0x40000000;
static uint32_t virtual_alloc(uint32_t address, uint32_t size) {
    if (address) return address;
    uint32_t p = regions_next;
    regions_next = (p + size + 0xffff) & ~0xffffu;
    return p;
}

/* ---- The cache's load method (vtable slot 0): fails by throwing, or succeeds ------------ */
static const uint32_t LOAD_METHOD = 0xfffe0000u;
static int load_throws, loads;

static void load_method(Cpu *c) {
    loads++;
    if (load_throws) {
        /* throw Exception(); exactly like the game's error function: a 1-byte object on the
         * stack, then _CxxThrowException(&object, ThrowInfo for Exception). Never returns. */
        c->esp -= 4;
        uint32_t object = c->esp;
        M8(object) = 0;
        push32(c, 0x514f18);
        push32(c, object);
        push32(c, 0); /* return address */
        dispatch(c, 0x4f6dc5);
        load_returned_after_throw++; /* must never happen: the catch continues elsewhere */
        rt_fatal(c, 0x4f6dc5, "_CxxThrowException returned");
    }
    /* thiscall with 2 arguments (object, name): the callee removes them */
    c->esp += 4 + 8;
}


void rt_dispatch_external(Cpu *c, uint32_t addr) {
    if (addr == LOAD_METHOD) { load_method(c); return; }
    if (addr == RT_NESTED_HANDLER) { rt_nested_handler(c); return; }
    const char *name = import_name(addr);
    if (!name) rt_fatal(c, addr, "call to an unknown address");
    if (!strcmp(name, "RaiseException")) { raise_calls++; rt_RaiseException(c); return; }
    if (!strcmp(name, "RtlUnwind")) { unwind_calls++; rt_RtlUnwind(c); return; }
    if (!strcmp(name, "HeapAlloc")) { stdcall_return(c, 3, heap_alloc(arg(c, 2), arg(c, 1) & 8)); return; }
    if (!strcmp(name, "HeapFree")) { heap_live--; stdcall_return(c, 3, 1); return; }
    if (!strcmp(name, "VirtualAlloc")) { stdcall_return(c, 4, virtual_alloc(arg(c, 0), arg(c, 1))); return; }
    if (!strcmp(name, "VirtualFree")) { stdcall_return(c, 3, 1); return; }
    if (!strcmp(name, "HeapReAlloc")) { /* (heap, flags, block, size): a new block with the old contents */
        uint32_t old = arg(c, 2), size = arg(c, 3), p = heap_alloc(size, arg(c, 1) & 8);
        memcpy(&M8(p), &M8(old), M32(old - 4) < size ? M32(old - 4) : size);
        heap_live--;
        stdcall_return(c, 4, p);
        return;
    }
    unknown_calls++;
    fprintf(stderr, "Windows function not in this test: %s\n", name);
    rt_fatal(c, addr, name);
}

/* ---- The test --------------------------------------------------------------------------- */
static const uint32_t CACHE = 0x30000000, VTABLE = 0x30000100, NAME = 0x30000200;

static uint32_t cache_get(void) {
    cpu.ecx = CACHE;
    return call_at(0x410bb0, 1, 1, (uint32_t[]){NAME});
}

int main(int argc, char **argv) {
    if (argc != 2) { fprintf(stderr, "usage: %s <gorky17.exe>\n", argv[0]); return 2; }
    if (!load_exe(argv[1])) return 1;
    load_imports();
    cpu.fs_base = 0x00300000;
    M32(cpu.fs_base) = 0xffffffffu; /* empty handler chain */
    M32(CACHE) = VTABLE;
    M32(CACHE + 4) = 0;              /* no entries yet */
    M32(VTABLE) = LOAD_METHOD;
    strcpy((char *)&M8(NAME), "texture.tga");
    (void)HEAP_START;

    /* Warm-up: the game's allocator (0x402950, free 0x4028c0) and the C runtime's heap set
     * themselves up on first use and keep that memory. One allocation and free first, so the
     * count below only sees what the cache does. */
    call_at(0x4028c0, 0, 1, (uint32_t[]){call_at(0x402950, 0, 1, (uint32_t[]){64})});
    int warm = heap_live;

    /* 1. The load throws: the catch cleans up and get() returns 0. */
    load_throws = 1;
    int live = heap_live;
    uint32_t result = cache_get();
    report("failed load: get() returns 0", result != 0, 1);
    report("failed load: cache still empty", M32(CACHE + 4) != 0, 1);
    report("failed load: handler chain restored", M32(cpu.fs_base) != 0xffffffffu, 1);
    report("failed load: no resume points left", cpu.resume != NULL, 1);
    report("failed load: everything freed", heap_live != live, 1);
    report("failed load: RaiseException called once", raise_calls != 1, 1);
    report("failed load: RtlUnwind called", unwind_calls < 1, unwind_calls);
    report("failed load: load method left by longjmp", load_returned_after_throw != 0, 1);

    /* 2. The load succeeds: the entry is cached and its object returned. */
    load_throws = 0;
    uint32_t object = cache_get();
    report("successful load: object returned", object == 0, 1);
    report("successful load: entry cached", M32(CACHE + 4) == 0, 1);

    /* 3. Asked again: found in the cache, not loaded again. */
    int before = loads;
    report("cached: same object", cache_get() != object, 1);
    report("cached: not loaded again", loads != before, 1);

    report("warm-up: allocator keeps at most one block", warm > 1, warm);
    report("no other Windows functions", unknown_calls, 0);
    report("stack after every call", bad_stack, 0);
    printf("%s\n", failures ? "test_exceptions: FAILED" : "test_exceptions: all checks ok");
    return failures != 0;
}

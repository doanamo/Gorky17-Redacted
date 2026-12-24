/* guest.h: everything generated code needs. Hand-written, not derived from the game.
 *
 * The "guest" is the original 32-bit x86 program. Its memory is one 4 GB block reserved by
 * the runtime: guest address a lives at host address mem + a (Tools/Recompiler/Design.md, section 2).
 * Its registers live in a Cpu struct, one per thread (section 3).
 */
#ifndef GUEST_H
#define GUEST_H

#include <math.h>
#include <setjmp.h>
#include <stddef.h>
#include <stdint.h>
#include <string.h>

/* ---- CPU state ------------------------------------------------------------------------- */

/* The six arithmetic flags, each 0 or 1. Generated code keeps them in a local variable
 * (`Flags f;`), so clang removes every flag computation whose result is never read.
 * Only a few hand-written C runtime helpers pass flags between functions; for them the
 * recompiler copies the local flags to and from `c->flags` (found automatically). */
typedef struct Flags {
    uint32_t cf; /* carry: unsigned overflow, or the bit shifted out */
    uint32_t pf; /* parity: low byte of the result has an even number of 1 bits */
    uint32_t af; /* adjust: carry out of bit 3 (used only by BCD instructions) */
    uint32_t zf; /* zero */
    uint32_t sf; /* sign: top bit of the result */
    uint32_t of; /* overflow: signed overflow */
} Flags;

/* x87 floating-point state (Design section 6). x87 has 8 registers used as a stack: `top` is the
 * physical register that is ST(0), ST(i) is st[(top + i) & 7]. Values are doubles, not 80-bit.
 * `full` has bit i set when physical register i holds a value (x87's tag word, simplified).
 * `status` holds the condition codes C0 C1 C2 C3 (bits 8, 9, 10, 14); its top field (bits 11-13)
 * is filled in from `top` when the program reads the status word. Exception flags (bits 0-7)
 * are not tracked. `control`: rounding mode in bits 10-11; Windows starts programs with 0x27f. */
typedef struct Fpu {
    double st[8];
    uint32_t top, full;
    uint16_t control, status;
    uint64_t mm[8]; /* MMX registers (on real CPUs they share the x87 registers' bits; the game
                     * never mixes the two, see mmx_enter) */
} Fpu;

/* One general register with its 16-bit and 8-bit parts. x86 and arm64 are both little-endian,
 * so the low byte (al) is the first byte of eax and the next one (ah) the second: writing c->al
 * changes only the low 8 bits of c->eax, exactly like on x86. */
#define GUEST_REG(r32, r16, lo, hi) \
    union { uint32_t r32; uint16_t r16; struct { uint8_t lo, hi; }; }

#define GUEST_GPRS                                                                          \
    GUEST_REG(eax, ax, al, ah);                                                             \
    GUEST_REG(ecx, cx, cl, ch);                                                             \
    GUEST_REG(edx, dx, dl, dh);                                                             \
    GUEST_REG(ebx, bx, bl, bh);                                                             \
    union { uint32_t esp; uint16_t sp; }; /* these four have no 8-bit parts in 32-bit x86 */ \
    union { uint32_t ebp; uint16_t bp; };                                                   \
    union { uint32_t esi; uint16_t si; };                                                   \
    union { uint32_t edi; uint16_t di; }

/* The general registers alone: a generated function's local copy of them (GPR_LOCALS). */
typedef struct Gpr {
    GUEST_GPRS;
} Gpr;

typedef struct Cpu {
    GUEST_GPRS;
    Flags flags;      /* flags passed between functions (see Flags) */
    uint32_t df;      /* direction flag (cld/std), used by string instructions */
    uint32_t eflags_other; /* EFLAGS bits 18 (AC) and 21 (ID) as last written by popfd: programs
                            * toggle them to tell a 386/486 from a CPU with cpuid */
    Fpu fpu;
    uint32_t fs_base; /* per-thread data block (fs:[0]) */
    struct Resume *resume; /* newest resume point of this thread (see Exceptions below) */
} Cpu;

/* ---- Guest memory ---------------------------------------------------------------------- */

/* Start of the 4 GB guest memory block, set by the runtime at startup, before any game code runs,
 * and never changed after. The generated code (its functions.h defines GUEST_GENERATED_CODE)
 * sees it constant, so clang keeps it in a register instead of loading it again after every
 * guest store (a store through the may_alias types below could otherwise be one to `mem`). */
#ifdef GUEST_GENERATED_CODE
extern uint8_t *const mem;
#else
extern uint8_t *mem;
#endif

/* Types for guest memory. Plain C forbids two things the game does all the time:
 *   - reading a 4-byte value at an address that isn't a multiple of 4  -> aligned(1)
 *   - reading the same bytes as different types (int, float, ...)      -> may_alias
 * These clang/GCC attributes make both legal. arm64 handles unaligned loads in hardware. */
typedef uint8_t  __attribute__((may_alias))             g8;
typedef uint16_t __attribute__((aligned(1), may_alias)) g16;
typedef uint32_t __attribute__((aligned(1), may_alias)) g32;
typedef uint64_t __attribute__((aligned(1), may_alias)) g64;
typedef float    __attribute__((aligned(1), may_alias)) gf32;
typedef double   __attribute__((aligned(1), may_alias)) gf64;

/* Guest memory access. The cast to uint32_t makes every address wrap at 4 GB, like on x86. */
#define M8(a)   (*(g8   *)(mem + (uint32_t)(a)))
#define M16(a)  (*(g16  *)(mem + (uint32_t)(a)))
#define M32(a)  (*(g32  *)(mem + (uint32_t)(a)))
#define M64(a)  (*(g64  *)(mem + (uint32_t)(a)))
#define MF32(a) (*(gf32 *)(mem + (uint32_t)(a)))
#define MF64(a) (*(gf64 *)(mem + (uint32_t)(a)))

/* ---- Calls between generated code and the runtime ------------------------------------- */

/* Call whatever lives at guest address `addr` (a recompiled function, a Windows function or a
 * COM method). Used for every indirect call and jump. The return address is already pushed.
 * Generated (dispatch.c): looks up the recompiled functions, passes anything else on to
 * rt_dispatch_external. */
void dispatch(Cpu *c, uint32_t addr);

/* Runtime: an address that is not a recompiled function (Windows functions and COM methods at
 * their placeholder addresses), or a fatal error for an unknown address. */
void rt_dispatch_external(Cpu *c, uint32_t addr);

/* Runtime: a function declared with `hook = entry` in the bridge has started (e.g. WinMain). */
void rt_entered(Cpu *c, uint32_t function);

/* Runtime: a function declared with `hook = replace` in the bridge has been called. Returns 1
 * if our code did its work instead (and returned as it would: return address and arguments
 * popped), 0 to run the original. */
int rt_replaced(Cpu *c, uint32_t function);

/* Runtime: the width of the frame the mouse is in beyond the game's 640 (widescreen; 0 without
 * it). Added to the immediates the hooks file's `width` lines name. */
uint32_t rt_frame_extra(void);

/* Bridge (shadows.rs): the shadow texture's row copy (copied_code.c, pixels_16bit): writes the
 * row's texels with the soft edge (the runtime's render/shadows/penumbra.rs) and returns 1, or 0 for the
 * game's copy. */
int rt_shadow_texels(uint32_t dst, uint32_t src, uint32_t steps);

/* Stop with a message: something the original program would crash on, or a recompiler gap. */
_Noreturn void rt_fatal(Cpu *c, uint32_t addr, const char *what);

/* Guest null pointers crash (Source/Native/src/memory_guard.c): makes guest addresses
 * 0x0-0xffff inaccessible, like Windows, and reports a touch there (guest address, read or
 * write, native function) before exiting with code 2. Call once, right after mem is reserved. */
void rt_guard_low_memory(void);
/* What the fault handler calls with its line before the program ends (the runtime's crash
 * report): guest 1 for a guest memory fault (exit code 2), 0 for a crash of our own native code
 * (then the system's handling). */
void rt_set_fault_report(void (*report)(int guest, const char *line));

/* Code the game copies into .data, patches and calls there, as hand-written C
 * (Source/Native/src/copied_code.c): if addr is one of the buffers, runs the routine copied
 * there and returns 1 (stops with rt_fatal if the copy changed outside its patch spots);
 * otherwise returns 0. rt_copied_code_print lists the table (for the tests). */
int rt_copied_code(Cpu *c, uint32_t addr);

/* Code the game generates at run time (Source/Native/src/generated_code.c): if addr holds a pixel
 * converter written by pixel_converter_generate (f_0043fae0), runs it as C and returns 1 (stops
 * with rt_fatal if it differs from the generator's templates); otherwise returns 0.
 * rt_generated_code_describe writes a one-line description (for the trace), or returns 0.
 * rt_generated_code_wide, before the call: the 8-bit colours of the pixels a converter narrows
 * to RGB 565 (see the C). */
int rt_generated_code(Cpu *c, uint32_t addr);
int rt_generated_code_describe(uint32_t addr, char *out, int size);
int rt_generated_code_wide(Cpu *c, uint32_t addr, uint32_t *destination, uint32_t *wide, uint32_t capacity);
void rt_copied_code_print(void);

/* ---- Exceptions: continuing in an older function after a catch (Design section 9) --------- */

/* A C++ catch continues in the function that owns the try block, possibly several calls up.
 * The functions whose catches continue in them (19 in this game) start with a resume point:
 *
 *     Resume r;
 *     switch (RESUME_POINT(c, &r, 0x410bb0u)) { case 0: break; case 0x410ce0: ... }
 *
 * RESUME_POINT registers r in the thread's list and calls _setjmp, which returns 0. After a
 * catch, the C runtime's continuation jump calls rt_continue (Source/Native/src/exceptions.c), which
 * finds the resume point of the catching function by its guest frame and _longjmp's there:
 * _setjmp then returns the continuation address. Every exit of the function drops r first.
 * _setjmp must be called by the function itself (not by a helper), hence the macro. */
typedef struct Resume {
    jmp_buf jb;
    uint32_t function;  /* guest address of the function */
    uint32_t entry_esp; /* esp when it started: its frame has ebp = entry_esp - 4 */
    struct Resume *older;
} Resume;
void rt_resume_push(Cpu *c, Resume *r, uint32_t function);
void rt_resume_pop(Cpu *c, Resume *r);
_Noreturn void rt_continue(Cpu *c, uint32_t target);
/* The runtime (Source/Bridge): the game continues in `function` at `target`, with the catching
 * frame's esp and ebp set. Called by rt_continue before it jumps, so the runtime can drop and
 * report its hooks and calls below that frame, which the jump leaves. */
void rt_continuing(Cpu *c, uint32_t function, uint32_t target);
#define RESUME_POINT(c, r, function) (rt_resume_push((c), (r), (function)), _setjmp((r)->jb))

/* Windows functions implemented in C (Source/Native/src/exceptions.c), called like any import:
 * arguments on the guest stack, stdcall. */
void rt_RaiseException(Cpu *c);
void rt_RtlUnwind(Cpu *c);
/* While a handler runs, Windows keeps a record of its own on top of the fs:[0] chain, whose
 * handler deals with exceptions inside handlers; the C runtime relies on it being there. Its
 * guest address is this one; the runtime routes calls to it to rt_nested_handler. */
#define RT_NESTED_HANDLER 0xfffefff0u
void rt_nested_handler(Cpu *c);

/* ---- Stack ----------------------------------------------------------------------------- */

/* The value is computed before esp changes, so `push esp` and `push [esp+4]` work like on x86.
 * Each helper on the general registers exists twice: on the Cpu, and with the suffix _r on a
 * generated function's local copy of the registers (Gpr, GPR_LOCALS below); the code is the same. */
#define GUEST_STACK_HELPERS(S, T)                                                               \
    static inline void push32##S(T *c, uint32_t v) { c->esp -= 4; M32(c->esp) = v; }           \
    static inline uint32_t pop32##S(T *c) { uint32_t v = M32(c->esp); c->esp += 4; return v; }
GUEST_STACK_HELPERS(, Cpu)
GUEST_STACK_HELPERS(_r, Gpr)

/* ---- Flags ----------------------------------------------------------------------------- */

static inline uint32_t parity8(uint32_t r) { return !__builtin_parity(r & 0xff); }

/* Helpers for one operand size N (8, 16, 32): type T, signed type S, top bit SIGN.
 * Each returns the result and sets the flags exactly like the x86 instruction. */
#define GUEST_FLAG_HELPERS(N, T, S, SIGN)                                                       \
    static inline void szp##N(Flags *f, T r) {                                                  \
        f->zf = r == 0; f->sf = (r & SIGN) != 0; f->pf = parity8(r);                            \
    }                                                                                           \
    static inline T add##N(Flags *f, T a, T b) {                                                \
        T r = (T)(a + b);                                                                       \
        f->cf = r < a; f->of = (((a ^ r) & (b ^ r)) & SIGN) != 0;                               \
        f->af = ((a ^ b ^ r) >> 4) & 1; szp##N(f, r); return r;                                 \
    }                                                                                           \
    static inline T adc##N(Flags *f, T a, T b) {                                                \
        T carry = (T)f->cf, r = (T)(a + b + carry);                                             \
        f->cf = carry ? r <= a : r < a; f->of = (((a ^ r) & (b ^ r)) & SIGN) != 0;              \
        f->af = ((a ^ b ^ r) >> 4) & 1; szp##N(f, r); return r;                                 \
    }                                                                                           \
    static inline T sub##N(Flags *f, T a, T b) { /* also cmp: same flags, result unused */      \
        T r = (T)(a - b);                                                                       \
        f->cf = a < b; f->of = (((a ^ b) & (a ^ r)) & SIGN) != 0;                               \
        f->af = ((a ^ b ^ r) >> 4) & 1; szp##N(f, r); return r;                                 \
    }                                                                                           \
    static inline T sbb##N(Flags *f, T a, T b) {                                                \
        T borrow = (T)f->cf, r = (T)(a - b - borrow);                                           \
        f->cf = borrow ? a <= b : a < b; f->of = (((a ^ b) & (a ^ r)) & SIGN) != 0;             \
        f->af = ((a ^ b ^ r) >> 4) & 1; szp##N(f, r); return r;                                 \
    }                                                                                           \
    static inline T logic##N(Flags *f, T r) { /* and, or, xor, test */                          \
        f->cf = 0; f->of = 0; f->af = 0; szp##N(f, r); return r;                                \
    }                                                                                           \
    static inline T inc##N(Flags *f, T a) { /* carry is left unchanged */                       \
        T r = (T)(a + 1);                                                                       \
        f->of = r == SIGN; f->af = (r & 0xf) == 0; szp##N(f, r); return r;                      \
    }                                                                                           \
    static inline T dec##N(Flags *f, T a) { /* carry is left unchanged */                       \
        T r = (T)(a - 1);                                                                       \
        f->of = a == SIGN; f->af = (a & 0xf) == 0; szp##N(f, r); return r;                      \
    }                                                                                           \
    static inline T neg##N(Flags *f, T a) {                                                     \
        T r = (T)(0 - a);                                                                       \
        f->cf = a != 0; f->of = a == SIGN; f->af = (a & 0xf) != 0; szp##N(f, r); return r;     \
    }                                                                                           \
    /* Shifts: the count is masked to 5 bits; a count of 0 changes nothing, not even flags.     \
     * For counts above 1 the overflow flag is undefined on x86; we set the 1-bit rule. */      \
    static inline T shl##N(Flags *f, T a, uint32_t n) {                                         \
        n &= 31; if (n == 0) return a;                                                          \
        uint64_t w = (uint64_t)a << n; T r = (T)w;                                              \
        f->cf = (uint32_t)(w >> N) & 1; f->of = ((r & SIGN) != 0) ^ f->cf;                     \
        f->af = 0; szp##N(f, r); return r;                                                      \
    }                                                                                           \
    static inline T shr##N(Flags *f, T a, uint32_t n) {                                         \
        n &= 31; if (n == 0) return a;                                                          \
        T r = (T)((uint64_t)a >> n);                                                            \
        f->cf = (uint32_t)(((uint64_t)a >> (n - 1)) & 1); f->of = (a & SIGN) != 0;             \
        f->af = 0; szp##N(f, r); return r;                                                      \
    }                                                                                           \
    static inline T sar##N(Flags *f, T a, uint32_t n) {                                         \
        n &= 31; if (n == 0) return a;                                                          \
        int64_t s = (S)a; T r = (T)(s >> n);                                                    \
        f->cf = (uint32_t)((s >> (n - 1)) & 1); f->of = 0;                                      \
        f->af = 0; szp##N(f, r); return r;                                                      \
    }                                                                                           \
    static inline T rol##N(Flags *f, T a, uint32_t n) { /* only cf and of change */            \
        n &= 31; if (n == 0) return a;                                                          \
        uint32_t k = n % N;                                                                     \
        T r = k ? (T)((a << k) | (a >> (N - k))) : a;                                           \
        f->cf = r & 1; f->of = ((r & SIGN) != 0) ^ f->cf; return r;                             \
    }                                                                                           \
    static inline T ror##N(Flags *f, T a, uint32_t n) {                                         \
        n &= 31; if (n == 0) return a;                                                          \
        uint32_t k = n % N;                                                                     \
        T r = k ? (T)((a >> k) | (a << (N - k))) : a;                                           \
        f->cf = (r & SIGN) != 0; f->of = f->cf ^ ((r & (SIGN >> 1)) != 0); return r;           \
    }                                                                                           \
    static inline T rcr##N(Flags *f, T a, uint32_t n) { /* rotate through carry */             \
        n = (n & 31) % (N + 1); if (n == 0) return a;                                           \
        f->of = ((a & SIGN) != 0) ^ f->cf; /* defined for a count of 1 */                       \
        while (n--) { uint32_t out = a & 1; a = (T)((a >> 1) | (f->cf ? SIGN : 0)); f->cf = out; } \
        return a;                                                                               \
    }

GUEST_FLAG_HELPERS(8, uint8_t, int8_t, 0x80u)
GUEST_FLAG_HELPERS(16, uint16_t, int16_t, 0x8000u)
GUEST_FLAG_HELPERS(32, uint32_t, int32_t, 0x80000000u)

/* shld: shift a left, filling from the top bits of b (32-bit only in this game). */
static inline uint32_t shld32(Flags *f, uint32_t a, uint32_t b, uint32_t n) {
    n &= 31; if (n == 0) return a;
    uint32_t r = (a << n) | (b >> (32 - n));
    f->cf = (a >> (32 - n)) & 1; f->of = ((r ^ a) >> 31) & 1;
    f->af = 0; szp32(f, r); return r;
}

/* Multiplication: carry and overflow say "the result did not fit in the lower half". On the Cpu
 * and, with the suffix _r, on a function's local copy of the registers (like push32). */
#define GUEST_MUL_HELPERS(S, T)                                                                 \
    static inline void mul32##S(T *c, Flags *f, uint32_t b) {       /* edx:eax = eax * b */    \
        uint64_t r = (uint64_t)c->eax * b;                                                      \
        c->eax = (uint32_t)r; c->edx = (uint32_t)(r >> 32);                                     \
        f->cf = f->of = c->edx != 0; szp32(f, c->eax); f->af = 0;                               \
    }                                                                                           \
    static inline void mul8##S(T *c, Flags *f, uint8_t b) {         /* ax = al * b */          \
        c->ax = (uint16_t)(c->al * b);                                                          \
        f->cf = f->of = c->ah != 0; szp8(f, c->al); f->af = 0;                                  \
    }                                                                                           \
    static inline void imul32_wide##S(T *c, Flags *f, uint32_t b) { /* edx:eax, signed */     \
        int64_t r = (int64_t)(int32_t)c->eax * (int32_t)b;                                      \
        c->eax = (uint32_t)r; c->edx = (uint32_t)((uint64_t)r >> 32);                           \
        f->cf = f->of = r != (int32_t)r; szp32(f, c->eax); f->af = 0;                           \
    }                                                                                           \
    static inline void imul8_wide##S(T *c, Flags *f, uint8_t b) {    /* ax = al * b, signed */ \
        int16_t r = (int16_t)((int8_t)c->al * (int8_t)b);                                      \
        c->ax = (uint16_t)r;                                                                    \
        f->cf = f->of = r != (int8_t)r; szp8(f, c->al); f->af = 0;                              \
    }
GUEST_MUL_HELPERS(, Cpu)
GUEST_MUL_HELPERS(_r, Gpr)
static inline uint32_t imul32(Flags *f, uint32_t a, uint32_t b) { /* 2- and 3-operand forms */
    int64_t r = (int64_t)(int32_t)a * (int32_t)b;
    f->cf = f->of = r != (int32_t)r; szp32(f, (uint32_t)r); f->af = 0;
    return (uint32_t)r;
}
static inline uint16_t imul16(Flags *f, uint16_t a, uint16_t b) {
    int32_t r = (int32_t)(int16_t)a * (int16_t)b;
    f->cf = f->of = r != (int16_t)r; szp16(f, (uint16_t)r); f->af = 0;
    return (uint16_t)r;
}

/* Division. x86 raises a "divide error" for division by 0 and for a quotient that doesn't fit;
 * the game never handles that, so it stops the program. Flags are undefined: left unchanged. */
static inline void div32(Cpu *c, uint32_t addr, uint32_t b) {   /* eax = edx:eax / b, edx = rest */
    uint64_t a = ((uint64_t)c->edx << 32) | c->eax;
    if (b == 0 || a / b > 0xffffffffu) rt_fatal(c, addr, "divide error");
    c->eax = (uint32_t)(a / b); c->edx = (uint32_t)(a % b);
}
static inline void idiv32(Cpu *c, uint32_t addr, uint32_t b) {  /* signed */
    int64_t a = (int64_t)(((uint64_t)c->edx << 32) | c->eax), d = (int32_t)b;
    if (d == 0 || (a == INT64_MIN && d == -1)) rt_fatal(c, addr, "divide error");
    int64_t q = a / d;
    if (q != (int32_t)q) rt_fatal(c, addr, "divide error");
    c->eax = (uint32_t)q; c->edx = (uint32_t)(a % d);
}

/* sahf: load sf, zf, af, pf, cf from ah (bits 7, 6, 4, 2, 0). */
static inline void sahf(Cpu *c, Flags *f) {
    uint8_t h = c->ah;
    f->sf = (h >> 7) & 1; f->zf = (h >> 6) & 1; f->af = (h >> 4) & 1; f->pf = (h >> 2) & 1; f->cf = h & 1;
}

/* pushfd/popfd: the flags as one 32-bit EFLAGS value. Bit 1 is always 1, bit 9 (interrupts on)
 * is what user programs see on Windows. */
static inline uint32_t eflags(Cpu *c, Flags *f) {
    return f->cf | 2u | f->pf << 2 | f->af << 4 | f->zf << 6 | f->sf << 7 | 1u << 9 | c->df << 10 | f->of << 11
         | c->eflags_other;
}
static inline void set_eflags(Cpu *c, Flags *f, uint32_t v) {
    f->cf = v & 1; f->pf = (v >> 2) & 1; f->af = (v >> 4) & 1; f->zf = (v >> 6) & 1;
    f->sf = (v >> 7) & 1; c->df = (v >> 10) & 1; f->of = (v >> 11) & 1;
    c->eflags_other = v & (1u << 18 | 1u << 21);
}

/* cpuid: the CPU we report (Design section 7): an Intel Pentium II ("Deschutes", family 6,
 * model 5) with FPU, MMX and FXSR but without SSE. The game prints "Pentium II processor
 * detected" and never runs its SSE ("Katmai") test. Leaf 0: highest leaf 1 and "GenuineIntel"
 * in ebx, edx, ecx; leaf 1: version in eax, features in edx; anything else: zeros. */
static inline void cpuid(Cpu *c) {
    switch (c->eax) {
    case 0: c->eax = 1; c->ebx = 0x756e6547; c->edx = 0x49656e69; c->ecx = 0x6c65746e; break;
    case 1: c->eax = 0x652; c->ebx = 0; c->ecx = 0; c->edx = 0x0183f9ff; break;
    default: c->eax = c->ebx = c->ecx = c->edx = 0; break;
    }
}

/* ---- String instructions (movs, stos, scas, cmps) -------------------------------------- */

/* esi/edi move by the operand size after each element: forward if the direction flag is clear
 * (cld), backward if it is set (std). */
static inline uint32_t str_step(Cpu *c, uint32_t bytes) { return c->df ? 0u - bytes : bytes; }

/* One helper per instruction and size N (8, 16, 32): accessor ACC, accumulator A (al/ax/eax).
 * scas compares the accumulator with [edi]; cmps compares [esi] with [edi]: flags like cmp.
 * Prefixes, exactly as on x86:
 *   rep   (movs, stos): while ecx != 0: one step, ecx -= 1. Flags unchanged.
 *   repe  (scas, cmps): the same, but stop after a step that leaves zf = 0 (a difference).
 *   repne (scas, cmps): stop after a step that leaves zf = 1 (a match).
 * With ecx = 0 nothing happens at all, not even to the flags. Elements are processed one at a
 * time, so overlapping copies behave like on x86 (e.g. rep movsb with edi = esi + 1 repeats a
 * byte). A faster path (memcpy when the areas don't overlap) is a later optimization. */
#define GUEST_STRING_HELPERS(N, T, ACC, A)                                                      \
    static inline void movs##N(Cpu *c) {                                                        \
        ACC(c->edi) = ACC(c->esi);                                                              \
        c->esi += str_step(c, N / 8); c->edi += str_step(c, N / 8);                             \
    }                                                                                           \
    static inline void stos##N(Cpu *c) { ACC(c->edi) = c->A; c->edi += str_step(c, N / 8); }    \
    static inline void scas##N(Cpu *c, Flags *f) {                                              \
        sub##N(f, c->A, (T)ACC(c->edi)); c->edi += str_step(c, N / 8);                          \
    }                                                                                           \
    static inline void cmps##N(Cpu *c, Flags *f) {                                              \
        sub##N(f, (T)ACC(c->esi), (T)ACC(c->edi));                                              \
        c->esi += str_step(c, N / 8); c->edi += str_step(c, N / 8);                             \
    }                                                                                           \
    static inline void rep_movs##N(Cpu *c) { while (c->ecx) { movs##N(c); c->ecx--; } }        \
    static inline void rep_stos##N(Cpu *c) { while (c->ecx) { stos##N(c); c->ecx--; } }        \
    static inline void repe_scas##N(Cpu *c, Flags *f) {                                         \
        while (c->ecx) { scas##N(c, f); c->ecx--; if (!f->zf) break; }                          \
    }                                                                                           \
    static inline void repne_scas##N(Cpu *c, Flags *f) {                                        \
        while (c->ecx) { scas##N(c, f); c->ecx--; if (f->zf) break; }                           \
    }                                                                                           \
    static inline void repe_cmps##N(Cpu *c, Flags *f) {                                         \
        while (c->ecx) { cmps##N(c, f); c->ecx--; if (!f->zf) break; }                          \
    }                                                                                           \
    static inline void repne_cmps##N(Cpu *c, Flags *f) {                                        \
        while (c->ecx) { cmps##N(c, f); c->ecx--; if (f->zf) break; }                           \
    }

GUEST_STRING_HELPERS(8, uint8_t, M8, al)
GUEST_STRING_HELPERS(16, uint16_t, M16, ax)
GUEST_STRING_HELPERS(32, uint32_t, M32, eax)

/* ---- x87 floating point (Design section 6) --------------------------------------------- */

/* ST(i): register i counted from the top of the stack. */
#define ST(i) (c->fpu.st[(c->fpu.top + (i)) & 7])

/* Condition code bits in the status word. */
enum { FPU_C0 = 0x100, FPU_C1 = 0x200, FPU_C2 = 0x400, FPU_C3 = 0x4000, FPU_CC = 0x4700 };

/* fninit: empty stack, round to nearest, 64-bit precision, all exceptions masked. */
static inline void fpu_init(Cpu *c) {
    c->fpu.top = 0; c->fpu.full = 0; c->fpu.control = 0x37f; c->fpu.status = 0;
}
/* fld and friends: the new value becomes ST(0). The argument is evaluated before top moves,
 * so `fpu_push(c, ST(1))` pushes the old ST(1), like `fld st(1)`. */
static inline void fpu_push(Cpu *c, double v) {
    uint32_t t = (c->fpu.top - 1) & 7;
    c->fpu.st[t] = v; c->fpu.top = t; c->fpu.full |= 1u << t;
}
static inline void fpu_pop(Cpu *c) {
    c->fpu.full &= ~(1u << c->fpu.top); c->fpu.top = (c->fpu.top + 1) & 7;
}
static inline void fpu_cc(Cpu *c, uint16_t cc) { c->fpu.status = (uint16_t)((c->fpu.status & ~FPU_CC) | cc); }

/* fnstsw: the status word with the current top in bits 11-13. */
static inline uint16_t fpu_status_top(Cpu *c, uint32_t top) {
    return (uint16_t)((c->fpu.status & ~0x3800) | (top & 7) << 11);
}
static inline uint16_t fpu_status(Cpu *c) { return fpu_status_top(c, c->fpu.top); }

/* The general registers in local variables (Recompiler.md, "Registers in locals"): a generated
 * function copies them into `r` at entry and works on r.eax, r.al... and the _r helpers. GPR_OUT
 * writes them back to the Cpu before calls, exits and helpers that work on the Cpu; GPR_IN reads
 * them again afterwards. clang keeps the copy in host registers and drops the stores of values
 * that didn't change. */
#define GPR_LOCALS Gpr r; GPR_IN()
#define GPR_IN() do { \
        r.eax = c->eax; r.ecx = c->ecx; r.edx = c->edx; r.ebx = c->ebx; \
        r.esp = c->esp; r.ebp = c->ebp; r.esi = c->esi; r.edi = c->edi; \
    } while (0)
#define GPR_OUT() do { \
        c->eax = r.eax; c->ecx = r.ecx; c->edx = r.edx; c->ebx = r.ebx; \
        c->esp = r.esp; c->ebp = r.ebp; c->esi = r.esi; c->edi = r.edi; \
    } while (0)

/* The x87 stack in local variables (Recompiler.md, "x87 stack in locals"). A function that uses
 * the x87 copies the eight registers into x87_s[] at entry, numbered from the entry's top
 * (x87_s[k] is st[(x87_t0 + k) & 7]), and counts its own pushes and pops in x87_d, so ST(i) is
 * x87_s[(x87_d + i) & 7]. x87_d is a constant at every point of the function, so clang keeps
 * the registers in host registers. x87_full is `full` in the same numbering. X87_OUT writes
 * the state back to c->fpu (before calls, returns and helpers that read it); X87_IN reads it
 * again afterwards, keeping x87_d and moving x87_t0 to the callee's new top. X87_IN_AFTER(n)
 * first counts the n values the callee is known to leave (the recompiler's guess: right or
 * wrong, the result is the same, but a right one keeps x87_d constant where paths meet). */
static inline uint32_t x87_rotate(uint32_t bits, uint32_t by) {
    by &= 7;
    return ((bits << by) | (bits >> ((8 - by) & 7))) & 0xff;
}
#define X87_LOCALS \
    uint32_t x87_t0 = 0, x87_d = 0, x87_full = 0; double x87_s[8]; X87_IN()
#define X87_IN() do { \
        x87_t0 = (c->fpu.top - x87_d) & 7; \
        for (uint32_t k_ = 0; k_ < 8; k_++) x87_s[k_] = c->fpu.st[(x87_t0 + k_) & 7]; \
        x87_full = x87_rotate(c->fpu.full, 8 - x87_t0); \
    } while (0)
#define X87_OUT() do { \
        for (uint32_t k_ = 0; k_ < 8; k_++) c->fpu.st[(x87_t0 + k_) & 7] = x87_s[k_]; \
        c->fpu.top = (x87_t0 + x87_d) & 7; c->fpu.full = x87_rotate(x87_full, x87_t0); \
    } while (0)
#define X87_IN_AFTER(n) do { x87_d = (x87_d - (n)) & 7; X87_IN(); } while (0)
#define LST(i) (x87_s[(x87_d + (i)) & 7])
#define LTOP ((x87_t0 + x87_d) & 7)
#define LPUSH(v) do { \
        double v_ = (v); x87_d = (x87_d - 1) & 7; x87_s[x87_d] = v_; x87_full |= 1u << x87_d; \
    } while (0)
#define LPOP() do { x87_full &= ~(1u << x87_d); x87_d = (x87_d + 1) & 7; } while (0)

/* fcom/fcomp/fcompp/ftst: C3 C2 C0 = 000 greater, 001 less, 100 equal, 111 unordered (NaN). */
static inline void fpu_compare(Cpu *c, double a, double b) {
    fpu_cc(c, a > b ? 0 : a < b ? FPU_C0 : a == b ? FPU_C3 : FPU_C3 | FPU_C2 | FPU_C0);
}

/* fxam: what kind of value ST(0) is (C3 C2 C0), and its sign (C1). A double that is denormal is
 * a normal number in x87's 80-bit format, so it counts as normal. */
static inline void fpu_fxam(Cpu *c) {
    double v = ST(0);
    uint16_t sign = signbit(v) ? FPU_C1 : 0;
    if (!(c->fpu.full >> (c->fpu.top & 7) & 1)) fpu_cc(c, FPU_C3 | FPU_C0 | sign); /* empty */
    else if (isnan(v)) fpu_cc(c, FPU_C0 | sign);
    else if (isinf(v)) fpu_cc(c, FPU_C2 | FPU_C0 | sign);
    else if (v == 0) fpu_cc(c, FPU_C3 | sign);
    else fpu_cc(c, FPU_C2 | sign);
}

/* Rounding to an integer with the rounding mode of the control word (bits 10-11):
 * 0 nearest (ties to even), 1 down, 2 up, 3 toward zero. Used by fistp and frndint. */
static inline double fpu_round(Cpu *c, double v) {
    switch ((c->fpu.control >> 10) & 3) {
    case 0: return __builtin_roundeven(v);
    case 1: return floor(v);
    case 2: return ceil(v);
    default: return trunc(v);
    }
}
/* fistp: values that don't fit (and NaN) become the "integer indefinite" 0x80000000... */
static inline uint32_t fpu_fist32(Cpu *c, double v) {
    double r = fpu_round(c, v);
    return r >= -2147483648.0 && r < 2147483648.0 ? (uint32_t)(int32_t)r : 0x80000000u;
}
static inline uint64_t fpu_fist64(Cpu *c, double v) {
    double r = fpu_round(c, v);
    return r >= -9223372036854775808.0 && r < 9223372036854775808.0 ? (uint64_t)(int64_t)r : 0x8000000000000000u;
}

/* The 80-bit memory format (fld/fstp m80, fnsave/frstor): 64-bit mantissa with an explicit
 * integer bit, then sign and 15-bit exponent (bias 16383). Every double converts exactly, so
 * storing and loading again gives back the same double. Loading rounds to 53 bits. */
static inline void fpu_store80(uint32_t a, double v) {
    uint64_t bits; memcpy(&bits, &v, 8);
    uint64_t frac = bits & 0xfffffffffffffull, mant;
    uint32_t e = (uint32_t)(bits >> 52) & 0x7ff, e80;
    if (e == 0 && frac == 0) { mant = 0; e80 = 0; }
    else if (e == 0) { /* double denormal: normal in 80 bits */
        int n = __builtin_clzll(frac);
        mant = frac << n; e80 = (uint32_t)(16383 - 1074 + 63 - n);
    } else if (e == 0x7ff) { mant = 1ull << 63 | frac << 11; e80 = 0x7fff; }
    else { mant = 1ull << 63 | frac << 11; e80 = e - 1023 + 16383; }
    M64(a) = mant;
    M16(a + 8) = (uint16_t)((bits >> 63) << 15 | e80);
}
static inline double fpu_load80(uint32_t a) {
    uint64_t mant = M64(a);
    uint32_t se = M16(a + 8), e = se & 0x7fff;
    double v;
    if (e == 0x7fff) {
        if ((mant << 1) == 0) v = INFINITY;
        else { uint64_t b = 0x7ff0000000000000ull | 1ull << 51 | (mant << 1) >> 12; memcpy(&v, &b, 8); }
    } else v = ldexp((double)mant, (int)e - 16383 - 63); /* includes zero */
    return se & 0x8000 ? -v : v;
}

/* fnstenv/fnsave write the tag word: 2 bits per physical register,
 * 00 valid, 01 zero, 10 special (NaN, infinity), 11 empty. */
static inline uint16_t fpu_tag_word(Cpu *c) {
    uint16_t tw = 0;
    for (int i = 0; i < 8; i++) {
        double v = c->fpu.st[i];
        uint16_t t = !(c->fpu.full >> i & 1) ? 3 : v == 0 ? 1 : !isfinite(v) ? 2 : 0;
        tw |= (uint16_t)(t << (2 * i));
    }
    return tw;
}
/* The 28-byte environment in 32-bit format: control, status, tag word (each in the low half of
 * a 32-bit slot), then the last instruction and operand pointers (written as 0: unused here). */
static inline void fpu_fnstenv(Cpu *c, uint32_t a) {
    M32(a) = 0xffff0000u | c->fpu.control;
    M32(a + 4) = 0xffff0000u | fpu_status(c);
    M32(a + 8) = 0xffff0000u | fpu_tag_word(c);
    for (uint32_t i = 12; i < 28; i += 4) M32(a + i) = 0;
    c->fpu.control |= 0x3f; /* fnstenv masks all exceptions */
}
static inline void fpu_fldenv(Cpu *c, uint32_t a) {
    c->fpu.control = M16(a);
    uint16_t s = M16(a + 4), tw = M16(a + 8);
    c->fpu.status = s & ~0x3800; c->fpu.top = (s >> 11) & 7;
    c->fpu.full = 0;
    for (int i = 0; i < 8; i++) if (((tw >> (2 * i)) & 3) != 3) c->fpu.full |= 1u << i;
}
/* fnsave: the environment, then ST(0)..ST(7) as 80-bit values (108 bytes); then fninit. */
static inline void fpu_fnsave(Cpu *c, uint32_t a) {
    fpu_fnstenv(c, a);
    for (int i = 0; i < 8; i++) fpu_store80(a + 28 + 10 * (uint32_t)i, ST(i));
    fpu_init(c);
}
static inline void fpu_frstor(Cpu *c, uint32_t a) {
    fpu_fldenv(c, a);
    for (int i = 0; i < 8; i++) ST(i) = fpu_load80(a + 28 + 10 * (uint32_t)i);
}

/* MMX: every MMX instruction makes ST(0) physical register 0 and marks all 8 registers full;
 * emms marks them all empty again. That's what the real CPU does to the x87 state. */
static inline void mmx_enter(Cpu *c) { c->fpu.top = 0; c->fpu.full = 0xff; }
static inline void mmx_emms(Cpu *c) { c->fpu.top = 0; c->fpu.full = 0; }

/* MMX arithmetic on four 16-bit lanes (Intel's manual): results wrap around in each lane;
 * shifts by more than 15 (63 for psllq) give 0. Lane values go through uint32_t, so a product
 * like 0xffff * 0xffff can't overflow C's int. pmullw keeps the low 16 bits of each product,
 * which are the same for signed and unsigned lanes. */
static inline uint64_t mmx_lanes(uint64_t a, uint64_t b, int op) {
    uint64_t r = 0;
    for (int i = 0; i < 64; i += 16) {
        uint32_t x = (uint16_t)(a >> i), y = (uint16_t)(b >> i);
        uint32_t v = op == 0 ? x + y : x * y;
        r |= (uint64_t)(uint16_t)v << i;
    }
    return r;
}
static inline uint64_t mmx_paddw(uint64_t a, uint64_t b) { return mmx_lanes(a, b, 0); }
static inline uint64_t mmx_pmullw(uint64_t a, uint64_t b) { return mmx_lanes(a, b, 1); }
static inline uint64_t mmx_psrlw(uint64_t a, uint32_t n) {
    uint64_t r = 0;
    if (n > 15) return 0;
    for (int i = 0; i < 64; i += 16) r |= (uint64_t)(uint16_t)((uint16_t)(a >> i) >> n) << i;
    return r;
}
static inline uint64_t mmx_psllw(uint64_t a, uint32_t n) {
    uint64_t r = 0;
    if (n > 15) return 0;
    for (int i = 0; i < 64; i += 16) r |= (uint64_t)(uint16_t)((uint32_t)(uint16_t)(a >> i) << n) << i;
    return r;
}
static inline uint64_t mmx_psllq(uint64_t a, uint32_t n) { return n > 63 ? 0 : a << n; }

/* Math instructions. fsin/fcos/fptan leave values of 2^63 and more alone and set C2 ("reduce
 * the argument first"); otherwise C2 is cleared. */
static inline void fpu_fsin(Cpu *c) {
    if (fabs(ST(0)) >= 9223372036854775808.0) { fpu_cc(c, (c->fpu.status & FPU_CC) | FPU_C2); return; }
    ST(0) = sin(ST(0)); fpu_cc(c, c->fpu.status & FPU_CC & ~FPU_C2);
}
static inline void fpu_fcos(Cpu *c) {
    if (fabs(ST(0)) >= 9223372036854775808.0) { fpu_cc(c, (c->fpu.status & FPU_CC) | FPU_C2); return; }
    ST(0) = cos(ST(0)); fpu_cc(c, c->fpu.status & FPU_CC & ~FPU_C2);
}
static inline void fpu_fptan(Cpu *c) { /* ST(0) = tan, then push 1.0 */
    if (fabs(ST(0)) >= 9223372036854775808.0) { fpu_cc(c, (c->fpu.status & FPU_CC) | FPU_C2); return; }
    ST(0) = tan(ST(0)); fpu_cc(c, c->fpu.status & FPU_CC & ~FPU_C2); fpu_push(c, 1.0);
}
static inline void fpu_fpatan(Cpu *c) { ST(1) = atan2(ST(1), ST(0)); fpu_pop(c); }
static inline void fpu_fyl2x(Cpu *c) { ST(1) = ST(1) * log2(ST(0)); fpu_pop(c); }
static inline void fpu_f2xm1(Cpu *c) { ST(0) = expm1(ST(0) * 0.69314718055994530942); }
static inline void fpu_fscale(Cpu *c) { /* ST(0) * 2^(ST(1) rounded toward zero) */
    double n = trunc(ST(1));
    ST(0) = ldexp(ST(0), n > 100000 ? 100000 : n < -100000 ? -100000 : (int)n);
}
static inline void fpu_frndint(Cpu *c) { ST(0) = fpu_round(c, ST(0)); }
/* fprem: the remainder of ST(0) / ST(1) with the quotient rounded toward zero (C's fmod, which
 * is exact). The low 3 bits of the quotient go to C0 (bit 2), C3 (bit 1), C1 (bit 0). Real x87
 * only reduces partially when the exponents differ by 64 or more (C2 = 1, and the program loops);
 * here the result is always complete, which gives the program the same final answer. */
static inline void fpu_fprem(Cpu *c) {
    double x = ST(0), y = ST(1), r = fmod(x, y);
    uint32_t q = 0;
    if (isfinite(x) && y != 0 && isfinite(y)) {
        double r8 = fmod(x, 8 * y);            /* (q mod 8) * y + r, exactly */
        q = (uint32_t)fabs(trunc((r8 - r) / y)) & 7;
    }
    ST(0) = r;
    fpu_cc(c, (q & 4 ? FPU_C0 : 0) | (q & 2 ? FPU_C3 : 0) | (q & 1 ? FPU_C1 : 0));
}

/* ---- Conditions (jcc, setcc) ----------------------------------------------------------- */
#define CC_O(f)  ((f).of)
#define CC_NO(f) (!(f).of)
#define CC_B(f)  ((f).cf)                      /* below (unsigned <)  */
#define CC_AE(f) (!(f).cf)
#define CC_E(f)  ((f).zf)
#define CC_NE(f) (!(f).zf)
#define CC_BE(f) ((f).cf | (f).zf)             /* below or equal      */
#define CC_A(f)  (!((f).cf | (f).zf))          /* above (unsigned >)  */
#define CC_S(f)  ((f).sf)
#define CC_NS(f) (!(f).sf)
#define CC_P(f)  ((f).pf)
#define CC_NP(f) (!(f).pf)
#define CC_L(f)  ((f).sf != (f).of)            /* less (signed <)     */
#define CC_GE(f) ((f).sf == (f).of)
#define CC_LE(f) ((f).zf | ((f).sf != (f).of)) /* less or equal       */
#define CC_G(f)  (!((f).zf | ((f).sf != (f).of)))

#endif

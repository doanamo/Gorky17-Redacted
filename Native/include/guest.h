/* guest.h: everything generated code needs. Hand-written, not derived from the game.
 *
 * The "guest" is the original 32-bit x86 program. Its memory is one 4 GB block reserved by
 * the runtime: guest address a lives at host address mem + a (Recompiler/Design.md, section 2).
 * Its registers live in a Cpu struct, one per thread (section 3).
 */
#ifndef GUEST_H
#define GUEST_H

#include <stddef.h>
#include <stdint.h>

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

/* x87 floating-point state (section 6). Filled in at milestone M4. */
typedef struct Fpu {
    double st[8];
    uint32_t top;
    uint16_t control, status, tag;
} Fpu;

/* One general register with its 16-bit and 8-bit parts. x86 and arm64 are both little-endian,
 * so the low byte (al) is the first byte of eax and the next one (ah) the second: writing c->al
 * changes only the low 8 bits of c->eax, exactly like on x86. */
#define GUEST_REG(r32, r16, lo, hi) \
    union { uint32_t r32; uint16_t r16; struct { uint8_t lo, hi; }; }

typedef struct Cpu {
    GUEST_REG(eax, ax, al, ah);
    GUEST_REG(ecx, cx, cl, ch);
    GUEST_REG(edx, dx, dl, dh);
    GUEST_REG(ebx, bx, bl, bh);
    union { uint32_t esp; uint16_t sp; }; /* these four have no 8-bit parts in 32-bit x86 */
    union { uint32_t ebp; uint16_t bp; };
    union { uint32_t esi; uint16_t si; };
    union { uint32_t edi; uint16_t di; };
    Flags flags;      /* flags passed between functions (see Flags) */
    uint32_t df;      /* direction flag (cld/std), used by string instructions */
    Fpu fpu;
    uint32_t fs_base; /* per-thread data block (fs:[0]) */
} Cpu;

/* ---- Guest memory ---------------------------------------------------------------------- */

/* Start of the 4 GB guest memory block, set by the runtime at startup. */
extern uint8_t *mem;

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

/* Stop with a message: something the original program would crash on, or a recompiler gap. */
_Noreturn void rt_fatal(Cpu *c, uint32_t addr, const char *what);

/* ---- Stack ----------------------------------------------------------------------------- */

/* The value is computed before esp changes, so `push esp` and `push [esp+4]` work like on x86. */
static inline void push32(Cpu *c, uint32_t v) { c->esp -= 4; M32(c->esp) = v; }
static inline uint32_t pop32(Cpu *c) { uint32_t v = M32(c->esp); c->esp += 4; return v; }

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

/* Multiplication: carry and overflow say "the result did not fit in the lower half". */
static inline void mul32(Cpu *c, Flags *f, uint32_t b) {        /* edx:eax = eax * b */
    uint64_t r = (uint64_t)c->eax * b;
    c->eax = (uint32_t)r; c->edx = (uint32_t)(r >> 32);
    f->cf = f->of = c->edx != 0; szp32(f, c->eax); f->af = 0;
}
static inline void mul8(Cpu *c, Flags *f, uint8_t b) {          /* ax = al * b */
    c->ax = (uint16_t)(c->al * b);
    f->cf = f->of = c->ah != 0; szp8(f, c->al); f->af = 0;
}
static inline void imul32_wide(Cpu *c, Flags *f, uint32_t b) {  /* edx:eax = eax * b, signed */
    int64_t r = (int64_t)(int32_t)c->eax * (int32_t)b;
    c->eax = (uint32_t)r; c->edx = (uint32_t)((uint64_t)r >> 32);
    f->cf = f->of = r != (int32_t)r; szp32(f, c->eax); f->af = 0;
}
static inline void imul8_wide(Cpu *c, Flags *f, uint8_t b) {     /* ax = al * b, signed */
    int16_t r = (int16_t)((int8_t)c->al * (int8_t)b);
    c->ax = (uint16_t)r;
    f->cf = f->of = r != (int8_t)r; szp8(f, c->al); f->af = 0;
}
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
    return f->cf | 2u | f->pf << 2 | f->af << 4 | f->zf << 6 | f->sf << 7 | 1u << 9 | c->df << 10 | f->of << 11;
}
static inline void set_eflags(Cpu *c, Flags *f, uint32_t v) {
    f->cf = v & 1; f->pf = (v >> 2) & 1; f->af = (v >> 4) & 1; f->zf = (v >> 6) & 1;
    f->sf = (v >> 7) & 1; c->df = (v >> 10) & 1; f->of = (v >> 11) & 1;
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

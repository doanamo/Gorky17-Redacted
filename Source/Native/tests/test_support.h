/* test_support.h: shared by the C tests that run recompiled game code from the whole game
 * (game.o): guest memory with the exe loaded, and calls the way x86 code makes them.
 * Each test defines `mem`, `rt_dispatch_external` and `rt_fatal` itself.
 */
#ifndef TEST_SUPPORT_H
#define TEST_SUPPORT_H

#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include "guest.h"

/* Reserve the 4 GB guest memory and copy the exe's headers and every section to image base +
 * its address, the way the runtime will (switch tables and constants are read from there). */
static inline int load_exe(const char *path) {
    mem = mmap(NULL, 1ull << 32, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANON, -1, 0);
    if (mem == MAP_FAILED) { perror("mmap"); return 0; }
    FILE *fp = fopen(path, "rb");
    if (!fp) { perror(path); return 0; }
    fseek(fp, 0, SEEK_END);
    long size = ftell(fp);
    fseek(fp, 0, SEEK_SET);
    uint8_t *file = malloc((size_t)size);
    if (fread(file, 1, (size_t)size, fp) != (size_t)size) { fclose(fp); return 0; }
    fclose(fp);
    uint32_t pe, base, opt, first;
    uint16_t count, opt_size;
    memcpy(&pe, file + 0x3c, 4);
    memcpy(&count, file + pe + 6, 2);
    memcpy(&opt_size, file + pe + 20, 2);
    opt = pe + 24;
    memcpy(&base, file + opt + 28, 4);
    first = opt + opt_size;
    uint32_t headers; /* Windows maps the headers too (the import table is found through them) */
    memcpy(&headers, file + opt + 60, 4);
    memcpy(mem + base, file, headers);
    for (int i = 0; i < count; i++) {
        uint32_t va, raw_size, raw_off, s = first + 40u * (uint32_t)i;
        memcpy(&va, file + s + 12, 4);
        memcpy(&raw_size, file + s + 16, 4);
        memcpy(&raw_off, file + s + 20, 4);
        memcpy(mem + base + va, file + raw_off, raw_size);
    }
    free(file);
    return 1;
}

/* Imports, the way the runtime will handle them (Design section 8): every entry of the import
 * address table gets a placeholder address IMPORT_BASE + n, so a call through it reaches
 * rt_dispatch_external, which can tell which Windows function was meant (import_name). */
enum { IMPORT_BASE = 0xffff0000u, MAX_IMPORTS = 1024 };
static char import_names[MAX_IMPORTS][64];
static uint32_t import_count;

static inline void load_imports(void) {
    const uint32_t base = 0x400000;
    uint32_t pe = M32(base + 0x3c), dir = base + M32(base + pe + 24 + 96 + 8);
    for (; M32(dir + 12) != 0; dir += 20) {             /* one descriptor per DLL, until Name = 0 */
        uint32_t names = M32(dir) ? M32(dir) : M32(dir + 16), iat = base + M32(dir + 16);
        for (uint32_t i = 0; M32(base + names + 4 * i) != 0; i++) {
            uint32_t entry = M32(base + names + 4 * i), n = import_count++;
            if (entry & 0x80000000u) snprintf(import_names[n], 64, "ordinal %u", entry & 0xffff);
            else snprintf(import_names[n], 64, "%s", (const char *)&M8(base + entry + 2));
            M32(iat + 4 * i) = IMPORT_BASE + n;
        }
    }
}
static inline const char *import_name(uint32_t addr) {
    return addr >= IMPORT_BASE && addr - IMPORT_BASE < import_count ? import_names[addr - IMPORT_BASE] : NULL;
}

/* For an import implemented in the test: the arguments, and returning like stdcall. */
static inline uint32_t arg(Cpu *c, int n) { return M32(c->esp + 4 + 4 * (uint32_t)n); }
static inline void stdcall_return(Cpu *c, int args, uint32_t value) { c->eax = value; c->esp += 4 + 4 * (uint32_t)args; }

/* Hooks (guest.h): nothing to do in the tests, the originals run. Weak, so a test can define
 * its own. */
__attribute__((weak)) void rt_entered(Cpu *c, uint32_t function) { (void)c; (void)function; }
__attribute__((weak)) int rt_replaced(Cpu *c, uint32_t function) { (void)c; (void)function; return 0; }
/* A continuation (rt_continue): no runtime frames to drop in the tests. */
__attribute__((weak)) void rt_continuing(Cpu *c, uint32_t function, uint32_t target) { (void)c; (void)function; (void)target; }
/* Width patches (hooks.txt `width`): no widescreen, the original 640. */
__attribute__((weak)) uint32_t rt_frame_extra(void) { return 0; }
/* The shadow texture's row copy (render/shadows/penumbra.rs): 0, the copied code's own copy. */
__attribute__((weak)) int rt_shadow_texels(uint32_t dst, uint32_t src, uint32_t steps) { (void)dst; (void)src; (void)steps; return 0; }

static Cpu cpu;
static const uint32_t STACK = 0x00200000; /* guest stack top */
static int failures, bad_stack;

static inline void report(const char *name, int bad, int cases) {
    printf("  %-4s %-32s %d cases\n", bad ? "FAIL" : "ok", name, cases);
    failures += bad != 0;
}

/* Call through dispatch(), like the game's indirect calls: arguments and return address on
 * the guest stack. `callee_pops`: stdcall (the function removes its arguments). */
static inline uint32_t call_at(uint32_t addr, int callee_pops, int n, const uint32_t *args) {
    Cpu *c = &cpu;
    c->esp = STACK;
    for (int i = n - 1; i >= 0; i--) push32(c, args[i]);
    push32(c, 0xdeadbeef);
    dispatch(c, addr);
    if (c->esp != (callee_pops ? STACK : STACK - 4u * (uint32_t)n)) bad_stack++;
    return c->eax;
}

static uint64_t rng = 0x853c49e6748fea9bu;
static inline uint32_t rnd(void) { rng ^= rng << 13; rng ^= rng >> 7; rng ^= rng << 17; return (uint32_t)rng; }

#endif

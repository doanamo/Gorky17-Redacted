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

/* Reserve the 4 GB guest memory and copy every section of the exe to image base + its
 * address, the way the runtime will (switch tables and constants are read from there). */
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

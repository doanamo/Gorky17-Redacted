/* test_mov_ret.c: runs translated functions that use only mov and ret (milestone M1) and
 * checks what they did.
 *
 * Reserves the 4 GB guest memory like the runtime will (one mmap; macOS only backs the pages
 * that are touched), puts a fake call on the guest stack, calls the translated function and
 * checks registers and memory afterwards. Prints "ok"/"FAIL" lines; exit code 1 on failure.
 */
#include <stdio.h>
#include <sys/mman.h>
#include "guest.h"

uint8_t *mem;

void f_00406200(Cpu *c);
void f_00406210(Cpu *c);
void f_0040a3f0(Cpu *c);

static int failures;

static void check(const char *what, uint32_t got, uint32_t expected) {
    printf("  %-4s %-45s got 0x%x, expected 0x%x\n", got == expected ? "ok" : "FAIL", what, got, expected);
    failures += got != expected;
}

/* What an x86 `call` does before the function runs: push the return address. */
static void push_return(Cpu *c) {
    c->esp -= 4;
    M32(c->esp) = 0xdeadbeef;
}

int main(void) {
    mem = mmap(NULL, 1ull << 32, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANON, -1, 0);
    if (mem == MAP_FAILED) {
        perror("mmap");
        return 1;
    }
    Cpu cpu = {0};
    Cpu *c = &cpu;
    c->esp = 0x00200000; /* a guest stack somewhere in free memory */

    /* f_00406200: mov eax,[esp+4]; mov [51C7B8h],eax; ret   -- a setter: global = argument */
    c->esp -= 4;
    M32(c->esp) = 1234; /* push the argument */
    push_return(c);
    f_00406200(c);
    check("f_00406200 stores its argument in 0x51c7b8", M32(0x51c7b8), 1234);
    check("f_00406200 leaves the argument in eax", c->eax, 1234);
    check("f_00406200 pops only the return address", c->esp, 0x00200000 - 4);
    c->esp += 4; /* the caller removes its argument (cdecl) */

    /* f_00406210: mov dword ptr [51C7B8h],0FFFFFFFEh; ret */
    push_return(c);
    f_00406210(c);
    check("f_00406210 stores -2 in 0x51c7b8", M32(0x51c7b8), 0xfffffffe);
    check("f_00406210 restores esp", c->esp, 0x00200000);

    /* f_0040a3f0: mov eax,[54B164h]; ret   -- a getter */
    M32(0x54b164) = 0x12345678;
    push_return(c);
    f_0040a3f0(c);
    check("f_0040a3f0 returns the global 0x54b164 in eax", c->eax, 0x12345678);
    check("f_0040a3f0 restores esp", c->esp, 0x00200000);

    printf("%s\n", failures ? "test_mov_ret: FAILED" : "test_mov_ret: all checks ok");
    return failures != 0;
}

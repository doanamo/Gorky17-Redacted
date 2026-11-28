/* cpu_layout.c: the Cpu struct's layout as the C compiler sees it, for the Rust runtime.
 *
 * The bridge (Source/Bridge/src/machine.rs) has its own copy of the Cpu struct from guest.h.
 * A copy can silently drift out of step, so at startup the bridge compares its sizes and
 * offsets with these and refuses to run if any differs.
 */
#include <stddef.h>
#include "guest.h"

void rt_cpu_layout(uint32_t out[8]) {
    out[0] = sizeof(Cpu);
    out[1] = offsetof(Cpu, esp);
    out[2] = offsetof(Cpu, flags);
    out[3] = offsetof(Cpu, df);
    out[4] = offsetof(Cpu, fpu);
    out[5] = offsetof(Cpu, fs_base);
    out[6] = offsetof(Cpu, resume);
    out[7] = sizeof(Fpu);
}

/* copied_code.h: shared by copied_code.c (the table and routing of code the game copies into
 * .data) and copied_spans.c (the span routines of the software 3D renderer). */
#ifndef COPIED_CODE_H
#define COPIED_CODE_H

#include "guest.h"

/* One routine the game copies: runs with the copy's address, reading its patched values. */
typedef void (*CopiedRun)(Cpu *c, uint32_t copy);

/* The 16 span routines (copied_spans.c), named by what they draw. */
void span_lit_zwrite(Cpu *c, uint32_t copy);
void span_lit_ztest(Cpu *c, uint32_t copy);
void span_lit(Cpu *c, uint32_t copy);
void span_keyed_ztest(Cpu *c, uint32_t copy);
void span_darken_ztest(Cpu *c, uint32_t copy);
void span_lit_zwrite_stipple(Cpu *c, uint32_t copy);
void span_lit_ztest_stipple(Cpu *c, uint32_t copy);
void span_lit_stipple(Cpu *c, uint32_t copy);
void span_keyed_ztest_stipple(Cpu *c, uint32_t copy);
void span_shaded_zwrite(Cpu *c, uint32_t copy);
void span_shaded_ztest(Cpu *c, uint32_t copy);
void span_shaded_zwrite_stipple(Cpu *c, uint32_t copy);
void span_shaded_ztest_stipple(Cpu *c, uint32_t copy);
void span_translucent_ztest(Cpu *c, uint32_t copy);
void span_additive_ztest(Cpu *c, uint32_t copy);
void span_additive(Cpu *c, uint32_t copy);

#endif

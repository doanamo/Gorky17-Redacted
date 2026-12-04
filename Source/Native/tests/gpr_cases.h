/* gpr_cases.h: integer instructions for test_locals.c, which runs each one translated twice, with
 * the general registers in the Cpu and in a generated function's locals (GPR_LOCALS), and
 * compares the results. `recompiler snippets` translates the bytes (32-bit code) and checks that
 * one instruction has the form in the second column (for integer instructions: the mnemonic).
 *
 * CASE(name, "form", setup, bytes...)
 *   setup: S_ANY     random registers; ebx points at test memory, esp at a test stack
 *          S_STRING  also esi and edi in the test memory, ecx a small count, df random
 *          S_DIV     edx below ecx, so the unsigned quotient fits
 *          S_IDIV    edx the sign of eax (cdq) and ecx a small nonzero number, so it fits
 * The cases cover what the locals change: the 8- and 16-bit parts, the stack helpers, the
 * multiply helpers' local forms, and the helpers that still work on the Cpu (division, string
 * instructions, flags, cpuid) between GPR_OUT and GPR_IN.
 */
CASE(push_eax,      "push",    S_ANY,    0x50)
CASE(push_esp,      "push",    S_ANY,    0x54)
CASE(push_m32,      "push",    S_ANY,    0xff, 0x33)
CASE(pop_ecx,       "pop",     S_ANY,    0x59)
CASE(pop_m32_esp,   "pop",     S_ANY,    0x8f, 0x44, 0x24, 0x04)
CASE(mov_al_ah,     "mov",     S_ANY,    0x88, 0xe0)
CASE(mov_ah_bl,     "mov",     S_ANY,    0x88, 0xdc)
CASE(mov_ax_bx,     "mov",     S_ANY,    0x66, 0x89, 0xd8)
CASE(movzx_eax_ah,  "movzx",   S_ANY,    0x0f, 0xb6, 0xc4)
CASE(movsx_ecx_bx,  "movsx",   S_ANY,    0x0f, 0xbf, 0xcb)
CASE(add_al_ah,     "add",     S_ANY,    0x00, 0xe0)
CASE(inc_ah,        "inc",     S_ANY,    0xfe, 0xc4)
CASE(xor_ah_ah,     "xor",     S_ANY,    0x30, 0xe4)
CASE(shl_ax_cl,     "shl",     S_ANY,    0x66, 0xd3, 0xe0)
CASE(lea,           "lea",     S_ANY,    0x8d, 0x44, 0x8b, 0x04)
CASE(mov_m8_dh,     "mov",     S_ANY,    0x88, 0x33)
CASE(mul_ecx,       "mul",     S_ANY,    0xf7, 0xe1)
CASE(mul_cl,        "mul",     S_ANY,    0xf6, 0xe1)
CASE(imul_ecx,      "imul",    S_ANY,    0xf7, 0xe9)
CASE(imul_cl,       "imul",    S_ANY,    0xf6, 0xe9)
CASE(imul_eax_ecx,  "imul",    S_ANY,    0x0f, 0xaf, 0xc1)
CASE(div_ecx,       "div",     S_DIV,    0xf7, 0xf1)
CASE(idiv_ecx,      "idiv",    S_IDIV,   0xf7, 0xf9)
CASE(cdq,           "cdq",     S_ANY,    0x99)
CASE(rep_movsb,     "movsb",   S_STRING, 0xf3, 0xa4)
CASE(rep_movsd,     "movsd",   S_STRING, 0xf3, 0xa5)
CASE(rep_stosd,     "stosd",   S_STRING, 0xf3, 0xab)
CASE(repne_scasb,   "scasb",   S_STRING, 0xf2, 0xae)
CASE(sahf,          "sahf",    S_ANY,    0x9e)
CASE(pushfd,        "pushfd",  S_ANY,    0x9c)
CASE(popfd,         "popfd",   S_ANY,    0x9d)
CASE(cpuid,         "cpuid",   S_ANY,    0x0f, 0xa2)
CASE(sete_al,       "sete",    S_ANY,    0x0f, 0x94, 0xc0)
/* A frame: push ebx; mov ebx, esp; mov eax, [ebx]; add esp, 8; pop ebx; sub esp, 4 */
CASE(frame,         "mov",     S_ANY,    0x53, 0x89, 0xe3, 0x8b, 0x03, 0x83, 0xc4, 0x08, 0x5b, 0x83, 0xec, 0x04)

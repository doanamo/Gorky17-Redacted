#!/bin/bash
# Tests the recompiler: translates test functions, compiles them with clang (all warnings are
# errors) and runs the hand-written C tests in Source/Native/tests/; checks the coverage report; runs
# Build.sh into its own folder and checks the result. Prints "ok"/"DIFF" lines like the
# analysis scripts; exit code 1 if anything differs.
#
# Usage (from the project folder): Tools/Recompiler/TestRecompiler.sh [--build Dir] [OutputDir]
# Default output: Build/Tests (the game build goes to <OutputDir>/Build).
# --build Dir: check this fresh build of the current sources, made by someone else (TestRuntime.sh's
# `build` group), instead of making one: waits for <Dir>.done, reads its log <Dir>/../build_game.txt.
# Needs the gorky17.exe that Tools/Analysis/Data was made from (Tools/Analysis/Scripts/AnalysisData.sh).
# The comparisons with real x86 instructions (flags, string instructions, x87) run x86_64 builds
# under Rosetta; without Rosetta (macOS 27.2.1 removed it) those 19 checks are skipped. They all
# passed while it was installed (Recompiler.md, Tests).
set -euo pipefail

root="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$root"
shared_build=
if [ "${1:-}" = --build ]; then shared_build="$2"; shift 2; fi
out="${1:-Build/Tests}"
mkdir -p "$out"
EXE="$(Tools/GameFolder.sh)/gorky17.exe"  # the game the player chose (the setting game-folder)
FUNCS=Tools/Analysis/Data/Functions.json
EXCEPTIONS=Tools/Analysis/Data/Exceptions.json
Tools/Analysis/Scripts/AnalysisData.sh check "$EXE"  # the exe the data was made from, or stop
RC=Tools/Recompiler/target/release/recompiler
CC="clang -std=c11 -O2 -Wall -Wextra -Werror -ISource/Native/include"
source Tools/Analysis/Scripts/Expect.sh
num() { grep -E "$2" "$1" | head -1 | grep -oE "$3" | head -1 | grep -oE '[0-9]+$'; }

echo "== Build the recompiler (offline: only crates already in the Cargo cache)"
cargo build --release --offline --quiet --manifest-path Tools/Recompiler/Cargo.toml

echo "== mov and ret: translate three simple functions, compile, run (milestone M1)"
$RC translate "$EXE" "$FUNCS" "$EXCEPTIONS" "$out/mov_ret.c" 0x406200 0x406210 0x40a3f0
expect "mov/ret: functions generated"     "$(grep -c '^void f_.*{$' "$out/mov_ret.c" | tr -d ' ')" 3
$CC -c "$out/mov_ret.c" -o "$out/mov_ret.o"
expect "mov/ret: clang compiles the C"    "$(test -s "$out/mov_ret.o" && echo yes)" yes
$CC Source/Native/tests/test_mov_ret.c "$out/mov_ret.o" -o "$out/test_mov_ret"
"$out/test_mov_ret" > "$out/test_mov_ret.txt" || true
expect "mov/ret: test checks failed"      "$(grep -c FAIL "$out/test_mov_ret.txt" | tr -d ' ')" 0
expect "mov/ret: test checks passed"      "$(grep -c '^  ok' "$out/test_mov_ret.txt" | tr -d ' ')" 7
# An instruction without a rule (here SSE's addps, which the game doesn't use) must be refused
# with a clear message, not translated wrongly.
echo 'CASE(unsupported, "addps xmm0,xmm1", 0x0f, 0x58, 0xc1)' > "$out/unsupported_cases.h"
expect "unsupported instruction reported" "$($RC snippets "$out/unsupported_cases.h" "$out/unsupported.c" 2>&1 | grep -c 'unsupported instruction addps' | tr -d ' ')" 1

# Rosetta: can this Mac run x86_64 programs?
rosetta=$(arch -x86_64 /usr/bin/true 2>/dev/null && echo yes || echo no)
NO_ROSETTA="Rosetta is not installed (not needed by the game)"

if [ $rosetta = yes ]; then
echo "== Flag helpers against real x86 instructions (x86_64 build, runs under Rosetta)"
clang -arch x86_64 -std=c11 -O1 -Wall -Wextra -Werror -ISource/Native/include Source/Native/tests/test_flags.c -o "$out/test_flags"
"$out/test_flags" > "$out/test_flags.txt" || true
expect "flags: instructions compared"     "$(grep -cE '^  (ok|FAIL)' "$out/test_flags.txt" | tr -d ' ')" 51
expect "flags: mismatches"                "$(grep -c '^  FAIL' "$out/test_flags.txt" | tr -d ' ')" 0

echo "== String instructions against real x86 instructions (x86_64 build, runs under Rosetta; milestone M4)"
clang -arch x86_64 -std=c11 -O1 -Wall -Wextra -Werror -ISource/Native/include Source/Native/tests/test_string_instructions.c -o "$out/test_string_instructions"
"$out/test_string_instructions" > "$out/test_string_instructions.txt" || true
expect "strings: forms compared"          "$(grep -cE '^  (ok|FAIL)' "$out/test_string_instructions.txt" | tr -d ' ')" 30
expect "strings: mismatches"              "$(grep -c '^  FAIL' "$out/test_string_instructions.txt" | tr -d ' ')" 0
# The test must notice mistakes: build it against copies of guest.h with one deliberate bug each
# and count the failing checks (each bug should fail exactly the forms it affects).
mkdir -p "$out/mutations"
mutation() { # <sed edit> -> number of failing checks
    sed "$1" Source/Native/include/guest.h > "$out/mutations/guest.h"
    if cmp -s "$out/mutations/guest.h" Source/Native/include/guest.h; then echo "not applied"; return; fi
    clang -arch x86_64 -std=c11 -O1 -I"$out/mutations" -ISource/Native/include Source/Native/tests/test_string_instructions.c -o "$out/mutations/test"
    "$out/mutations/test" 2>/dev/null | grep -c '^  FAIL' | tr -d ' '
}
expect "strings: bug caught: direction flag ignored" "$(mutation 's/return c->df ? 0u - bytes : bytes;/return bytes;/')" 30
expect "strings: bug caught: repe stops like repne"  "$(mutation '/repe_scas##N(Cpu/,/repne_scas/s/if (!f->zf) break;/if (f->zf) break;/')" 3
expect "strings: bug caught: rep one element short"  "$(mutation 's/while (c->ecx) { stos##N(c); c->ecx--; }/if (c->ecx > 1) c->ecx--; while (c->ecx) { stos##N(c); c->ecx--; }/')" 3
expect "strings: bug caught: cmps operands swapped"  "$(mutation 's/sub##N(f, (T)ACC(c->esi), (T)ACC(c->edi));/sub##N(f, (T)ACC(c->edi), (T)ACC(c->esi));/')" 9
else
echo "== Flags and string instructions against real x86 instructions"
skip "flags against real x86" 2 "$NO_ROSETTA"
skip "string instructions against real x86" 6 "$NO_ROSETTA"
fi

echo "== C library functions from the game against the Mac's C library (milestone M2)"
$RC translate "$EXE" "$FUNCS" "$EXCEPTIONS" "$out/library_functions.c" \
    0x4f6e00 0x4f6fc0 0x4f72b0 0x4f9990 0x4fb0d0 0x4fca60 0x4fcad0 0x500d10 0x501740
$CC Source/Native/tests/test_library_functions.c "$out/library_functions.c" -o "$out/test_library_functions"
"$out/test_library_functions" > "$out/test_library_functions.txt" || true
expect "library: functions compared"      "$(grep -cE '^  (ok|FAIL) +[_a-z]' "$out/test_library_functions.txt" | tr -d ' ')" 10
expect "library: mismatches"              "$(grep -c '^  FAIL' "$out/test_library_functions.txt" | tr -d ' ')" 0

echo "== Coverage report over all functions"
$RC report "$EXE" "$FUNCS" "$EXCEPTIONS" > "$out/report.txt"
L=$out/report.txt
# Added: 2 call targets inside other functions, 86 functions found only through pointers
# (function::missing_code_pointers: 83 in Ghidra's code, 3 more in code found that way).
expect "functions (Ghidra's + added)"     "$(num $L 'RESULT functions' 'functions=[0-9]+')" 8439
expect "functions added by the recompiler" "$(num $L 'RESULT functions' 'added=[0-9]+')" 88
expect "functions found through pointers" "$(num $L 'RESULT from-pointers' 'from-pointers=[0-9]+')" 83
expect "pointers into uncovered code left" "$(num $L 'RESULT from-pointers' 'pointers-left=[0-9]+')" 0
expect "functions fully translated"       "$(num $L 'RESULT functions' 'complete=[0-9]+')" 8439
expect "instructions"                     "$(num $L 'RESULT instructions' 'instructions=[0-9]+')" 292847
expect "instructions not translated yet"  "$(num $L 'RESULT instructions' 'untranslated=[0-9]+')" 0
expect "kinds of instructions missing"    "$(grep -E '^ +[0-9]+ +[0-9]+ +[0-9]+  instruction ' $L | wc -l | tr -d ' ')" 0
expect "control-flow gaps"                "$(grep -E '^ +[0-9]+ +[0-9]+ +[0-9]+  ' $L | grep -vc '  instruction ' | tr -d ' ')" 0
expect "shared code: functions with copies" "$(num $L 'RESULT shared-code' 'with-copies=[0-9]+')" 107
expect "shared code: copied instructions" "$(num $L 'RESULT shared-code' 'copied-instructions=[0-9]+')" 3282
expect "switch jumps"                     "$(num $L 'RESULT switch-jumps' 'switch-jumps=[0-9]+')" 103
expect "switch jumps with a bound"        "$(num $L 'RESULT switch-jumps' 'with-bound=[0-9]+')" 81
expect "switch tables scanned: memcpy"    "$(grep -c 'table scanned.*f_004f6a90' $L | tr -d ' ')" 11
expect "switch tables scanned: memmove"   "$(grep -c 'table scanned.*f_004f95d0' $L | tr -d ' ')" 11
expect "functions taking flags"           "$(grep 'RESULT flags-taken-by' $L | cut -d= -f2)" 0x4f894d
expect "functions returning flags"        "$(grep 'RESULT flags-returned-by' $L | cut -d= -f2)" 0x4feed5,0x4fef18
expect "flags read after indirect calls"  "$(grep 'RESULT flags-after-indirect' $L | cut -d= -f2)" 0
expect "functions with a resume point"    "$(num $L 'RESULT resume-functions' 'resume-functions=[0-9]+')" 19
expect "continuations after a catch"      "$(num $L 'RESULT resume-functions' 'continuations=[0-9]+')" 21
expect "resume point of the cache (0x410bb0)" "$(grep 'resume point in f_00410bb0' $L | sed 's/.*continues at //')" 0x410ce0
expect "x87 and MMX forms used by the game" "$(grep 'RESULT fpu-forms' $L | cut -d= -f2)" 97

echo "== x87 and MMX: every form the game uses, recompiled, against the real x87 (x86_64 build, runs under Rosetta; milestone M4)"
$RC snippets Source/Native/tests/fpu_cases.h "$out/fpu_snippets.c" > "$out/fpu_forms.txt"
expect "x87: test cases"                  "$(wc -l < "$out/fpu_forms.txt" | tr -d ' ')" 86
# The MMX forms of the cross-fade routine 0x480f90 (copied code) and fldl2e (0x4fec31) are tested
# by known answers (known_answer_cases.h, below), which run without Rosetta.
$RC snippets Source/Native/tests/known_answer_cases.h "$out/known_snippets.c" > "$out/known_forms.txt"
expect "x87: forms used but not tested"   "$(comm -23 <(grep '^fpu form' $L | sed -E 's/^fpu form +[0-9]+  //' | sort) <(cat "$out/fpu_forms.txt" "$out/known_forms.txt" | sed 's/^form //' | sort -u) | paste -sd, -)" ""
if [ $rosetta = yes ]; then
FPU_CC="clang -arch x86_64 -std=c11 -O1 -Wall -Wextra -Werror -ISource/Native/tests"
$FPU_CC -ISource/Native/include Source/Native/tests/test_fpu.c "$out/fpu_snippets.c" -o "$out/test_fpu"
"$out/test_fpu" > "$out/test_fpu.txt" 2> "$out/test_fpu_errors.txt" || true
expect "x87: forms compared"              "$(grep -cE '^  (ok|FAIL)' "$out/test_fpu.txt" | tr -d ' ')" 86
expect "x87: mismatches"                  "$(grep -c '^  FAIL' "$out/test_fpu.txt" | tr -d ' ')" 0
# The test must notice mistakes, in the helpers (guest.h) and in the recompiler's rules (the
# generated snippets): one deliberate bug each; the names of the failing cases are compared.
mkdir -p "$out/fpu_mutations"
fpu_mutation() { # <guest|snippets> <sed edit> -> names of the failing cases
    cp Source/Native/include/guest.h "$out/fpu_mutations/guest.h"
    cp "$out/fpu_snippets.c" "$out/fpu_mutations/snippets.c"
    local f="$out/fpu_mutations/snippets.c" orig="$out/fpu_snippets.c"
    if [ "$1" = guest ]; then f="$out/fpu_mutations/guest.h"; orig=Source/Native/include/guest.h; fi
    sed -i '' "$2" "$f"
    if cmp -s "$f" "$orig"; then echo "not applied"; return; fi
    $FPU_CC -I"$out/fpu_mutations" -ISource/Native/include Source/Native/tests/test_fpu.c "$out/fpu_mutations/snippets.c" -o "$out/fpu_mutations/test"
    "$out/fpu_mutations/test" 2>/dev/null | grep '^  FAIL' | awk '{print $2}' | paste -sd, -
}
expect "x87: bug caught: fsubr operands swapped"   "$(fpu_mutation snippets 's/ST(2) = ST(0) - ST(2);/ST(2) = ST(2) - ST(0);/')" fsubr_sti_st0
expect "x87: bug caught: faddp without the pop"    "$(fpu_mutation snippets '/snippet_faddp_sti_st0/,/^}/s/ fpu_pop(c);//')" faddp_sti_st0
expect "x87: bug caught: fdivr not reversed"       "$(fpu_mutation snippets '/snippet_fdivr_m32/,/^}/s/(double)MF32(c->eax) \/ ST(0)/ST(0) \/ (double)MF32(c->eax)/')" fdivr_m32
expect "x87: bug caught: fiadd reads unsigned"     "$(fpu_mutation snippets '/snippet_fiadd_m32/,/^}/s/(int32_t)M32/(uint32_t)M32/')" fiadd_m32
expect "x87: bug caught: compare less/greater"     "$(fpu_mutation guest 's/fpu_cc(c, a > b ? 0 : a < b ? FPU_C0 : /fpu_cc(c, a < b ? 0 : a > b ? FPU_C0 : /')" fcom_m32,fcom_m64,fcom_st0_sti,fcomp_m32,fcomp_m64,fcomp_st0_sti,fcompp,ftst
expect "x87: bug caught: round down as truncate"   "$(fpu_mutation guest 's/case 1: return floor(v);/case 1: return trunc(v);/')" fistp_m32,fistp_m64,frndint
expect "x87: bug caught: 80-bit exponent"          "$(fpu_mutation guest 's/e80 = e - 1023 + 16383;/e80 = e - 1023 + 16382;/')" fstp_m80,fnsave_m864
expect "x87: bug caught: tag word for zero"        "$(fpu_mutation guest 's/uint16_t t = !(c->fpu.full >> i \& 1) ? 3 : v == 0 ? 1 :/uint16_t t = !(c->fpu.full >> i \& 1) ? 3 : v == 0 ? 0 :/')" fnstenv_m224,fnsave_m864
expect "x87: bug caught: fxam sign lost"           "$(fpu_mutation guest 's/else fpu_cc(c, FPU_C2 | sign);/else fpu_cc(c, FPU_C2);/')" fxam
else
skip "x87 and MMX against the real x87" 11 "$NO_ROSETTA"
fi

echo "== Known answers: MMX for the cross-fade, fldl2e (known_answer_cases.h; no Rosetta needed)"
expect "known answers: test cases"        "$(wc -l < "$out/known_forms.txt" | tr -d ' ')" 17
$CC -ISource/Native/tests Source/Native/tests/test_known_answers.c "$out/known_snippets.c" -o "$out/test_known_answers"
"$out/test_known_answers" > "$out/test_known_answers.txt" || true
expect "known answers: checks passed"     "$(grep -c '^  ok' "$out/test_known_answers.txt" | tr -d ' ')" 17
expect "known answers: checks failed"     "$(grep -c '^  FAIL' "$out/test_known_answers.txt" | tr -d ' ')" 0
known_mutation() { # <snippets|guest> <sed edit> -> names of the failing cases
    mkdir -p "$out/known_mutations"
    cp "$out/known_snippets.c" "$out/known_mutations/snippets.c"
    cp Source/Native/include/guest.h "$out/known_mutations/guest.h"
    local f="$out/known_mutations/$1.c"; [ "$1" = guest ] && f="$out/known_mutations/guest.h"
    sed -i '' "$2" "$f"
    $CC -I"$out/known_mutations" -ISource/Native/tests Source/Native/tests/test_known_answers.c "$out/known_mutations/snippets.c" -o "$out/known_mutations/test"
    "$out/known_mutations/test" | grep '^  FAIL' | awk '{print $2}' | paste -sd, - || true
}
expect "known answers: bug caught: pmullw adds"     "$(known_mutation snippets '/snippet_pmullw/,/^}/s/mmx_pmullw/mmx_paddw/')" pmullw
expect "known answers: bug caught: paddw subtracts" "$(known_mutation guest 's/uint32_t v = op == 0 ? x + y : x \* y;/uint32_t v = op == 0 ? x - y : x * y;/')" paddw
expect "known answers: bug caught: movd keeps the upper half" "$(known_mutation snippets '/snippet_movd_eax/,/^}/s/= (uint64_t)c->eax;/= (c->fpu.mm[0] \& 0xffffffff00000000ull) | c->eax;/')" movd_eax
expect "known answers: bug caught: fldl2e as a float" "$(known_mutation snippets '/snippet_fldl2e/,/^}/s/fpu_push(c, 1.44269504088896340736);/fpu_push(c, 1.44269504088896340736f);/')" fldl2e

echo "== Registers and x87 stack in locals: x87 forms, integer instructions, calls, against the code on the Cpu (no Rosetta needed)"
$RC snippets Source/Native/tests/gpr_cases.h "$out/gpr_snippets.c" > "$out/gpr_forms.txt"
expect "locals: integer test cases"       "$(wc -l < "$out/gpr_forms.txt" | tr -d ' ')" 34
$CC -ISource/Native/tests Source/Native/tests/test_locals.c "$out/fpu_snippets.c" "$out/gpr_snippets.c" -o "$out/test_locals"
"$out/test_locals" > "$out/test_locals.txt" || true
expect "locals: checks passed"            "$(grep -c '^  ok' "$out/test_locals.txt" | tr -d ' ')" 122
expect "locals: checks failed"            "$(grep -c '^  FAIL' "$out/test_locals.txt" | tr -d ' ')" 0
locals_mutation() { # <guest|snippets> <sed edit> -> names of the failing cases
    local d="$out/locals_mutations"
    mkdir -p "$d"
    cp Source/Native/include/guest.h "$d/guest.h"
    cp "$out/gpr_snippets.c" "$d/gpr_snippets.c"
    local f="$d/gpr_snippets.c" orig="$out/gpr_snippets.c"
    if [ "$1" = guest ]; then f="$d/guest.h"; orig=Source/Native/include/guest.h; fi
    sed -i '' "$2" "$f"
    if cmp -s "$f" "$orig"; then echo "not applied"; return; fi
    # The mutated guest.h first: $CC's own -I would find the original.
    clang -std=c11 -O2 -Wall -Wextra -Werror -I"$d" -ISource/Native/include -ISource/Native/tests Source/Native/tests/test_locals.c "$out/fpu_snippets.c" "$d/gpr_snippets.c" -o "$d/test"
    "$d/test" | grep '^  FAIL' | awk '{print $2}' | paste -sd, - || true
}
expect "locals: bug caught: callee's x87 top ignored" "$(locals_mutation guest 's/x87_t0 = (c->fpu.top - x87_d) \& 7;/x87_t0 = c->fpu.top;/')" calls_with_hints,calls_with_wrong_hints
expect "locals: bug caught: x87 full not rotated back (cases)" "$(locals_mutation guest 's/c->fpu.full = x87_rotate(x87_full, x87_t0);/c->fpu.full = x87_full;/' | tr , '\n' | wc -l | tr -d ' ')" 119
expect "locals: bug caught: x87 push leaves a register empty" "$(locals_mutation guest 's/x87_s\[x87_d\] = v_; x87_full |= 1u << x87_d;/x87_s[x87_d] = v_;/')" fld_m32,fld_m64,fld_m80,fld_st0,fld_sti,fild_m32,fild_m64,fldz,fld1,fldpi
# Division and cpuid work on the Cpu itself (between GPR_OUT and GPR_IN), so only the local forms miss edx.
expect "locals: bug caught: edx not written back" "$(locals_mutation guest 's/c->eax = r.eax; c->ecx = r.ecx; c->edx = r.edx;/c->eax = r.eax; c->ecx = r.ecx;/')" mul_ecx,imul_ecx,cdq
expect "locals: bug caught: registers not read after a helper" "$(locals_mutation snippets '/snippet_local_idiv_ecx/,/^}/s/ GPR_IN();//')" idiv_ecx

echo "== The whole game: Build.sh into a build folder of this test run"
if [ -n "$shared_build" ]; then
B=$shared_build
build_log="$(dirname "$B")/build_game.txt"
until [ -e "$B.done" ]; do sleep 0.2; done
else
rm -rf "$out/Build/Generated" "$out/Build/Objects"  # a fresh build (FFmpeg is kept): Build.sh would otherwise reuse them
B=$out/Build
build_log="$out/build_game.txt"
Source/Build.sh "$B" > "$build_log" 2>&1 || true
fi
expect "build: C files"                   "$(ls "$B/Generated"/*.c | wc -l | tr -d ' ')" 30
expect "build: files that fail to compile" "$(grep -c FAILED "$B/Objects/compile.txt" | tr -d ' ')" 0
expect "build: functions in game.o"       "$(nm "$B/Objects/game.o" | grep -c ' T _f_' | tr -d ' ')" 8439
expect "build: dispatch's longest search" "$(grep 'RESULT dispatch-longest-search' "$build_log" | cut -d= -f2)" 8
# __stack_chk_*: the C library's stack guard, for the few functions whose x87 locals stay an
# array on the host stack (Recompiler.md, "x87 stack in locals").
expect "build: needs from the runtime"    "$(nm -u "$B/Objects/game.o" | sed 's/^_//' | paste -sd, -)" __stack_chk_fail,__stack_chk_guard,_setjmp,atan2,cos,expm1,fmod,ldexp,log2,mem,rt_continue,rt_dispatch_external,rt_entered,rt_fatal,rt_frame_extra,rt_replaced,rt_resume_pop,rt_resume_push,sin,tan
# Width patches (hooks.txt `width`, widescreen): each named immediate becomes
# (value + rt_frame_extra()); a patch on an instruction without that immediate, or on an
# address that is no instruction, stops the build.
expect "build: width patches"             "$(grep -oE 'width patches: [0-9]+' "$B/Objects/generate.txt" | grep -oE '[0-9]+')" 69
expect "build: patched, x1 x2 x960 x1/2 x1920 x3840"  "$(cat "$B/Generated"/code_*.c | grep -c '+ rt_frame_extra())' | tr -d ' ') $(cat "$B/Generated"/code_*.c | grep -c '+ 2u \* rt_frame_extra())' | tr -d ' ') $(cat "$B/Generated"/code_*.c | grep -c '+ 960u \* rt_frame_extra())' | tr -d ' ') $(cat "$B/Generated"/code_*.c | grep -c '+ rt_frame_extra() / 2u)' | tr -d ' ') $(cat "$B/Generated"/code_*.c | grep -c '+ 1920u \* rt_frame_extra())' | tr -d ' ') $(cat "$B/Generated"/code_*.c | grep -c '+ 3840u \* rt_frame_extra())' | tr -d ' ')" "20 21 12 10 5 1"
printf '0x0045165a width 0x123 wrong_value\n' > "$out/bad_width.txt"
code=0; $RC generate "$EXE" Tools/Analysis/Data/Functions.json Tools/Analysis/Data/Exceptions.json "$out/BadWidth" "$out/bad_width.txt" > "$out/bad_width_out.txt" 2>&1 || code=$?
expect "build: a wrong width patch stops" "$code $(grep -c 'no immediate 0x123u' "$out/bad_width_out.txt" | tr -d ' ')" "2 1"
printf '0x0045165b width 0x280 not_an_instruction\n' > "$out/bad_width.txt"
code=0; $RC generate "$EXE" Tools/Analysis/Data/Functions.json Tools/Analysis/Data/Exceptions.json "$out/BadWidth" "$out/bad_width.txt" > "$out/bad_width_out.txt" 2>&1 || code=$?
expect "build: a width patch off an instruction stops" "$code $(grep -c 'not an instruction' "$out/bad_width_out.txt" | tr -d ' ')" "2 1"
expect "build: native.o provides"         "$(nm "$B/Objects/native.o" | grep ' T ' | sed 's/.* _//' | paste -sd, -)" rt_RaiseException,rt_RtlUnwind,rt_continue,rt_copied_code,rt_copied_code_print,rt_cpu_layout,rt_exit_thread,rt_generated_code,rt_generated_code_describe,rt_generated_code_wide,rt_guard_low_memory,rt_nested_handler,rt_resume_pop,rt_resume_push,rt_run_thread,rt_set_fault_report,span_additive,span_additive_ztest,span_darken_ztest,span_keyed_ztest,span_keyed_ztest_stipple,span_lit,span_lit_stipple,span_lit_ztest,span_lit_ztest_stipple,span_lit_zwrite,span_lit_zwrite_stipple,span_shaded_ztest,span_shaded_ztest_stipple,span_shaded_zwrite,span_shaded_zwrite_stipple,span_translucent_ztest

echo "== Switch tables, shared code and dispatch, linked against the whole game (milestone M3)"
$CC Source/Native/tests/test_control_flow.c "$B/Objects/game.o" "$B/Objects/native.o" -o "$out/test_control_flow"
"$out/test_control_flow" "$EXE" > "$out/test_control_flow.txt" || true
expect "control flow: checks"             "$(grep -cE '^  (ok|FAIL)' "$out/test_control_flow.txt" | tr -d ' ')" 5
expect "control flow: mismatches"         "$(grep -c '^  FAIL' "$out/test_control_flow.txt" | tr -d ' ')" 0

echo "== The game's memset, memcpy and memmove (rep stosd/movsd, backward copies) against the Mac's (milestone M4)"
$CC Source/Native/tests/test_memory_functions.c "$B/Objects/game.o" "$B/Objects/native.o" -o "$out/test_memory_functions"
"$out/test_memory_functions" "$EXE" > "$out/test_memory_functions.txt" || true
expect "memory functions: checks"         "$(grep -cE '^  (ok|FAIL)' "$out/test_memory_functions.txt" | tr -d ' ')" 5
expect "memory functions: mismatches"     "$(grep -c '^  FAIL' "$out/test_memory_functions.txt" | tr -d ' ')" 0

echo "== The game's own CPU detection sees a Pentium II with MMX, without SSE (milestone M4)"
$CC Source/Native/tests/test_cpu_detection.c "$B/Objects/game.o" "$B/Objects/native.o" -o "$out/test_cpu_detection"
"$out/test_cpu_detection" "$EXE" > "$out/test_cpu_detection.txt" 2>&1 || true
expect "cpu detection: checks"            "$(grep -cE '^  (ok|FAIL)' "$out/test_cpu_detection.txt" | tr -d ' ')" 8
expect "cpu detection: mismatches"        "$(grep -c '^  FAIL' "$out/test_cpu_detection.txt" | tr -d ' ')" 0
# Without the EFLAGS ID bit kept by popfd, the game would think the CPU has no cpuid (a 486).
# Rebuild only the C file with the detection against a guest.h with that bug, and expect it.
mkdir -p "$out/cpu_mutation"
sed 's/    c->eflags_other = v \& (1u << 18 | 1u << 21);/    c->eflags_other = 0;/' Source/Native/include/guest.h > "$out/cpu_mutation/guest.h"
detection_file=$(grep -l '^void f_00470750(Cpu \*restrict c) {' "$B/Generated"/code_*.c)
clang -std=c11 -O2 -I"$out/cpu_mutation" -I"$B/Generated" -c "$detection_file" -o "$out/cpu_mutation/detection.o"
ld -r -o "$out/cpu_mutation/game.o" "$out/cpu_mutation/detection.o" $(ls "$B/Objects"/code_*.o "$B/Objects/dispatch.o" | grep -v "/$(basename "$detection_file" .c).o$")
$CC Source/Native/tests/test_cpu_detection.c "$out/cpu_mutation/game.o" "$B/Objects/native.o" -o "$out/cpu_mutation/test"
expect "cpu detection: bug caught: popfd forgets the ID bit" "$("$out/cpu_mutation/test" "$EXE" 2>/dev/null | grep '^  FAIL' | sed -E 's/^  FAIL +//; s/ +[0-9]+ cases$//' | paste -sd, -)" "cpuid available (ID bit, 0x470750),detects a Pentium II,detects MMX,detects no SSE"

echo "== One C++ throw/catch path of the game end to end: the resource cache (milestone M5)"
$CC Source/Native/tests/test_exceptions.c "$B/Objects/game.o" "$B/Objects/native.o" -o "$out/test_exceptions"
"$out/test_exceptions" "$EXE" > "$out/test_exceptions.txt" 2>&1 || true
expect "exceptions: checks"               "$(grep -cE '^  (ok|FAIL)' "$out/test_exceptions.txt" | tr -d ' ')" 15
expect "exceptions: mismatches"           "$(grep -c '^  FAIL' "$out/test_exceptions.txt" | tr -d ' ')" 0
# The test must notice mistakes in Source/Native/src/exceptions.c: rebuild it with one bug each.
mkdir -p "$out/exception_mutations"
exception_mutation() { # <sed edit> -> the failing checks, or the fatal error if it stops
    sed "$1" Source/Native/src/exceptions.c > "$out/exception_mutations/exceptions.c"
    if cmp -s "$out/exception_mutations/exceptions.c" Source/Native/src/exceptions.c; then echo "not applied"; return; fi
    $CC -c "$out/exception_mutations/exceptions.c" -o "$out/exception_mutations/native.o"
    $CC Source/Native/tests/test_exceptions.c "$B/Objects/game.o" "$out/exception_mutations/native.o" -o "$out/exception_mutations/test"
    "$out/exception_mutations/test" "$EXE" > "$out/exception_mutations/out.txt" 2>&1
    { grep '^  FAIL' "$out/exception_mutations/out.txt" | sed -E 's/^  FAIL +//; s/ +[0-9]+ cases$//'; grep -o 'rt_fatal at .*' "$out/exception_mutations/out.txt"; } | paste -sd, -
}
expect "exceptions: bug caught: no Windows record around handlers" "$(exception_mutation 's/    M32(c->fs_base) = own;$/    (void)own;/; s/    M32(c->fs_base) = M32(own); .*$/    ;/')" "failed load: handler chain restored"
expect "exceptions: bug caught: wrong frame for the resume point" "$(exception_mutation 's/r->entry_esp == c->ebp + 4/r->entry_esp == c->ebp + 8/')" "rt_fatal at 0x410ce0: continuation without a resume point"

expect_summary "TestRecompiler"

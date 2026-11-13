#!/bin/bash
# Tests the recompiler: translates test functions, compiles them with clang (all warnings are
# errors) and runs the hand-written C tests in Source/Native/tests/; checks the coverage report; runs
# BuildGame.sh into its own folder and checks the result. Prints "ok"/"DIFF" lines like the
# analysis scripts; exit code 1 if anything differs.
#
# Usage (from the project folder): Tools/Recompiler/TestRecompiler.sh [OutputDir]
# Default output: Build/Tests (the game build goes to <OutputDir>/Build).
# Needs Tools/Analysis/Output/Functions.json and Exceptions.json (RebuildAnalysis.sh, RunReports.sh) and
# Rosetta (for the tests against real x86).
set -euo pipefail

root="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$root"
out="${1:-Build/Tests}"
mkdir -p "$out"
EXE=Game/gorky17.exe
FUNCS=Tools/Analysis/Output/Functions.json
EXCEPTIONS=Tools/Analysis/Output/Exceptions.json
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
expect "functions (Ghidra's + added)"     "$(num $L 'RESULT functions' 'functions=[0-9]+')" 8353
expect "functions added by the recompiler" "$(num $L 'RESULT functions' 'added=[0-9]+')" 2
expect "functions fully translated"       "$(num $L 'RESULT functions' 'complete=[0-9]+')" 8353
expect "instructions"                     "$(num $L 'RESULT instructions' 'instructions=[0-9]+')" 289969
expect "instructions not translated yet"  "$(num $L 'RESULT instructions' 'untranslated=[0-9]+')" 0
expect "kinds of instructions missing"    "$(grep -E '^ +[0-9]+ +[0-9]+ +[0-9]+  instruction ' $L | wc -l | tr -d ' ')" 0
expect "control-flow gaps"                "$(grep -E '^ +[0-9]+ +[0-9]+ +[0-9]+  ' $L | grep -vc '  instruction ' | tr -d ' ')" 0
expect "shared code: functions with copies" "$(num $L 'RESULT shared-code' 'with-copies=[0-9]+')" 21
expect "shared code: copied instructions" "$(num $L 'RESULT shared-code' 'copied-instructions=[0-9]+')" 404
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
expect "x87 and MMX forms used by the game" "$(grep 'RESULT fpu-forms' $L | cut -d= -f2)" 86

echo "== x87 and MMX: every form the game uses, recompiled, against the real x87 (x86_64 build, runs under Rosetta; milestone M4)"
$RC snippets Source/Native/tests/fpu_cases.h "$out/fpu_snippets.c" > "$out/fpu_forms.txt"
expect "x87: test cases"                  "$(wc -l < "$out/fpu_forms.txt" | tr -d ' ')" 86
expect "x87: forms used but not tested"   "$(comm -23 <(grep '^fpu form' $L | sed -E 's/^fpu form +[0-9]+  //' | sort) <(sed 's/^form //' "$out/fpu_forms.txt" | sort) | wc -l | tr -d ' ')" 0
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

echo "== The whole game: BuildGame.sh into a build folder of this test run"
./BuildGame.sh "$out/Build" > "$out/build_game.txt" 2>&1 || true
B=$out/Build
expect "build: C files"                   "$(ls "$B/Generated"/*.c | wc -l | tr -d ' ')" 29
expect "build: files that fail to compile" "$(grep -c FAILED "$B/Objects/compile.txt" | tr -d ' ')" 0
expect "build: functions in game.o"       "$(nm "$B/Objects/game.o" | grep -c ' T _f_' | tr -d ' ')" 8353
expect "build: needs from the runtime"    "$(nm -u "$B/Objects/game.o" | sed 's/^_//' | paste -sd, -)" _setjmp,atan2,cos,expm1,fmod,ldexp,log2,mem,rt_continue,rt_dispatch_external,rt_entered,rt_fatal,rt_resume_pop,rt_resume_push,sin,tan
expect "build: native.o provides"         "$(nm "$B/Objects/native.o" | grep ' T ' | sed 's/.* _//' | paste -sd, -)" rt_RaiseException,rt_RtlUnwind,rt_continue,rt_cpu_layout,rt_nested_handler,rt_resume_pop,rt_resume_push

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
detection_file=$(grep -l '^void f_00470750(Cpu \*c) {' "$B/Generated"/code_*.c)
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

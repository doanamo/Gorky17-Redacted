#!/bin/bash
# Tests the recompiler: translates test functions, compiles them with clang (all warnings are
# errors) and runs the hand-written C tests in Native/tests/; checks the coverage report; runs
# BuildGame.sh into its own folder and checks the result. Prints "ok"/"DIFF" lines like the
# analysis scripts; exit code 1 if anything differs.
#
# Usage (from the project folder): Recompiler/TestRecompiler.sh [OutputDir]
# Default output: Build/Tests (the game build goes to <OutputDir>/Build).
# Needs Analysis/Output/Functions.json (RebuildAnalysis.sh) and Rosetta (for test_flags).
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"
out="${1:-Build/Tests}"
mkdir -p "$out"
EXE=Game/gorky17.exe
FUNCS=Analysis/Output/Functions.json
RC=Recompiler/target/release/recompiler
CC="clang -std=c11 -O2 -Wall -Wextra -Werror -INative/include"
source Analysis/Scripts/Expect.sh
num() { grep -E "$2" "$1" | head -1 | grep -oE "$3" | head -1 | grep -oE '[0-9]+$'; }

echo "== Build the recompiler (offline: only crates already in the Cargo cache)"
cargo build --release --offline --quiet --manifest-path Recompiler/Cargo.toml

echo "== mov and ret: translate three simple functions, compile, run (milestone M1)"
$RC translate "$EXE" "$FUNCS" "$out/mov_ret.c" 0x406200 0x406210 0x40a3f0
expect "mov/ret: functions generated"     "$(grep -c '^void f_.*{$' "$out/mov_ret.c" | tr -d ' ')" 3
$CC -c "$out/mov_ret.c" -o "$out/mov_ret.o"
expect "mov/ret: clang compiles the C"    "$(test -s "$out/mov_ret.o" && echo yes)" yes
$CC Native/tests/test_mov_ret.c "$out/mov_ret.o" -o "$out/test_mov_ret"
"$out/test_mov_ret" > "$out/test_mov_ret.txt" || true
expect "mov/ret: test checks failed"      "$(grep -c FAIL "$out/test_mov_ret.txt" | tr -d ' ')" 0
expect "mov/ret: test checks passed"      "$(grep -c '^  ok' "$out/test_mov_ret.txt" | tr -d ' ')" 7
# An FPU function must be refused with a clear message, not translated wrongly.
expect "unsupported x87 reported"         "$($RC translate "$EXE" "$FUNCS" "$out/unsupported.c" 0x40efa0 2>&1 | grep -c 'unsupported instruction fld' | tr -d ' ')" 1

echo "== Flag helpers against real x86 instructions (x86_64 build, runs under Rosetta)"
clang -arch x86_64 -std=c11 -O1 -Wall -Wextra -Werror -INative/include Native/tests/test_flags.c -o "$out/test_flags"
"$out/test_flags" > "$out/test_flags.txt" || true
expect "flags: instructions compared"     "$(grep -cE '^  (ok|FAIL)' "$out/test_flags.txt" | tr -d ' ')" 51
expect "flags: mismatches"                "$(grep -c '^  FAIL' "$out/test_flags.txt" | tr -d ' ')" 0

echo "== C library functions from the game against the Mac's C library (milestone M2)"
$RC translate "$EXE" "$FUNCS" "$out/library_functions.c" \
    0x4f6e00 0x4f6fc0 0x4f72b0 0x4f9990 0x4fb0d0 0x4fca60 0x4fcad0 0x500d10 0x501740
$CC Native/tests/test_library_functions.c "$out/library_functions.c" -o "$out/test_library_functions"
"$out/test_library_functions" > "$out/test_library_functions.txt" || true
expect "library: functions compared"      "$(grep -cE '^  (ok|FAIL) +[_a-z]' "$out/test_library_functions.txt" | tr -d ' ')" 10
expect "library: mismatches"              "$(grep -c '^  FAIL' "$out/test_library_functions.txt" | tr -d ' ')" 0

echo "== Coverage report over all functions"
$RC report "$EXE" "$FUNCS" > "$out/report.txt"
L=$out/report.txt
expect "functions (Ghidra's + added)"     "$(num $L 'RESULT functions' 'functions=[0-9]+')" 8353
expect "functions added by the recompiler" "$(num $L 'RESULT functions' 'added=[0-9]+')" 2
expect "functions fully translated"       "$(num $L 'RESULT functions' 'complete=[0-9]+')" 7484
expect "instructions"                     "$(num $L 'RESULT instructions' 'instructions=[0-9]+')" 289935
expect "instructions not translated yet"  "$(num $L 'RESULT instructions' 'untranslated=[0-9]+')" 23399
expect "integer instructions missing"     "$(grep -E '^ +[0-9]+ +[0-9]+ +[0-9]+  instruction ' $L | grep -vE 'instruction (f[a-z0-9]+|wait|movs[bwd]|stos[bwd]|scas[bwd]|cmps[bwd]|movq|emms|cpuid|xorps)$' | wc -l | tr -d ' ')" 0
expect "control-flow gaps"                "$(grep -E '^ +[0-9]+ +[0-9]+ +[0-9]+  ' $L | grep -vc '  instruction ' | tr -d ' ')" 0
expect "shared code: functions with copies" "$(num $L 'RESULT shared-code' 'with-copies=[0-9]+')" 15
expect "shared code: copied instructions" "$(num $L 'RESULT shared-code' 'copied-instructions=[0-9]+')" 370
expect "switch jumps"                     "$(num $L 'RESULT switch-jumps' 'switch-jumps=[0-9]+')" 103
expect "switch jumps with a bound"        "$(num $L 'RESULT switch-jumps' 'with-bound=[0-9]+')" 81
expect "switch tables scanned: memcpy"    "$(grep -c 'table scanned.*f_004f6a90' $L | tr -d ' ')" 11
expect "switch tables scanned: memmove"   "$(grep -c 'table scanned.*f_004f95d0' $L | tr -d ' ')" 11
expect "functions taking flags"           "$(grep 'RESULT flags-taken-by' $L | cut -d= -f2)" 0x4f894d
expect "functions returning flags"        "$(grep 'RESULT flags-returned-by' $L | cut -d= -f2)" 0x4feed5,0x4fef18
expect "flags read after indirect calls"  "$(grep 'RESULT flags-after-indirect' $L | cut -d= -f2)" 0

echo "== The whole game: BuildGame.sh into a build folder of this test run"
./BuildGame.sh "$out/Build" > "$out/build_game.txt" 2>&1 || true
B=$out/Build
expect "build: C files"                   "$(ls "$B/Generated"/*.c | wc -l | tr -d ' ')" 29
expect "build: files that fail to compile" "$(grep -c FAILED "$B/Objects/compile.txt" | tr -d ' ')" 0
expect "build: functions in game.o"       "$(nm "$B/Objects/game.o" | grep -c ' T _f_' | tr -d ' ')" 8353
expect "build: needs from the runtime"    "$(nm -u "$B/Objects/game.o" | sed 's/^_//' | paste -sd, -)" mem,rt_dispatch_external,rt_fatal

echo "== Switch tables, shared code and dispatch, linked against the whole game (milestone M3)"
$CC Native/tests/test_control_flow.c "$B/Objects/game.o" -o "$out/test_control_flow"
"$out/test_control_flow" "$EXE" > "$out/test_control_flow.txt" || true
expect "control flow: checks"             "$(grep -cE '^  (ok|FAIL)' "$out/test_control_flow.txt" | tr -d ' ')" 5
expect "control flow: mismatches"         "$(grep -c '^  FAIL' "$out/test_control_flow.txt" | tr -d ' ')" 0

expect_summary "TestRecompiler"

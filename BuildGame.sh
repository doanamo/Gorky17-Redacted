#!/bin/bash
# Builds the game from the user's own gorky17.exe:
#   1. the recompiler translates every function into C   -> <BuildDir>/Generated/
#   2. clang compiles each C file (all CPU cores)           -> <BuildDir>/Objects/*.o
#      (code_NNN.c: the functions; dispatch.c: guest address -> function, for indirect calls)
#   3. the objects are combined into one                    -> <BuildDir>/Objects/game.o
#   4. our own C (Source/Native/src: exceptions...) is compiled    -> <BuildDir>/Objects/native.o
#   5. FFmpeg, for the videos (BuildFFmpeg.sh: downloads and builds it once)  -> <BuildDir>/FFmpeg/
#   6. the Rust runtime (Source/Runtime) links them all into the program  -> <BuildDir>/gorky17
#      (FFmpeg's libraries stay separate files, found next to the program: <BuildDir>/FFmpeg/lib)
# Run it from the project folder: <BuildDir>/gorky17 [--trace] [--stop-at-winmain]
# Nothing in <BuildDir> is ever committed: it is the game's code in another form.
#
# Usage (from anywhere): ./BuildGame.sh [BuildDir]      default: Build
# Needs Tools/Analysis/Output/Functions.json and Exceptions.json (Tools/Analysis/Scripts/RebuildAnalysis.sh and
# RunReports.sh) and clang.
set -euo pipefail

root="$(cd "$(dirname "$0")" && pwd)"
cd "$root"
build="${1:-Build}"
EXE=Game/gorky17.exe
FUNCS=Tools/Analysis/Output/Functions.json
EXCEPTIONS=Tools/Analysis/Output/Exceptions.json
RC=Tools/Recompiler/target/release/recompiler
CC="clang -std=c11 -O2 -Wall -Wextra -Werror -ISource/Native/include -I$build/Generated"

echo "== Build the recompiler"
cargo build --release --offline --quiet --manifest-path Tools/Recompiler/Cargo.toml

echo "== Translate gorky17.exe into C"
rm -rf "$build/Generated" "$build/Objects"
mkdir -p "$build/Objects"
$RC generate "$EXE" "$FUNCS" "$EXCEPTIONS" "$build/Generated" Source/Native/hooks.txt | tee "$build/Objects/generate.txt"

echo "== Compile"
# One clang per file, all CPU cores at once; each file is passed as $1.
ls "$build/Generated"/*.c | xargs -P "$(sysctl -n hw.ncpu)" -n 1 sh -c \
    "o=\"$build/Objects/\$(basename \"\$1\" .c)\"; $CC -c \"\$1\" -o \"\$o.o\" 2> \"\$o.log\" || echo \"compile FAILED: \$1 (see \$o.log)\"" _ \
    | tee "$build/Objects/compile.txt"
if grep -q FAILED "$build/Objects/compile.txt"; then
    exit 1
fi

echo "== Combine"
ld -r -o "$build/Objects/game.o" "$build/Objects"/code_*.o "$build/Objects/dispatch.o"
echo "game.o: $(nm "$build/Objects/game.o" | grep -c ' T _f_' | tr -d ' ') functions; needs from the runtime: $(nm -u "$build/Objects/game.o" | sed 's/^_//' | paste -sd, -)"

echo "== Native C (our own code, kept apart from the game's)"
mkdir -p "$build/Objects/Native"
for src in Source/Native/src/*.c; do
    $CC -c "$src" -o "$build/Objects/Native/$(basename "$src" .c).o"
done
ld -r -o "$build/Objects/native.o" "$build/Objects/Native"/*.o
echo "native.o: provides $(nm "$build/Objects/native.o" | grep ' T ' | sed 's/.* _//' | paste -sd, -)"

echo "== FFmpeg (for the videos)"
./BuildFFmpeg.sh "$build"

echo "== The program: the Rust runtime linked with game.o, native.o and FFmpeg"
GORKY_OBJECTS="$(cd "$build/Objects" && pwd)" cargo build --release --offline --quiet --manifest-path Source/Runtime/Cargo.toml
# Never overwrite the file of a running program in place: macOS kills it. Copy to a new file and
# rename it over the old one: the rename is atomic (a relaunch at any moment finds a whole program),
# the old file stays with the running game until it quits, and the next start gets the new one.
cp Source/Runtime/target/release/gorky17 "$build/gorky17.new"
mv -f "$build/gorky17.new" "$build/gorky17"
echo "program: $build/gorky17"

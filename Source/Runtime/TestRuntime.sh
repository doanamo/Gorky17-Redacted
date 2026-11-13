#!/bin/bash
# Tests the runtime (milestone M7): builds the game and the program into a folder of its own,
# runs it, and checks that the native program starts the way Windows would start gorky17.exe and
# reaches WinMain. Prints "ok"/"DIFF" lines like the other test scripts; exit code 1 if anything
# differs.
#
# Usage (from anywhere): Source/Runtime/TestRuntime.sh [OutputDir]      default: Build/Tests/Runtime
# Needs Tools/Analysis/Output (RebuildAnalysis.sh, RunReports.sh: Functions.json, Exceptions.json,
# Logs/StartupPath.txt) and the game in Game/.
set -euo pipefail

root="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$root"
out="${1:-Build/Tests/Runtime}"
mkdir -p "$out"
source Tools/Analysis/Scripts/Expect.sh

echo "== Build the game and the program into $out/Build"
./BuildGame.sh "$out/Build" > "$out/build_game.txt" 2>&1 || true
P="$out/Build/gorky17"
expect "program built"                     "$(test -x "$P" && echo yes)" yes
# The test's own Saves folder: the program must not write anything yet.
rm -rf "$out/Saves"

echo "== Start the program and stop when WinMain starts"
set +e
"$P" --trace --stop-at-winmain --saves "$out/Saves" Game/gorky17.exe > "$out/to_winmain.txt" 2>&1
code=$?
set -e
L="$out/to_winmain.txt"
expect "exit code at WinMain"              "$code" 0
expect "entered WinMain"                   "$(grep -c '^gorky17: entered WinMain (0x004012a0)$' $L | tr -d ' ')" 1
expect "Windows calls before WinMain"      "$(grep -c '^call ' $L | tr -d ' ')" 965
{ grep '^call ' $L || true; } | awk '{print $2}' | sort -u > "$out/functions_before_winmain.txt"
expect "Windows functions before WinMain"  "$(wc -l < "$out/functions_before_winmain.txt" | tr -d ' ')" 32
# All but one were predicted by the static study (StartupPath.py, an upper bound for what it
# follows). GetACP isn't: the C runtime reaches its code-page setup through its own table of
# initializer pointers, and the study doesn't follow calls through pointers.
sed -nE 's/^  ([A-Z0-9]+\.DLL) \([0-9]+\): /\1 /p' Tools/Analysis/Output/Logs/StartupPath.txt \
    | awk '{dll=$1; $1=""; n=split($0, f, ", "); for (i=1;i<=n;i++) { gsub(/^ +| +$/, "", f[i]); print dll "!" f[i] }}' \
    | sort -u > "$out/functions_predicted.txt"
expect "called but not predicted"          "$(comm -23 "$out/functions_before_winmain.txt" "$out/functions_predicted.txt" | paste -sd, -)" 'KERNEL32.DLL!GetACP'
expect "game files read before WinMain"    "$(grep -E '^  CreateFileA' $L | sed 's/^  //' | paste -sd, -)" 'CreateFileA("adjust.dat") -> not found,CreateFileA("adjust.kdt") -> opened'
expect "nothing written (no Saves folder)" "$(test -e "$out/Saves" && echo written || echo none)" none

echo "== Run on: where the stand-ins end (the first Windows function WinMain needs that isn't there yet)"
set +e
"$P" --saves "$out/Saves" Game/gorky17.exe > "$out/run.txt" 2>&1
code=$?
set -e
expect "stops with a clear message"        "$code" 2
expect "first missing Windows function"    "$(grep -oE 'not implemented yet: [A-Z0-9.]+![A-Za-z0-9_]+' "$out/run.txt" | head -1 | sed 's/.*: //')" 'USER32.DLL!LoadCursorA'

echo "== The game folder is untouched"
expect "Game/ unchanged"                   "$(Tools/Analysis/Scripts/VerifyGame.sh 2>&1 | tail -1)" "Game/ is unchanged."

expect_summary "TestRuntime"

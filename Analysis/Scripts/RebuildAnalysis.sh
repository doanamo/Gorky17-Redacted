#!/bin/bash
# Rebuilds the Ghidra analysis of gorky17.exe from scratch: Phase 1 steps 1-7.
# The recipe: every step that changes the Ghidra project, in order, with its inputs.
# See PROJECT.md (Step 1-7 results) for why each step exists.
#
# Usage (from the project folder):
#   Analysis/Scripts/RebuildAnalysis.sh [ProjectDir] [OutputDir]
# Defaults: Analysis/Ghidra and Analysis/Output. The project dir must not already contain
# a Gorky17 project (move or delete it first). Takes a few minutes.
set -euo pipefail

root="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$root"
proj="${1:-Analysis/Ghidra}"
out="${2:-Analysis/Output}"
mkdir -p "$proj" "$out"
out="$(cd "$out" && pwd)"               # scripts need absolute output paths
if [ -e "$proj/Gorky17.gpr" ]; then
    echo "A Gorky17 project already exists in $proj. Move or delete it first." >&2
    exit 1
fi

export JAVA_HOME=/opt/homebrew/opt/openjdk@25/libexec/openjdk.jdk/Contents/Home
H=/opt/homebrew/opt/ghidra/libexec/support/analyzeHeadless
S=Analysis/Ghidra/Scripts
EXE=Game/gorky17.exe

# ghidra <log name> <analyzeHeadless arguments...>: run, keep the log, show our script output
ghidra() {
    local log="$proj/$1.out"; shift
    "$H" "$proj" Gorky17 "$@" > "$log" 2>&1 || { echo "FAILED, see $log" >&2; exit 1; }
    grep -E "^INFO  [A-Za-z]+\.java> " "$log" | sed -E 's/^INFO  [A-Za-z]+\.java> /    /; s/ \(GhidraScript\) *$//' || true
}

echo "== Step 1: import + full auto-analysis"
ghidra Step1Import -import "$EXE" -scriptPath "$S" -postScript PrintStats.java

echo "== Step 2: find vtables (read-only)"
ghidra Step2VTables -process gorky17.exe -noanalysis -readOnly -scriptPath "$S" \
    -postScript FindVTables.java "$out/VTables.json"

echo "== Step 3: functions at vtable targets + callbacks"
python3 -I Analysis/Scripts/MakeVTableTargets.py "$out/VTables.json" "$out/VTableTargets.txt"
# Deliberately WITHOUT -noanalysis, as originally run: Ghidra's second auto-analysis pass
# finds 9 more functions before our script runs.
ghidra Step3CreateFunctions -process gorky17.exe -scriptPath "$S" \
    -postScript CreateFunctions.java "$out/VTableTargets.txt"

echo "== Step 5: functions for startup code + exception handler stubs"
python3 -I Analysis/Scripts/MakeStartupTargets.py "$EXE" "$out/Step5Targets.txt"
ghidra Step5CreateFunctions -process gorky17.exe -noanalysis -scriptPath "$S" \
    -postScript CreateFunctions.java "$out/Step5Targets.txt"

echo "== Step 7: split the 5 stubs that absorbed their tail-call target, re-create lost thunks"
ghidra Step7Split -process gorky17.exe -noanalysis -scriptPath "$S" \
    -postScript SplitTailCalls.java 0x418d20:0x418d30 0x458840:0x458850 0x4c91b0:0x4c91c0 \
    0x4cffd0:0x4d0000 0x4d0020:0x4d0050
printf '0x418d10\n0x4c91a0\n' > "$out/Step7Recreate.txt"
ghidra Step7Recreate -process gorky17.exe -noanalysis -scriptPath "$S" \
    -postScript CreateFunctions.java "$out/Step7Recreate.txt"

echo "== Final: stats + function list (read-only)"
ghidra Final -process gorky17.exe -noanalysis -readOnly -scriptPath "$S" \
    -postScript PrintStats.java -postScript ExportFunctions.java "$out/Functions.json"

echo "Done. Expected: 8,351 functions, 88.8% of .text inside functions."
echo "Compare with: python3 -I Analysis/Scripts/CompareFunctions.py <old Functions.json> $out/Functions.json"

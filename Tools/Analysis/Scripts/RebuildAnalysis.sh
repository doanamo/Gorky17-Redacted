#!/bin/bash
# Rebuilds the Ghidra analysis of gorky17.exe from scratch (Phase 1 steps 1-7) and, at each
# stage, runs the read-only reports whose numbers ANALYSIS.md and PROJECT.md document for that stage.
# Every documented number is checked: "ok" or "DIFF" lines; exit code 1 if anything differs.
# The final-state reports (steps 8-14) are in RunReports.sh.
#
# Usage (from the project folder):
#   Tools/Analysis/Scripts/RebuildAnalysis.sh [OutputDir]
# Default: Tools/Analysis/Output. Everything generated goes into it: the Ghidra project
# (OutputDir/GhidraProject), Ghidra logs and step reports (OutputDir/Logs), and the exports
# (JSON, Decompiled/). The output dir must not already contain a Gorky17 project (move or
# delete it first). Takes about 2 minutes.
set -euo pipefail

root="$(cd "$(dirname "$0")/../../.." && pwd)"
cd "$root"
given="${1:-Tools/Analysis/Output}"
source Tools/Analysis/Scripts/Expect.sh
mkdir -p "$given"
output_dir "$given"                     # $out: absolute, no "." element or space (see Expect.sh)
proj="$out/GhidraProject"
logs="$out/Logs"                        # the checks use it unquoted
mkdir -p "$proj" "$logs"
if [ -e "$proj/Gorky17.gpr" ]; then
    echo "A Gorky17 project already exists in $given/GhidraProject. Move or delete it first." >&2
    exit 1
fi

export JAVA_HOME=/opt/homebrew/opt/openjdk@25/libexec/openjdk.jdk/Contents/Home
H=/opt/homebrew/opt/ghidra/libexec/support/analyzeHeadless
S=Tools/Analysis/Ghidra/Scripts
P="python3 -I Tools/Analysis/Scripts"
EXE="$(Tools/GameFolder.sh)/gorky17.exe"  # the game the player chose (the setting game-folder)

# ghidra <log name> <analyzeHeadless arguments...>: run, keep the log, print our script output
ghidra() {
    local log="$logs/$1.out"; shift
    "$H" "$proj" Gorky17 "$@" > "$log" 2>&1 || { echo "FAILED, see $given/Logs/${log##*/}" >&2; exit 1; }
    grep -E "^INFO  [A-Za-z]+\.java> " "$log" | sed -E 's/^INFO  [A-Za-z]+\.java> //; s/ \(GhidraScript\) *$//' > "$log.txt" || true
}
readonly_run() { local log=$1; shift; ghidra "$log" -process gorky17.exe -noanalysis -readOnly -scriptPath "$S" "$@"; }
# stats <log>: checks PrintStats/PrintGaps numbers in a log
num() { grep -E "$2" "$1" | head -1 | grep -oE "$3" | head -1; }

echo "== Step 1: import + full auto-analysis"
ghidra Step1Import -import "$EXE" -scriptPath "$S" -postScript PrintStats.java
L=$logs/Step1Import.out.txt
expect "step 1 functions"            "$(num $L 'functions total' '[0-9]+')" 5206
expect "step 1 bytes as instructions" "$(num $L 'as instructions' '[0-9]+')" 959105
expect "step 1 bytes inside functions" "$(num $L 'inside functions' '[0-9]+')" 783065
expect "step 1 undefined bytes"       "$(num $L 'undefined  ' '[0-9]+')" 113563

echo "== Step 2: find vtables (read-only)"
readonly_run Step2VTables -postScript FindVTables.java "$out/VTables.json" -postScript PrintGaps.java
L=$logs/Step2VTables.out.txt
expect "step 2 vtables"               "$(num $L 'vtable +[0-9]+ tables' '[0-9]+')" 231
expect "step 2 distinct targets"      "$(num $L 'distinct orphan' '[0-9]+$')" 770
expect "step 2 orphan bytes at vtable targets" "$(num $L 'ORPHAN CODE ranges:' '\([0-9]+ of' | tr -d '( of')" 94672
expect "step 2 orphan bytes"          "$(grep -A1 'ORPHAN CODE (instr' $L | grep -oE 'bytes: [0-9]+' | grep -oE '[0-9]+')" 176040

echo "== Step 3: functions at vtable targets + callbacks"
$P/MakeVTableTargets.py "$out/VTables.json" "$out/VTableTargets.txt"
# Deliberately WITHOUT -noanalysis, as originally run: Ghidra's second auto-analysis pass
# finds 9 more functions before our script runs.
ghidra Step3CreateFunctions -process gorky17.exe -scriptPath "$S" \
    -postScript CreateFunctions.java "$out/VTableTargets.txt"
L=$logs/Step3CreateFunctions.out.txt
expect "step 3 created at vtable targets" "$(num $L 'file targets' 'created [0-9]+' | grep -oE '[0-9]+')" 769
expect "step 3 created at callbacks"      "$(num $L 'callback targets' 'created [0-9]+$' | grep -oE '[0-9]+')" 944

echo "== Step 4: what the orphan code is (read-only, on the step-3 state)"
readonly_run Step4Report -postScript PrintStats.java -postScript PrintGaps.java \
    -postScript ClassifyOrphans.java "$out/Orphans.json"
L=$logs/Step4Report.out.txt
expect "step 3 functions"             "$(num $L 'functions total' '[0-9]+')" 6929
expect "step 3 bytes inside functions" "$(num $L 'inside functions' '[0-9]+')" 932107
expect "step 3 orphan bytes"          "$(grep -A1 'ORPHAN CODE (instr' $L | grep -oE 'bytes: [0-9]+' | grep -oE '[0-9]+')" 28191
$P/OrphanBreakdown.py "$EXE" "$out/Orphans.json" | tee "$logs/Step4Breakdown.txt"
L=$logs/Step4Breakdown.txt
expect "step 4 startup-code bytes"    "$(num $L 'RESULT startup ' 'bytes=[0-9]+' | cut -d= -f2)" 19249
expect "step 4 exception-stub bytes"  "$(num $L 'RESULT exception-stubs' 'bytes=[0-9]+' | cut -d= -f2)" 3640

echo "== Step 5: functions for startup code + exception handler stubs"
$P/MakeStartupTargets.py "$EXE" "$out/Step5Targets.txt"
ghidra Step5CreateFunctions -process gorky17.exe -noanalysis -scriptPath "$S" \
    -postScript CreateFunctions.java "$out/Step5Targets.txt"
L=$logs/Step5CreateFunctions.out.txt
expect "step 5 created"               "$(num $L 'file targets' 'created [0-9]+' | grep -oE '[0-9]+')" 1323
expect "step 5 skipped (inside another function)" "$(num $L 'file targets' 'skipped\) [0-9]+' | grep -oE '[0-9]+$')" 5

echo "== Step 6: what the undefined bytes are (read-only, on the step-5 state)"
readonly_run Step6Report -postScript PrintStats.java -postScript PrintGaps.java \
    -postScript ExportFunctions.java "$out/FunctionsStep5.json" \
    -postScript ExportUndefined.java "$out/Undefined.json"
L=$logs/Step6Report.out.txt
expect "step 5 functions"             "$(num $L 'functions total' '[0-9]+')" 8346
expect "step 5 orphan bytes"          "$(grep -A1 'ORPHAN CODE (instr' $L | grep -oE 'bytes: [0-9]+' | grep -oE '[0-9]+')" 4048
expect "step 6 undefined bytes"       "$(num $L 'undefined  ' '[0-9]+')" 111816
$P/ClassifyUndefined.py "$EXE" "$out/Undefined.json" "$out/UndefinedClassified.json" | tee "$logs/Step6Classify.txt"
expect "step 6 padding bytes"         "$(num $logs/Step6Classify.txt '^padding' '[0-9]+ +[0-9.]+%' | grep -oE '^[0-9]+')" 53508
$P/DeadCodeCheck.py "$EXE" "$out/FunctionsStep5.json" "$out/Undefined.json" "$out/UndefinedClassified.json" | tee "$logs/Step6Dead.txt"
L=$logs/Step6Dead.txt
expect "step 6 never-referenced code ranges" "$(num $L 'never-referenced' 'ranges=[0-9]+' | cut -d= -f2)" 402
expect "step 6 call sites into undecoded code" "$(num $L 'call-sites-into' 'undecoded=[0-9]+' | cut -d= -f2)" 19
expect "step 6 call sites from known functions" "$(num $L 'call-sites-into' 'function=[0-9]+' | cut -d= -f2)" ""

echo "== Step 7: split the 5 stubs that absorbed their tail-call target, re-create lost thunks"
ghidra Step7Split -process gorky17.exe -noanalysis -scriptPath "$S" \
    -postScript SplitTailCalls.java 0x418d20:0x418d30 0x458840:0x458850 0x4c91b0:0x4c91c0 \
    0x4cffd0:0x4d0000 0x4d0020:0x4d0050
printf '0x418d10\n0x4c91a0\n' > "$out/Step7Recreate.txt"
ghidra Step7Recreate -process gorky17.exe -noanalysis -scriptPath "$S" \
    -postScript CreateFunctions.java "$out/Step7Recreate.txt"

echo "== Final: stats + function list (read-only)"
readonly_run Final -postScript PrintStats.java -postScript ExportFunctions.java "$out/Functions.json"
L=$logs/Final.out.txt
expect "final functions"              "$(num $L 'functions total' '[0-9]+')" 8351
expect "final bytes inside functions" "$(num $L 'inside functions' '[0-9]+')" 956492
$P/UnreferencedTables.py "$EXE" "$out/VTables.json" "$out/Functions.json" "$out/Undefined.json" | tee "$logs/Step7Tables.txt"
L=$logs/Step7Tables.txt
expect "step 7 dead-class vtables"    "$(num $L '^RESULT' 'dead-class-vtable=[0-9]+' | cut -d= -f2)" 14
expect "step 7 startup-table pieces"  "$(num $L '^RESULT' 'startup-table=[0-9]+' | cut -d= -f2)" 4
expect "step 7 runtime jump tables"   "$(num $L '^RESULT' 'runtime-jump-table=[0-9]+' | cut -d= -f2)" 2

expect_summary "RebuildAnalysis"

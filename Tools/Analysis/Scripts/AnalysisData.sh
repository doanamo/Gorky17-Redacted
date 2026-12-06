#!/bin/bash
# The recompiler's two analysis inputs, committed in Tools/Analysis/Data so that building needs no
# Ghidra, OpenJDK or Python: Functions.json (each function's entry, address ranges and flags) and
# Exceptions.json (try blocks, catch handlers, the continuation jump). Both are addresses and
# Ghidra's automatic or library names only: no bytes or text of the game. Gorky17.sha256 is the
# SHA-256 of the gorky17.exe they were made from (GOG's, the same in every language).
#
#   check [Exe]          stops with a message unless Exe (default: the game the player chose) is
#                        that gorky17.exe. The build and the tests run it first.
#   update [OutputDir]   copies Functions.json and Exceptions.json from OutputDir (default
#                        Tools/Analysis/Output, after RebuildAnalysis.sh and RunReports.sh) into
#                        Tools/Analysis/Data and records the chosen game's gorky17.exe hash.
#
# Usage (from anywhere): Tools/Analysis/Scripts/AnalysisData.sh check [Exe] | update [OutputDir]
set -euo pipefail
root="$(cd "$(dirname "$0")/../../.." && pwd)"
data="$root/Tools/Analysis/Data"

sha() { shasum -a 256 "$1" | cut -d' ' -f1; }

case "${1:-}" in
    check)
        exe="${2:-$("$root/Tools/GameFolder.sh")/gorky17.exe}"
        want="$(cut -d' ' -f1 "$data/Gorky17.sha256")"
        have="$(sha "$exe")"
        if [ "$have" != "$want" ]; then
            echo "$exe is not the gorky17.exe that Tools/Analysis/Data was made from" >&2
            echo "  (SHA-256 $have, expected $want: GOG's release)." >&2
            echo "  For another release, regenerate the data with Ghidra: Tools/Analysis/Scripts/RebuildAnalysis.sh," >&2
            echo "  RunReports.sh, then Tools/Analysis/Scripts/AnalysisData.sh update." >&2
            exit 1
        fi
        ;;
    update)
        out="${2:-$root/Tools/Analysis/Output}"
        exe="$("$root/Tools/GameFolder.sh")/gorky17.exe"
        mkdir -p "$data"
        cp "$out/Functions.json" "$out/Exceptions.json" "$data/"
        echo "$(sha "$exe")  gorky17.exe" > "$data/Gorky17.sha256"
        echo "Updated Tools/Analysis/Data from $out and $exe"
        ;;
    *)
        echo "usage: $0 check [Exe] | update [OutputDir]" >&2
        exit 2
        ;;
esac

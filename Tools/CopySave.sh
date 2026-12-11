#!/bin/bash
# Copies a save from one saves folder to another, optionally into another slot: the port's archive
# (`3 - Lab.sav`, the quick save 31's `quick.sav`, `battle.sav`), or the original game's loose
# files (`3.sav`, `3.sav.dat`, `3.bmp`, ...), as the game finds it (Source/SaveFile: the loose
# files when there are, else the newest archive). An archive copied into another slot keeps its
# name after the number (`3 - Lab.sav` as 1 is `1 - Lab.sav`; the quick save's is `1.sav`, and
# any copied as 31 is `quick.sav`); the game reads its files by their kind, whatever slot they
# name. Exits 1 when FROM has no such save.
# Usage: Tools/CopySave.sh FROM NAME TO [AS]    NAME, AS: the save as the game names it (1, 31, battle)
#   e.g. Tools/CopySave.sh Saves 31 Build/Repro/QuickSaves 1
set -euo pipefail
from="${1:?usage: Tools/CopySave.sh FROM NAME TO [AS]}"
name="${2:?usage: Tools/CopySave.sh FROM NAME TO [AS]}"
to="${3:?usage: Tools/CopySave.sh FROM NAME TO [AS]}"
as="${4:-$name}"
is_archive() { [ "$(head -c 2 "$1")" = PK ]; }

if [ -f "$from/$name.sav" ] && ! is_archive "$from/$name.sav"; then
    mkdir -p "$to"
    for kind in .sav .sav.dat .bmp .wide.bmp .sav.txt; do
        if [ -f "$from/$name$kind" ]; then cp -p "$from/$name$kind" "$to/$as$kind"; fi
    done
    exit 0
fi
newest=
quick=; if [ "$name" = 31 ]; then quick="$from/quick.sav"; fi
for file in "$from/$name - "*.sav "$from/$name.sav" ${quick:+"$quick"}; do
    if [ -f "$file" ] && is_archive "$file" && { [ -z "$newest" ] || [ "$file" -nt "$newest" ]; }; then newest="$file"; fi
done
[ -n "$newest" ] || { echo "CopySave: no save $name in $from" >&2; exit 1; }
mkdir -p "$to"
base="$(basename "$newest")"
case "$base:$as" in
    quick.sav:31) target=quick.sav ;;
    quick.sav:*) target="$as.sav" ;;
    *:31) target=quick.sav ;;
    *) target="$as${base#"$name"}" ;;
esac
cp -p "$newest" "$to/$target"

#!/bin/bash
# Tests the hand-written C for code the game copies into .data and patches
# (Source/Native/src/copied_code.c) without real x86: the reference is the recompiler's
# translation of the original routine with the same patch values written into a copy of the exe.
# For each set of patch values: make that patched exe in the output folder (never the game folder), check
# the original bytes at the patch spots first, translate the routines from it, compile
# test_copied_code.c with the translation and copied_code.c, run. Also: the C's table of routines
# and patch spots equals what the study (analyzer code-copies) found, and a deliberate mistake in
# the C is caught. Prints "ok"/"DIFF" lines; exit code 1 if anything differs.
#
# Usage (from the project folder): Source/Native/TestCopiedCode.sh [OutputDir]
# Default output: Build/Tests/CopiedCode. Needs the gorky17.exe that Tools/Analysis/Data was made
# from (Tools/Analysis/Scripts/AnalysisData.sh).
set -euo pipefail

root="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$root"
out="${1:-Build/Tests/CopiedCode}"
mkdir -p "$out"
EXE="$(Tools/GameFolder.sh)/gorky17.exe"  # the game the player chose (the setting game-folder)
FUNCS=Tools/Analysis/Data/Functions.json
EXCEPTIONS=Tools/Analysis/Data/Exceptions.json
Tools/Analysis/Scripts/AnalysisData.sh check "$EXE"  # the exe the data was made from, or stop
RC=Tools/Recompiler/target/release/recompiler
AN=Tools/Analysis/Analyzer/target/release/analyzer
CC="clang -std=c11 -O2 -Wall -Wextra -Werror -ISource/Native/include -ISource/Native/tests"
SURFACE_ROUTINES="0x40ca20 0x40caa0 0x40cb20"
FADE=0x480f90
SPAN_ROUTINES="0x43b6c0 0x43b7f0 0x43b920 0x43b9e0 0x43bac0 0x43bbb0 0x43bd00 0x43be40 0x43bf40 0x43c050 0x43c120 0x43c1f0 0x43c2d0 0x43c3b0 0x43c5c0 0x43c780"
ROUTINES="$SURFACE_ROUTINES $FADE $SPAN_ROUTINES"
NATIVE="Source/Native/src/copied_code.c Source/Native/src/copied_spans.c"
# The cross-fade's 18 one-byte patch spots, in order (offsets into 0x480f90; image A's offset is
# a 4-byte spot at +0x47).
FADE_SPOTS="0x66 0x67 0x6a 0x6b 0x75 0x79 0x98 0x99 0x9c 0x9d 0xa7 0xab 0xca 0xcb 0xce 0xcf 0xd9 0xdd"
source Tools/Analysis/Scripts/Expect.sh

echo "== Build the recompiler and the analyzer (offline)"
cargo build --release --offline --quiet --manifest-path Tools/Recompiler/Cargo.toml
cargo build --release --offline --quiet --manifest-path Tools/Analysis/Analyzer/Cargo.toml

# .text starts at file offset 0x1000 for address 0x401000: file offset = address - 0x400000.
offset() { echo $(( $1 - 0x400000 )); }
bytes_at() { xxd -s "$(offset "$1")" -l "$2" -p "$3"; }
put32() { # <file> <address> <value>: little-endian
    local hex; hex=$(printf '%08x' "$3")
    printf "\\x${hex:6:2}\\x${hex:4:2}\\x${hex:2:2}\\x${hex:0:2}" | dd of="$1" bs=1 seek="$(offset "$2")" conv=notrunc 2>/dev/null
}
put8() { # <file> <address> <hex byte>
    printf "\\x$3" | dd of="$1" bs=1 seek="$(offset "$2")" conv=notrunc 2>/dev/null
}

echo "== The C's table equals the study (routines, sizes, buffers, patch spots)"
$AN code-copies "$EXE" "$FUNCS" > "$out/CodeCopies.txt"
# The spots of 0x43c3b0 that f_0043c920 writes for the screen's pixel format (its masks, adds,
# tops, subtractions and shifts, through the copy's address in a stack argument, which the study
# does not follow): offset and size.
FORMAT_SPOTS="0xb2:4 0xbe:4 0xcc:4 0xd5:4 0xde:1 0xee:4 0xfa:4 0x108:4 0x111:4 0x11a:1 0x12a:4 0x136:4 0x144:4 0x14d:4 0x156:1"
study() { # the study's lines for our routines, in the C's format; for 0x43be40 without the
    # four spots the game bug at 0x43d506 writes (patcher f_0043d880, sites 0x43d880-0x43d8cf);
    # for 0x43c3b0 with FORMAT_SPOTS
    for r in $ROUTINES; do
        awk -v r="$r" '/^copy /{on = ($2 == r ":")} on && /^(copy |  patch )/' "$out/CodeCopies.txt" \
            | { if [ "$r" = 0x43be40 ]; then grep -v -E 'at 0x43d8[89abc][0-9a-f]:'; else cat; fi; } \
            | sed -E 's/^(copy 0x[0-9a-f]+: [0-9]+ bytes) by .* to (0x[0-9a-f]+),.*/\1 to \2/; s/^(  patch \+0x[0-9a-f]+ \([0-9]+ bytes\)).*/\1/' | uniq \
            | if [ "$r" = 0x43c3b0 ]; then
                read -r head; echo "$head"
                { cat; for s in $FORMAT_SPOTS; do echo "  patch +${s%%:*} (${s##*:} bytes)"; done; } \
                    | while IFS= read -r line; do o="${line#  patch +0x}"; echo "$((16#${o%% *})) $line"; done | sort -n | cut -d' ' -f2-
              else cat; fi
    done
}
study > "$out/table_study.txt"

echo "== Patched copies of the exe, translated, and the test run for each set of patch values"
# Surface routines, steps / below_a / below_b: the unpatched values; widths 64, 8 and 640 as
# f_0040cba0 computes them (steps = width / 4, below = width * 16, width * 16 + 4); and below_b
# independent of below_a.
SURFACE_SETS=(32:0x100:0x104 16:1024:1028 2:128:132 160:10240:10244 7:0x24:0x10)
# Cross-fade, image A's offset / the 18 bytes (per channel: ModRM and count of the shift of
# image A, the same for image B, the counts after the multiply; d0/d1 shift right, f0/f1 left):
# the unpatched values; all directions flipped; edge counts (0, 15, 16, 0xfd, 0xff); different
# shifts for the two images; the unpatched values with a near image A.
FADE_SETS=(0x96000:d0,07,d1,07,01,01,d0,02,d1,02,06,06,f0,03,f1,03,0b,0b
           0x200:f0,01,f1,01,09,09,f0,04,f1,04,0c,0c,d0,03,d1,03,05,05
           8:d0,00,f1,0f,10,00,f0,10,d1,fd,0f,07,d0,0f,f1,00,00,ff
           0x96000:d0,08,d1,03,02,07,f0,05,f1,06,0a,09,d0,0b,d1,01,04,0e
           0x500:d0,07,d1,07,01,01,d0,02,d1,02,06,06,f0,03,f1,03,0b,0b)
# The span routines' patch values come from the test program itself (--span-patches): built once
# with empty stand-ins for the references, just to print them.
for r in $ROUTINES; do echo "void f_00${r#0x}(Cpu *c) { (void)c; }"; done | sed '1i\
#include "guest.h"
' > "$out/stubs.c"
# shellcheck disable=SC2086
$CC Source/Native/tests/test_copied_code.c $NATIVE "$out/stubs.c" -o "$out/span_patches"
for n in 1 2 3 4 5; do
    IFS=: read -r steps below_a below_b <<< "${SURFACE_SETS[$((n - 1))]}"
    IFS=: read -r image_a fade_csv <<< "${FADE_SETS[$((n - 1))]}"
    fade_bytes=${fade_csv//,/ }
    dir="$out/set$n"
    mkdir -p "$dir"
    cp "$EXE" "$dir/patched.exe"
    chmod u+w "$dir/patched.exe"
    for r in $SURFACE_ROUTINES; do
        # The original bytes at the three spots: mov ebp, 20h / [esi+100h] / [esi+104h].
        expect "set $n $r: original bytes" "$(bytes_at $((r + 0x09)) 4 "$dir/patched.exe"),$(bytes_at $((r + 0x14)) 4 "$dir/patched.exe"),$(bytes_at $((r + 0x1a)) 4 "$dir/patched.exe")" 20000000,00010000,04010000
        put32 "$dir/patched.exe" $((r + 0x09)) "$steps"
        put32 "$dir/patched.exe" $((r + 0x14)) "$below_a"
        put32 "$dir/patched.exe" $((r + 0x1a)) "$below_b"
    done
    # The cross-fade's original bytes: image A at +0x96000, then the 18 bytes of the first set.
    expect "set $n $FADE: original bytes" "$(bytes_at $((FADE + 0x47)) 4 "$dir/patched.exe"):$(for o in $FADE_SPOTS; do bytes_at $((FADE + o)) 1 "$dir/patched.exe"; done | paste -sd, -)" "00600900:d0,07,d1,07,01,01,d0,02,d1,02,06,06,f0,03,f1,03,0b,0b"
    put32 "$dir/patched.exe" $((FADE + 0x47)) "$image_a"
    i=0
    for o in $FADE_SPOTS; do
        i=$((i + 1))
        put8 "$dir/patched.exe" $((FADE + o)) "$(echo "$fade_csv" | cut -d, -f$i)"
    done
    "$out/span_patches" --span-patches $n > "$dir/span_patches.txt"
    while read -r address size value; do
        if [ "$size" = 4 ]; then put32 "$dir/patched.exe" "$address" "$value"; else put8 "$dir/patched.exe" "$address" "$(printf '%02x' "$value")"; fi
    done < "$dir/span_patches.txt"
    expect "set $n: span patch spots written" "$(wc -l < "$dir/span_patches.txt" | tr -d ' ')" 116
    # shellcheck disable=SC2086
    $RC translate "$dir/patched.exe" "$FUNCS" "$EXCEPTIONS" "$dir/ref.c" $ROUTINES
    # The reference really has the patched values in its code: once per surface routine; image
    # A's offset and the third channel's image-B shift for the cross-fade.
    awk '/^void f_/{on = ($2 ~ /^f_0040c/)} on' "$dir/ref.c" > "$dir/ref_surface.c"   # the three surface routines only
    expect "set $n: reference uses the patches" "$(grep -c "r.ebp = $(printf '0x%x' "$steps")u;" "$dir/ref_surface.c" | tr -d ' '),$(grep -c "r.ebx = M32(r.esi + $(printf '0x%x' "$below_a")u);" "$dir/ref_surface.c" | tr -d ' '),$(grep -c "r.edx = M32(r.esi + $(printf '0x%x' "$below_b")u);" "$dir/ref_surface.c" | tr -d ' ')" 3,3,3
    ce=$(echo "$fade_csv" | cut -d, -f15); cf=$(echo "$fade_csv" | cut -d, -f16)
    [ "$ce" = f1 ] && op=psllw || op=psrlw
    expect "set $n: cross-fade reference uses the patches" "$(grep -c "M64(r.esi + $(printf '0x%x' "$image_a")u)" "$dir/ref.c" | tr -d ' '),$(grep -c "c->fpu.mm\[1\] = mmx_$op(c->fpu.mm\[1\], $((16#$cf))u);" "$dir/ref.c" | tr -d ' ')" 1,1
    # Every z-buffer spot (17 instructions in the 16 span routines) now holds the test's z-buffer.
    expect "set $n: span reference uses the patches" "$(grep -c '0x30000000u' "$dir/ref.c" | tr -d ' ')" 17
    # shellcheck disable=SC2086
    $CC Source/Native/tests/test_copied_code.c $NATIVE "$dir/ref.c" -o "$dir/test"
    if [ $n = 1 ]; then
        "$dir/test" --table | sed -E 's/ \([a-z0-9_]+\)$//' > "$out/table_c.txt"
        expect "table: C equals the study" "$(diff -q "$out/table_c.txt" "$out/table_study.txt" > /dev/null && echo same || echo different)" same
        expect "table: routines" "$(grep -c '^copy' "$out/table_c.txt" | tr -d ' ')" 20
    fi
    # shellcheck disable=SC2086
    "$dir/test" "$EXE" "$steps" "$below_a" "$below_b" "$image_a" $fade_bytes $n > "$dir/result.txt" || true
    expect "set $n: checks passed" "$(grep -c '^  ok' "$dir/result.txt" | tr -d ' ')" 224
    expect "set $n: checks failed" "$(grep -c 'FAIL' "$dir/result.txt" | tr -d ' ')" 0
done

echo "== Mistakes in the C must be caught"
mutation() { # <name> <sed edit> [spans] -> the failing checks (run with set 2's values)
    mkdir -p "$out/mutation_$1"
    local file=copied_code.c; [ "${3:-}" = spans ] && file=copied_spans.c
    cp Source/Native/src/copied_code.c Source/Native/src/copied_spans.c "$out/mutation_$1/"
    sed -i '' "$2" "$out/mutation_$1/$file"
    if diff -q "Source/Native/src/$file" "$out/mutation_$1/$file" > /dev/null; then echo "not applied"; return; fi
    $CC -ISource/Native/src Source/Native/tests/test_copied_code.c "$out/mutation_$1/copied_code.c" "$out/mutation_$1/copied_spans.c" "$out/set2/ref.c" -o "$out/mutation_$1/test"
    IFS=: read -r image_a fade_csv <<< "${FADE_SETS[1]}"
    # shellcheck disable=SC2086
    "$out/mutation_$1/test" "$EXE" 16 1024 1028 "$image_a" ${fade_csv//,/ } 2 > "$out/mutation_$1/result.txt" || true
    grep '^  FAIL' "$out/mutation_$1/result.txt" | sed -E 's/^  FAIL +//; s/  +.*//' | paste -sd, -
}
expect "mutation: 16-bit, wrong table" "$(mutation table 's/M32(dst) = TABLE(TABLE_320, s.low_a) | TABLE(TABLE_2F8, s.high_a);/M32(dst) = TABLE(TABLE_320, s.low_a) | TABLE(TABLE_30C, s.high_a);/')" "pixels_16bit: output memory"
expect "mutation: cross-fade, same weight in every lane" "$(mutation lanes 's/uint16_t w_a = (uint16_t)(lane \& 1 ? wa >> 16 : wa)/uint16_t w_a = (uint16_t)wa/')" "cross_fade 64 pixels, random weights: output memory"
expect "mutation: cross-fade, no emms" "$(mutation emms 's/        mmx_emms(c);//')" "cross_fade 640 pixels: esp, ebx, esi, edi, ebp, x87 state,cross_fade 64 pixels, random weights: esp, ebx, esi, edi, ebp, x87 state,cross_fade 7 pixels (one step): esp, ebx, esi, edi, ebp, x87 state,cross_fade in place: esp, ebx, esi, edi, ebp, x87 state"

expect "mutation: darkening applies the table once more" "$(mutation darken 's/} while (n > 0);/} while (n >= 0);/' spans | tr ',' '\n' | sed 's/:.*//' | sort -u | paste -sd, -)" "span_darken_ztest 640 pixels,span_darken_ztest random,span_darken_ztest swapped"
expect "mutation: stipple pattern not written back" "$(mutation stipple '/void span_lit_zwrite_stipple/,/^}/s/M32(slot) = pattern;//' spans | tr ',' '\n' | sed 's/:.*//' | sort -u | paste -sd, -)" "span_lit_zwrite_stipple 640 pixels,span_lit_zwrite_stipple random,span_lit_zwrite_stipple swapped"
expect "mutation: translucent shift off by one" "$(mutation translucent 's/M8(copy + o\[4\]) }/M8(copy + o[4]) - 1 }/' spans | tr ',' '\n' | sed 's/:.*//' | sort -u | paste -sd, -)" "span_translucent_ztest 640 pixels,span_translucent_ztest random,span_translucent_ztest swapped"

expect_summary "TestCopiedCode"

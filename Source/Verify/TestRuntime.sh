#!/bin/bash
# Tests the runtime. Prints "ok"/"DIFF" lines like the other test scripts; exit code 1 if anything
# differs.
#
# Usage (from anywhere): Source/Verify/TestRuntime.sh [group ...] [--out Dir] [--baseline Dir] [--game-folder Dir]
#   no group: smoke   the quick check: builds, unit tests (runtime, bridge, settings, save file), the bridge's
#                     boundary (CheckBoundary.sh), the game function names (CheckFunctionNames.py), start to
#                     WinMain, the main menu, a save loaded into the first location
#   build    a fresh build into a folder of its own, FFmpeg found and its bindings up to date, hooks
#   start    the start up to WinMain in detail, the deterministic clock, the window, crash reports
#   golden   the golden run: start (intro videos hidden), main menu with scripted input, sound, twice
#   newgame  a new game: the cutscene (3 s; the video player is tested here), the loading thread and spinner, the first location
#   save     the new game save: a new game up to a save in slot 1, where the player first gets control
#   battle   the save loaded, walk into the first battle
#   cursor   the game's cursor and the Mac's (hardware) cursor in the battle
#   aim      a click on the battle panel while aiming cancels the aim, one that would hit no enemy or waste
#            the Decoy does nothing, the damage preview under the crosshair, the Uzi's burst on a large enemy
#   decoy    the Decoy lures for one enemies' turn
#   bomb     shots over a Time Bomb and at one, which sets off another; the museum battle's large bomb left alone
#   cards    the targets' cards during attacks, weapon levels past 10
#   stun     a second stun resisted, a boss's stun cut short
#   items    the item list panel in columns, a click on an item of the second column, ammo
#            and armour left out of the plain list, scrolling lists with the trackpad
#   direct3d Direct3D on Metal, F3 comparison shots in the original's looks, and widescreen shots and shadows
#   rocket   a rocket launcher put into a hero's hands fires in the first battle; the rocket, its trail and the explosion are drawn between ticks
#   replay   battle replays: the first battle recorded, played back from its start
#            and from each turn's snapshot, an item handed over mid-turn, barrels gone by a turn
#   levelup  a battle replay with a level-up, also one in a counter-attack, and a counter-attack declined
#   hotel    a battle replay of the hotel entrance, with several enemies' plans at once
#   native   hand-written C on its own: generated pixel converters, the null-pointer guard
#   recompiler  the recompiler's tests (Tools/Recompiler/TestRecompiler.sh)
#   launcher the launcher's own unit tests
#   all      every group (smoke too), a few side by side (TEST_JOBS=N: how many)
#            on battery only on the efficiency cores: slower, for far less energy
#   merge [group ...]  a branch's tests, when asked for: smoke, the groups named (those that cover
#                      the change), and what the branch's changes since main call for: build and
#                      recompiler if they touch what those test, native for Source/Native/, launcher for
#                      the launcher and the crates it shares with the game. Run like `all`, but always
#                      on the normal cores
# No run plays the start-up intro videos (--skip-intro-videos: not important for testing); the
# new game's cutscene ends after 3 s (--skip-videos-after) and `save` skips its cutscene with Escape.
# Commits and merges need no test run. `all` runs daily on main (Docs/Testing.md).
# Default output folder: Build/Tests/Runtime (one subfolder per group).
# Picture hashes are not committed: they change with the game's language and release, not only
# with our code. Each run records them in <out>/values/<group>.txt; `--baseline Dir` compares
# them with an earlier run's output folder (made with --out), e.g. a run in the same checkout
# before the change. Every checkout (a worktree too) writes only to its own Build/. Without a baseline they are only
# printed ("value"), not counted as checks. Baseline runs are temporary: never commit them.
# --game-folder Dir: the game runs use this folder (another language) instead of the chosen one; add the
# `save` group, so that they start from a save of that game. The build keeps the chosen one: the exe is the same.
# Needs the game folder chosen in the launcher (Tools/GameFolder.sh) with the gorky17.exe that
# Tools/Analysis/Data was made from (Tools/Analysis/Scripts/AnalysisData.sh). One check of `start`
# also reads Tools/Analysis/Output/Logs/StartupPath.txt (RunReports.sh) and is skipped without it.
#
# Every group but `build`, `native`, `recompiler` and `launcher` uses the program Build.sh makes in Build/ (built
# first, once per call). The groups that load the new game save start from the one kept for repros
# (Build/Repro/NewGameSave, as ReproBattle.sh; made first if missing); when `all` or `merge` runs the
# `save` group too, they wait for it and use its fresh save instead. Deterministic runs go as fast as the Mac can run
# the game, mostly the Software Renderer's drawing: fewer frames make a test quicker, and so does
# --trace-game instead of --trace, whose lines for every Windows call take about as long as the
# game itself. Use --trace only in a run whose checks read those calls.
set -euo pipefail

root="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$root"
game=
out=Build/Tests/Runtime
groups=()
no_build=no
baseline=
while [ $# -gt 0 ]; do
    case "$1" in
        --out) out="$2"; shift 2 ;;
        --baseline) baseline="$2"; shift 2 ;;   # relative to the project root
        --game-folder) game="$(cd "$2" && pwd)"; shift 2 ;;   # full path or from the project root
        --no-build) no_build=yes; shift ;;   # internal: `all` has built already
        *) groups+=("$1"); shift ;;
    esac
done
[ ${#groups[@]} = 0 ] && groups=(smoke)
[ -n "$game" ] || game="$(Tools/GameFolder.sh)" || exit 1  # the game the player chose (the setting game-folder)
ALL_GROUPS="build start golden newgame save battle cursor aim decoy bomb cards stun items direct3d rocket replay levelup hotel native recompiler launcher"
for g in "${groups[@]}"; do
    case " smoke all merge $ALL_GROUPS " in *" $g "*) ;; *) echo "TestRuntime: unknown group '$g' (smoke, all, merge, $ALL_GROUPS)" >&2; exit 2 ;; esac
done
mkdir -p "$out"
# `sort -u` in the checks must order the same in every locale (en_NZ ignores the "::" and puts
# IDirectDraw::X among IDirectDraw4::X): the expected lists are in byte order.
export LC_COLLATE=C
source Tools/Analysis/Scripts/Expect.sh

P=Build/Game
KEPT_SAVE=Build/Repro/NewGameSave

frames() { grep -oE '^  frame [0-9]+: flags 0x[0-9a-f]+, picture [0-9a-f]+' "$1"; }
# same <label> <value>: a value that depends on the game's files (picture hashes), recorded in
# <out>/values/<group>.txt and compared with the same label in the --baseline run, if any.
same() {
    mkdir -p "$out/values"
    printf '%s\t%s\n' "$1" "$2" >> "$out/values/$group.txt"
    local before=
    if [ -n "$baseline" ] && [ -f "$baseline/values/$group.txt" ]; then
        before=$(awk -F'\t' -v l="$1" '$1 == l { v = $2 } END { print v }' "$baseline/values/$group.txt")
    fi
    if [ -n "$before" ]; then
        expect "$1 (as baseline)" "$2" "$before"
    else
        printf '  value %-45s %s\n' "$1" "$2"
    fi
}
# The frame an input script's first `wait turn` ended at.
turn_frame() { grep -oE '^gorky17: input script: line [0-9]+: Turn at frame [0-9]+' "$1" | head -1 | awk '{print $NF}'; }
# picture_at <log> <frames into the first heroes' turn>
picture_at() { frames "$1" | grep -E "^  frame $(($(turn_frame "$1") + $2)):" | awk '{print $NF}'; }
messages() { grep -oE '^  -> window procedure 0x403da0\(message 0x[0-9a-f]+, 0x[0-9a-f]+' "$1" | sed -E 's/.*message (0x[0-9a-f]+), (0x[0-9a-f]+)/\1 \2/' | paste -sd, -; }
# run <log> <program options...>: runs the game on the chosen game folder; sets $code.
run() {
    local log="$1"; shift
    set +e
    # The Software Renderer unless a group asks for Metal (the program's default) with --metal.
    local renderer=--no-metal
    case " $* " in *" --metal "*) renderer= ;; esac
    # The game's own music, even if the user has put GOG's soundtrack in Soundtrack/.
    # TEST_OPTIONS="...": more options for every run (e.g. --no-smooth-models, to see a change's
    # old values come back).
    # The scripts click at fixed places of the picture, also after a hero is selected or walks: the
    # original's camera unless a run asks for ours (the first of two switches counts).
    # shellcheck disable=SC2086
    # The player's picture (--full-picture): the light one of other background runs is not what is tested.
    "$P" --background --full-picture --no-high-quality-soundtrack $renderer "$@" ${TEST_OPTIONS:-} --no-walk-camera --no-select-camera --game-folder "$game" > "$log" 2>&1
    code=$?
    set -e
    # An input script whose wait never ended (input.rs, `wait`): the run went on to --quit-after-frames.
    case " $* " in *" --quit-after-script "*)
        grep -q '(--quit-after-script)$' "$log" || expect "input script done" "no (log: $log)" yes ;;
    esac
}
# The new game save for groups that start from it: copied into <dir>, the saves folder.
use_new_game_save() {
    local from="${NEW_GAME_SAVE:-$KEPT_SAVE}"
    rm -rf "$1"
    if [ -z "${NEW_GAME_SAVE:-}" ] && ! Tools/CopySave.sh "$KEPT_SAVE" 1 "$1" 2>/dev/null; then
        make_new_game_save "$out/kept_save" >/dev/null
        rm -rf "$KEPT_SAVE"; Tools/CopySave.sh "$out/kept_save/NewGameSaves" 1 "$KEPT_SAVE"
    fi
    rm -rf "$1"; mkdir -p "$1"
    Tools/CopySave.sh "$from" 1 "$1"
}
# A new game up to a save in slot 1 ("new game"), made where the player first gets control.
make_new_game_save() {
    local d="$1"
    mkdir -p "$d"; rm -rf "$d/NewGameSaves"
    run "$d/new_game_save.txt" --trace --deterministic --skip-intro-videos --skip-dialogues --input Source/Verify/Inputs/NewGameSave.txt --quit-after-script 60 --quit-after-frames 4000 --saves "$d/NewGameSaves"
}

group_smoke() {
    local d="$out/smoke"; rm -rf "$d"; mkdir -p "$d"
    expect "program built"                     "$(test -x "$P" && echo yes)" yes
    # The runtime's unit tests (cargo test: free ranges, heap, virtual memory, registry, files,
    # clock, dialog, ddraw, ffmpeg, display, ...), on the objects Build.sh made.
    # Compiled first, then run out of `all`'s background work on battery (-B; no effect
    # otherwise): macOS delays its timers, and a test of the screen's refreshes needs them on time.
    set +e
    (
        export GORKY_OBJECTS="$root/Build/Objects" GORKY_GAME_FOLDER="$game"
        unit_tests=(cargo test --release --offline --quiet --manifest-path Source/Runtime/Cargo.toml)
        "${unit_tests[@]}" --no-run && exec bash -c 'taskpolicy -B -p $$; exec "$@"' _ "${unit_tests[@]}"
    ) > "$d/unit_tests.txt" 2>&1
    set -e
    expect "unit tests passed"                 "$(grep -oE 'test result: ok\. [0-9]+ passed; 0 failed' "$d/unit_tests.txt" | grep -oE '[0-9]+ passed')" "589 passed"
    # The bridge's own tests (its calling conventions and the waits a continuation drops, on a
    # stand-in for guest memory and dispatch).
    set +e
    cargo test --offline --quiet --manifest-path Source/Bridge/Cargo.toml > "$d/bridge_tests.txt" 2>&1
    set -e
    expect "bridge tests passed"               "$(grep -oE 'test result: ok\. [0-9]+ passed; 0 failed' "$d/bridge_tests.txt" | head -1 | grep -oE '[0-9]+ passed')" "3 passed"
    # The declaration attributes' own tests (what they refuse to build).
    set +e
    cargo test --offline --quiet --manifest-path Source/Bridge/macros/Cargo.toml > "$d/macro_tests.txt" 2>&1
    set -e
    expect "bridge macro tests passed"         "$(grep -oE 'test result: ok\. [0-9]+ passed; 0 failed' "$d/macro_tests.txt" | head -1 | grep -oE '[0-9]+ passed')" "1 passed"
    # The settings' shared crate (their table, the player's file, a replay's file) and the saves' (their
    # archives, names and the packing of loose saves).
    set +e
    cargo test --offline --quiet --manifest-path Source/Settings/Cargo.toml > "$d/settings_tests.txt" 2>&1
    cargo test --offline --quiet --manifest-path Source/SaveFile/Cargo.toml > "$d/save_file_tests.txt" 2>&1
    set -e
    expect "settings tests passed"             "$(grep -oE 'test result: ok\. [0-9]+ passed; 0 failed' "$d/settings_tests.txt" | head -1 | grep -oE '[0-9]+ passed')" "14 passed"
    expect "save file tests passed"            "$(grep -oE 'test result: ok\. [0-9]+ passed; 0 failed' "$d/save_file_tests.txt" | head -1 | grep -oE '[0-9]+ passed')" "3 passed"
    # The runtime names no game address, register or offset (the bridge does): its DIFF lines, if any.
    set +e
    Source/Verify/CheckBoundary.sh > "$d/boundary.txt" 2>&1
    set -e
    local boundary
    boundary=$(grep -E '^  DIFF ' "$d/boundary.txt" | sed -E 's/^  DIFF +//; s/ +got / got /' | paste -sd';' - || true)
    grep -qE '^CheckBoundary: all [0-9]+ checks ok' "$d/boundary.txt" || boundary="${boundary:-did not finish (log: $d/boundary.txt)}"
    expect "bridge boundary kept (CheckBoundary.sh)"  "$boundary" ""
    # The game function names declared in the bridge (CheckFunctionNames.py): its problems, if any,
    # and its counts, which RunReports.sh's expect must follow.
    set +e
    python3 -I -B Tools/Analysis/Scripts/CheckFunctionNames.py Source/Bridge/src Tools/Analysis/Data/Functions.json > "$d/function_names.txt" 2>&1
    set -e
    expect "function names: well-formed, real, unique, sorted" "$(grep -v '^RESULT ' "$d/function_names.txt" | paste -sd';' - || true)" ""
    expect "function names: counts as RunReports.sh expects" \
        "$(grep -oE 'names=[0-9]+ sure=[0-9]+ guess=[0-9]+' "$d/function_names.txt")" \
        "$(grep -oE '"names=[0-9]+ sure=[0-9]+ guess=[0-9]+"' Tools/Analysis/Scripts/RunReports.sh | tr -d '"')"
    run "$d/to_winmain.txt" --stop-at-winmain --saves "$d/Saves"
    expect "starts, stops at WinMain"          "$code $(grep -c '^gorky17: entered win_main (0x004012a0)$' "$d/to_winmain.txt" | tr -d ' ')" "0 1"
    # The main menu's first picture (start-up videos hidden).
    run "$d/menu.txt" --trace-game --deterministic --skip-intro-videos --quit-after-frames 30 --saves "$d/Saves"
    same "main menu: picture at frame 22" "$(frames "$d/menu.txt" | grep -E '^  frame 22:' | awk '{print $NF}')"
    # The new game save loaded from the menu, the walk south-west: autosave (frame 316) and the
    # battle location's JPEG loading picture (frame 344); nothing missing, no crash.
    use_new_game_save "$d/BattleLoad"
    run "$d/battle.txt" --trace --deterministic --skip-intro-videos --input Source/Verify/Inputs/Battle.txt --quit-after-frames 400 --saves "$d/BattleLoad"
    local R="$d/battle.txt"
    expect "save loaded: ends at frame 400, nothing missing" "$code $(grep -c 'not implemented yet: ' "$R" | tr -d ' ')" "4 0"
    expect "save loaded: autosave, loading picture" "$(awk '/^  frame [0-9]+:/{f=$2} /^  CreateFileA\("SaveGame\\battle.sav.dat"\) -> opened for writing|^gorky17: game says: JPEG/{print f}' "$R" | paste -sd, -)" "316:,344:"
}

group_build() {
    local d="$out/build"; mkdir -p "$d"
    local B="$d/Build" PB="$d/Build/Game"
    rm -rf "$B/Generated" "$B/Objects"  # a fresh build (FFmpeg is kept): Build.sh would otherwise reuse them
    Source/Build.sh "$B" > "$d/build_game.txt" 2>&1 || true
    touch "$B.done"  # under `all`, the recompiler's tests wait for this build
    expect "fresh build in its own folder"     "$(test -x "$PB" && echo yes)" yes
    expect "program finds FFmpeg next to itself" "$(otool -l "$PB" | grep -A2 LC_RPATH | grep -c ' path @executable_path/FFmpeg/lib ' | tr -d ' ')" 1
    # The report of a crash names the native function with dladdr, which reads the export table.
    expect "game functions exported (named in crash reports)" "$(nm -gU "$PB" | grep -c ' _f_' | tr -d ' ')" 8439
    # The committed FFmpeg bindings are what Tools/Bindings makes from this FFmpeg.
    cargo run --offline --release --quiet --manifest-path Tools/Bindings/Cargo.toml -- ffmpeg "$B" "$root/$d/ffmpeg_bindings.rs" > "$d/bindings.txt" 2>&1 || true
    expect "FFmpeg bindings up to date"        "$(cmp -s "$d/ffmpeg_bindings.rs" Source/Runtime/src/platform/mac/ffmpeg_bindings.rs && echo same || echo differ)" same
    # Hooks (the bridge's declarations with `hook = replace` or `hook = entry`): the recompiler
    # writes the call to rt_replaced or rt_entered at the start of each, and nowhere else. The
    # declarations are read here by FunctionNames.py, apart from the build's own reader.
    hooks_listed() { python3 -I -B -c 'import sys; sys.path.insert(0, "Tools/Analysis/Scripts"); import FunctionNames as F; print(" ".join(sorted("%x" % e.address for e in F.entries() if e.hook == sys.argv[1])))' "$1"; }
    hooks_generated() { grep -ho "$1(c, 0x[0-9a-f]*u)" "$B/Generated/"code_*.c | sed -E 's/.*0x0*([0-9a-f]+)u\)/\1/' | sort | paste -sd' ' -; }
    expect "replacement hooks generated as listed" "$(hooks_generated rt_replaced)" "$(hooks_listed replace)"
    expect "entry hooks generated as listed"       "$(hooks_generated rt_entered)" "$(hooks_listed entry)"
}

group_start() {
    local d="$out/start"; rm -rf "$d"; mkdir -p "$d"
    run "$d/to_winmain.txt" --trace --stop-at-winmain --saves "$d/Saves"
    local L="$d/to_winmain.txt"
    expect "exit code at WinMain"              "$code" 0
    expect "entered WinMain"                   "$(grep -c '^gorky17: entered win_main (0x004012a0)$' $L | tr -d ' ')" 1
    expect "FFmpeg loaded, compatible with bindings" "$(grep '^gorky17: video: ' $L | sed 's/^gorky17: video: //')" \
        "FFmpeg (LGPL version 2.1 or later): libavformat 63.1.102, libavcodec 63.1.102, libavutil 61.1.102, libswscale 10.1.102, libswresample 7.1.102; bindings from FFmpeg 9.0.2"
    expect "Windows calls before WinMain"      "$(grep -c '^call ' $L | tr -d ' ')" 965
    { grep '^call ' $L || true; } | awk '{print $2}' | sort -u > "$d/functions_before_winmain.txt"
    expect "Windows functions before WinMain"  "$(wc -l < "$d/functions_before_winmain.txt" | tr -d ' ')" 32
    # All but one were predicted by the static study (StartupPath.py, an upper bound for what it
    # follows). GetACP isn't: the C runtime reaches its code-page setup through its own table of
    # initializer pointers, and the study doesn't follow calls through pointers.
    local study=Tools/Analysis/Output/Logs/StartupPath.txt
    if [ -f "$study" ]; then
        sed -nE 's/^  ([A-Z0-9]+\.DLL) \([0-9]+\): /\1 /p' "$study" \
            | awk '{dll=$1; $1=""; n=split($0, f, ", "); for (i=1;i<=n;i++) { gsub(/^ +| +$/, "", f[i]); print dll "!" f[i] }}' \
            | sort -u > "$d/functions_predicted.txt"
        expect "called but not predicted"          "$(comm -23 "$d/functions_before_winmain.txt" "$d/functions_predicted.txt" | paste -sd, -)" 'KERNEL32.DLL!GetACP'
    else
        skip "called but not predicted" 1 "no $study (RunReports.sh)"
    fi
    expect "game files read before WinMain"    "$(grep -E '^  CreateFileA' $L | sed 's/^  //' | paste -sd, -)" 'CreateFileA("adjust.dat") -> not found,CreateFileA("adjust.kdt") -> opened'
    expect "nothing written (no Saves folder)" "$(test -e "$d/Saves" && echo written || echo none)" none
    # The C runtime's startup uses the heap (heap.rs): 17 HeapAlloc, 150 HeapReAlloc (its exit-function
    # table growing), 1 HeapFree; plus the runtime's own two strings (command line, environment).
    expect "heap at WinMain"                   "$(grep '^gorky17: heap at WinMain' $L | sed 's/^gorky17: heap at WinMain: //')" "18 blocks in use, 189540 bytes, 0 warnings"
    expect "HeapReAlloc calls before WinMain"  "$(grep -c '^call KERNEL32.DLL!HeapReAlloc ' $L | tr -d ' ')" 150
    # The small-block manager reserves its 1 MB region and commits the first 32 KB group of it
    # (virtual_memory.rs): both calls return the region's base.
    expect "VirtualAlloc before WinMain"       "$(grep '^call KERNEL32.DLL!VirtualAlloc ' $L | sed 's/.*-> //' | paste -sd, -)" "0x40000000,0x40000000"

    # The deterministic clock (clock.rs): the same times in every run.
    times() { grep -E '^  (QueryPerformanceCounter|GetSystemTimeAsFileTime) -> ' "$1" | paste -sd, -; }
    local n
    for n in 1 2; do run "$d/deterministic_$n.txt" --trace --stop-at-winmain --deterministic --saves "$d/Saves"; done
    run "$d/to_winmain_again.txt" --trace --stop-at-winmain --saves "$d/Saves"
    # Before WinMain the C runtime reads the system time once (its clock() start) and a static
    # initializer the counter once: 2000-01-01 00:00:00 as a FILETIME, then 1 ms later (STEP).
    expect "virtual times before WinMain"      "$(times "$d/deterministic_1.txt")" "  GetSystemTimeAsFileTime -> 125911584000000000,  QueryPerformanceCounter -> 1000"
    expect "two deterministic runs: same log"  "$(cmp -s "$d/deterministic_1.txt" "$d/deterministic_2.txt" && echo same || echo differ)" same
    expect "two real runs: different times"    "$([ "$(times "$L")" != "$(times "$d/to_winmain_again.txt")" ] && echo differ || echo same)" differ

    # Run on: the window (R1), then DirectDraw. The game thread runs the game, winit's event loop
    # the main thread (window.rs). --background: the window is made but never shown or focused,
    # there is no sound, and the game runs as if active, so tests never take the screen from the user.
    run "$d/run.txt" --trace --deterministic --skip-intro-videos --quit-after-frames 60 --saves "$d/RunSaves"
    local R="$d/run.txt"
    expect "runs on to frame 60"               "$code" 4
    expect "window opened"                     "$(grep '^gorky17: window ' "$R")" 'gorky17: window "Gorky17": 640x480'
    # Metal set up in the window without complaint (display.rs prints "gorky17: Metal: ..." if not).
    expect "Metal display set up"              "$(grep -c '^gorky17: Metal: ' "$R" | tr -d ' ')" 0
    # Messages Windows sends to the window procedure (0x403da0) while creating and showing it:
    # WM_CREATE (1), WM_SHOWWINDOW (0x18), WM_SIZE (5) with 640x480. (Then focus messages, which
    # depend on whether the Mac window gets the focus: checked in `golden`.)
    expect "messages sent to the window procedure" "$(messages "$R" | cut -d, -f1-3)" "0x1 0x0,0x18 0x1,0x5 0x0"
    expect "DirectDraw found (DDRAW.DLL loaded)" "$(grep -c '^call KERNEL32.DLL!GetModuleHandleA from 0x43821e -> 0x70' "$R" | tr -d ' ')" 1
    # A panic (here: a text file given as the exe) ends the program instead of leaving it hanging.
    rm -rf "$d/PanicSaves" "$d/FaultSaves" "$d/NativeSaves"
    set +e
    "$P" --background --no-metal --deterministic --quit-after-frames 200 --saves "$d/PanicSaves" Source/Verify/Inputs/BattleCursors.txt > "$d/panic.txt" 2>&1
    code=$?
    set -e
    expect "a panic ends the program"          "$code $(grep -c "^thread 'game' .* panicked at " "$d/panic.txt" | tr -d ' ')" "101 1"
    # Its crash report (crash_report.rs): the panic, the stack and the output's last lines.
    report="$(ls "$d"/PanicSaves/Crashes/*.txt 2>/dev/null | head -1)"
    expect "a panic leaves a crash report"     "$(grep -c -e '^panic on the game thread' -e '^## Stack' -e "^thread 'game' .* panicked at " "$report" 2>/dev/null | tr -d ' ')" 3
    # A guest null pointer read: its line, the recompiled functions in the stack, exit code 2.
    set +e
    "$P" --background --no-metal --deterministic --skip-intro-videos --crash-test fault --quit-after-frames 200 --saves "$d/FaultSaves" --game-folder "$game" > "$d/fault.txt" 2>&1
    code=$?
    set -e
    report="$(ls "$d"/FaultSaves/Crashes/*.txt 2>/dev/null | head -1)"
    expect "a guest fault leaves a crash report" "$code $(grep -c -e '^guest memory fault' -e '_f_004012a0$' "$report" 2>/dev/null | tr -d ' ')" "2 2"
    # A wrong location name: --level ends the program at the start, the console's level does nothing.
    run "$d/wrong_level.txt" --level no_such_place --quit-after-frames 200 --saves "$d/LevelSaves"
    expect "a wrong --level ends the program"  "$code $(grep -c '^gorky17: fatal: --level: no location or battle is named "no_such_place"' "$d/wrong_level.txt" | tr -d ' ') $(grep -c '^gorky17: entered win_main' "$d/wrong_level.txt" | tr -d ' ')" "1 1 0"
    run "$d/wrong_console_level.txt" --deterministic --skip-intro-videos --input Source/Verify/Inputs/ConsoleWrongLevel.txt --quit-after-frames 200 --saves "$d/LevelSaves"
    expect "a wrong console level does nothing" "$code $(grep -c '^gorky17: error: console command level ignored: no location or battle is named "no_such_place"' "$d/wrong_console_level.txt" | tr -d ' ') $(grep -c '^gorky17: entered new_game_start' "$d/wrong_console_level.txt" | tr -d ' ')" "4 1 0"
    # A crash of our own native code: the report, then the system's own end (SIGSEGV, 139).
    set +e
    "$P" --background --no-metal --deterministic --skip-intro-videos --crash-test native --quit-after-frames 200 --saves "$d/NativeSaves" --game-folder "$game" > "$d/native.txt" 2>&1
    code=$?
    set -e
    report="$(ls "$d"/NativeSaves/Crashes/*.txt 2>/dev/null | head -1)"
    expect "a native crash leaves a crash report" "$code $(grep -c -e '^crash of native code' -e '_f_004012a0$' "$report" 2>/dev/null | tr -d ' ')" "139 2"
}

group_golden() {
    local d="$out/golden"; rm -rf "$d"; mkdir -p "$d"
    # The golden run: the game's start, then the main menu used with scripted input
    # (Source/Verify/Inputs/GoldenRun.txt, input.rs); --quit-after-frames ends it at frame 700. The
    # start-up videos are hidden (--skip-intro-videos: they look missing, the game goes straight on
    # to the main menu); videos are tested in `newgame`. Run
    # twice, side by side, each with its own Saves folder: both must give the same log and sound.
    run "$d/deterministic_run_2.txt" --trace --deterministic --skip-intro-videos --input Source/Verify/Inputs/GoldenRun.txt --quit-after-frames 700 --save-sound "$d/golden_2.wav" --saves "$d/Saves2" &
    local second=$!
    run "$d/deterministic_run_1.txt" --trace --deterministic --skip-intro-videos --input Source/Verify/Inputs/GoldenRun.txt --quit-after-frames 700 --save-sound "$d/golden_1.wav" --saves "$d/Saves"
    wait $second || true
    local R="$d/deterministic_run_1.txt"
    expect "deterministic: ends at frame 700"  "$code $(grep -c '^gorky17: quitting after 700 frames (--quit-after-frames)$' "$R" | tr -d ' ')" "4 1"
    # DirectDraw (ddraw.rs): one driver, one Direct3D device ("RGB Emulation"), one mode; every
    # method call is a "call DDRAW.DLL!Interface::Method" line.
    expect "DirectDraw functions and methods used" "$(grep -oE '^call DDRAW\.DLL![A-Za-z0-9:]+' "$R" | sed 's/^call DDRAW.DLL!//' | sort -u | paste -sd, -)" \
        "DirectDrawCreate,DirectDrawEnumerateA,IDirect3D3::CreateDevice,IDirect3D3::CreateViewport,IDirect3D3::EnumDevices,IDirect3D3::EnumZBufferFormats,IDirect3D3::FindDevice,IDirect3D3::Release,IDirect3DDevice3::AddViewport,IDirect3DDevice3::EnumTextureFormats,IDirect3DDevice3::GetCaps,IDirect3DDevice3::GetRenderTarget,IDirect3DDevice3::SetCurrentViewport,IDirect3DDevice3::SetRenderState,IDirect3DViewport3::Clear2,IDirect3DViewport3::SetViewport2,IDirectDraw4::CreateSurface,IDirectDraw4::EnumDisplayModes,IDirectDraw4::GetCaps,IDirectDraw4::GetDisplayMode,IDirectDraw4::QueryInterface,IDirectDraw4::Release,IDirectDraw4::SetCooperativeLevel,IDirectDraw4::SetDisplayMode,IDirectDraw4::TestCooperativeLevel,IDirectDraw::GetDisplayMode,IDirectDraw::QueryInterface,IDirectDraw::Release,IDirectDrawSurface4::AddAttachedSurface,IDirectDrawSurface4::AddRef,IDirectDrawSurface4::Flip,IDirectDrawSurface4::GetAttachedSurface,IDirectDrawSurface4::GetSurfaceDesc,IDirectDrawSurface4::Lock,IDirectDrawSurface4::QueryInterface,IDirectDrawSurface4::Release,IDirectDrawSurface4::Unlock"
    # Callbacks: driver, device, mode (enumeration), the renderer's Z-buffer format (0x437a20),
    # then texture formats (texture_format_callback 0x407a40) once per offered format (3).
    expect "callbacks (enumeration, Z-buffer, texture formats)" "$(grep -oE '^  -> callback 0x[0-9a-f]+' "$R" | sed 's/.* //' | paste -sd, -)" "0x438780,0x438400,0x438650,0x437a20,0x407a40,0x407a40,0x407a40"
    # The driver dialog (dialog.rs): the game lists one entry, the runtime chooses it, OK.
    expect "dialog: the game's list"           "$(grep -oE '^  list 1000: item .*' "$R" | paste -sd, -)" '  list 1000: item "Software Renderer"'
    expect "dialog: chosen automatically"      "$(grep '^gorky17: dialog ' "$R")" 'gorky17: dialog 0x65: chose "Software Renderer" (item 0 of 1)'
    expect "dialog: result OK"                 "$(grep -c '^call USER32.DLL!DialogBoxParamA from 0x401612 -> 0x1$' "$R" | tr -d ' ')" 1
    # The game saves the choice as rmode (0x84 bytes): name, width, height, bits, hardware,
    # can draw in a window; full screen (+0x70), hardware zoom off (+0x71).
    rmode() { python3 -I -c 'import re,struct,sys
t=open(sys.argv[1]).read(); m=re.search(r"^rmode = hex:([0-9a-f,]+)$", t, re.M)
b=bytes(int(x, 16) for x in re.findall(r"[0-9a-f]{2}", m.group(1)))
print(len(b), b[:0x54].split(b"\0")[0].decode(), *struct.unpack_from("<5I", b, 0x54), b[0x70], b[0x71])' "$1"; }
    expect "rmode saved by the game"           "$(rmode "$d/Saves/Registry.ini")" "132 Software Renderer 640 480 16 0 1 1 0"
    # Miles Sound System (miles.rs, R4): starts (no device in deterministic runs: silent, but
    # recorded with --save-sound), and the menu plays its music and an effect.
    expect "sound: Miles started"              "$(grep '^gorky17: sound: Miles started' "$R")" "gorky17: sound: Miles started (44100 Hz, 16 bits, 2 channels asked); no output device (deterministic or background run, or none found): silent"
    expect "sound: Miles functions called"     "$(grep -oE '^call MSS32\.DLL![A-Za-z0-9_@]+' "$R" | sed 's/^call MSS32.DLL!//' | sort -u | paste -sd, -)" "_AIL_quick_halt@4,_AIL_quick_load_mem@8,_AIL_quick_play@8,_AIL_quick_set_volume@12,_AIL_quick_shutdown@0,_AIL_quick_startup@20,_AIL_quick_status@4,_AIL_quick_unload@4"
    expect "sound: sounds loaded, played"      "$(grep -E '^  sound 0x[0-9a-f]+: ' "$R" | sed -E 's/^  sound 0x[0-9a-f]+: //' | paste -sd';' -)|$(grep -cE '^  sound 0x[0-9a-f]+ plays ' "$R" | tr -d ' ')" "MP3, 4845400 bytes, 302.84 s;WAV, 22050 Hz, 1 channel(s), 16 bits, 8268 bytes, 0.19 s;WAV, 22050 Hz, 1 channel(s), 16 bits, 14156 bytes, 0.32 s;WAV, 22050 Hz, 1 channel(s), 16 bits, 14156 bytes, 0.32 s;WAV, 22050 Hz, 1 channel(s), 16 bits, 14156 bytes, 0.32 s;WAV, 22050 Hz, 1 channel(s), 16 bits, 8268 bytes, 0.19 s;WAV, 22050 Hz, 1 channel(s), 16 bits, 14156 bytes, 0.32 s|7"
    # The game applies its volume options itself, through Miles (mvolume: the effects' master,
    # cvolume: the music, vvolume: the speech): the same run with all three at 0 in the registry
    # (the first run's Registry.ini with them added) records no sound at all.
    mkdir -p "$d/SavesQuiet"
    # (the game writes them only when the options are left; a section given again adds to it)
    { cat "$d/Saves/Registry.ini"; printf '\n[Game]\nmvolume = "0"\ncvolume = 0\nvvolume = 0\n'; } > "$d/SavesQuiet/Registry.ini"
    run "$d/quiet_run.txt" --deterministic --skip-intro-videos --input Source/Verify/Inputs/GoldenRun.txt --quit-after-frames 700 --save-sound "$d/quiet.wav" --saves "$d/SavesQuiet"
    peak() { python3 -I -c 'import wave,array,sys
w=wave.open(sys.argv[1]); d=array.array("h",w.readframes(w.getnframes())); print(max(map(abs,d)))' "$1"; }
    expect "volumes: the registry's volumes at 0 silence the mix" "$(peak "$d/golden_1.wav" | awk '{print ($1>10000)}'),$(peak "$d/quiet.wav")" "1,0"
    expect "sound: two runs, the same sound"   "$(cmp -s "$d/golden_1.wav" "$d/golden_2.wav" && echo same || echo differ),$(grep '^gorky17: sound saved: ' "$R" | sed 's/.*(//')" "same,11.7 s)"
    # COM starts (ole32.rs). The game applies the chosen device: full screen (style WS_POPUP, the
    # screen's size: the 640x480 it already has), then its renderer's DirectDraw setup.
    expect "COM started"                       "$(grep -c '^call OLE32.DLL!CoInitialize from 0x40fbb1 -> 0x0$' "$R" | tr -d ' ')" 1
    expect "full screen: style, size"          "$(grep -c '^call USER32.DLL!SetWindowLongA from 0x4058df -> 0x80000000$' "$R" | tr -d ' '),$(grep -c '^call USER32.DLL!SetWindowPos from 0x405900 -> 0x1$' "$R" | tr -d ' ')" "1,1"
    # The renderer's setup (renderer_setup, f_004377b0; ddraw.rs) takes the full-screen branch:
    # exclusive full-screen level 0x813, the one display mode, a primary surface with a back buffer
    # (front 0x2238, back 0x201c: flip chain, 3D device), a 16-bit Z-buffer in system memory
    # (0x20800), the Direct3D device and a 640x480 viewport. Every setup call succeeds.
    expect "renderer: cooperative level, mode, viewport" "$(grep -E '^  (cooperative level|display mode|viewport) ' "$R" | sed -E 's/^  //; s/ for window 0x[0-9a-f]+//' | paste -sd, -)" "cooperative level 0x813,display mode 640x480x16,viewport 0,0 640x480"
    expect "renderer: surfaces"                "$(grep -E '^  surface 0x[0-9a-f]+: ' "$R" | sed -E 's/^  surface 0x[0-9a-f]+: //; s/, pixels at 0x[0-9a-f]+//' | paste -sd';' -)" "640x480, 16 bits, caps 0x2238;640x480, 16 bits, caps 0x201c;640x480, 16 bits, caps 0x20800"
    # (DirectDraw calls that return a result code: AddRef returns a count, SetRect TRUE.)
    expect "renderer: every setup call succeeds" "$(sed -n '/from 0x437845/,/from 0x437f2d/p' "$R" | grep -E '^call DDRAW' | grep -v '::AddRef ' | grep -vc ' -> 0x0$' | tr -d ' ')" 0
    # The first frames: clear_screen (0x408710) through Direct3D's Clear2 and renderer_present
    # (0x437f50) through Flip. The start-up videos: logo1.asf, monolith.asf and presents.asf aren't
    # in the GOG release (the game skips them); topware.asf, logo.asf and intro.asf look missing
    # too (--skip-intro-videos, files.rs INTRO_VIDEOS), so none plays. Then the main menu.
    expect "videos: missing ones skipped"      "$(grep -E '^  CreateFileA\(".*\.asf"\) -> not found' "$R" | grep -v '(hidden' | grep -oE '[a-z0-9]+\.asf' | paste -sd, -)" "logo1.asf,monolith.asf,presents.asf"
    expect "videos: intros hidden, none played" "$(grep -E '^  CreateFileA\(".*\.asf"\) -> not found \(hidden' "$R" | grep -oE '[a-z0-9]+\.asf' | paste -sd, -),$(grep -c '^gorky17: video "' "$R" | tr -d ' ')" "topware.asf,logo.asf,intro.asf,0"
    # Every Lock is matched by an Unlock (the run ends between frames). Each menu frame locks the
    # render target (lock_render_target, the Software Renderer draws into it), once more for the black border.
    expect "frame: surfaces locked, unlocked"  "$(grep -cE '^call DDRAW.DLL!IDirectDrawSurface4?::Lock .* -> 0x0$' "$R" | tr -d ' '),$(grep -cE '^call DDRAW.DLL!IDirectDrawSurface4?::Unlock .* -> 0x0$' "$R" | tr -d ' ')" "4754,4754"
    expect "no missing Windows function"       "$(grep -c 'not implemented yet: ' "$R" | tr -d ' ')" 0
    # The game's message loop (0x403d00) runs: in deterministic mode the window is activated once
    # when shown, and the loop dispatches WM_ACTIVATEAPP and WM_ACTIVATE (both "active").
    expect "message loop: activation dispatched" "$(messages "$R" | cut -d, -f4-5)" "0x1c 0x1,0x6 0x1"
    # Frames shown with Flip, in deterministic mode: first 21, all black (the same picture hash:
    # 640x480 pixels of 0): before, between and after the videos, which draw onto the screen.
    expect "flipped frames: the first, all alike" "$(frames "$R" | awk '{print $NF}' | uniq -c | head -1 | awk '{print $1}')" 21
    same "flipped frames: the first picture" "$(frames "$R" | head -1 | awk '{print $NF}')"
    # Then the main menu (draw_screen 0x405e10, screen 3: draw_main_menu 0x416330), drawn by the
    # game's own Software Renderer into the locked back buffer, from frame 22 on; the lens flare
    # moves. Until the first input (frame 100) the pictures at frames 22 and 99
    # are compared with the baseline.
    expect "main menu: frames, different pictures" "$(frames "$R" | sed -n '22,$p' | wc -l | tr -d ' '),$(frames "$R" | sed -n '22,$p' | awk '{print $NF}' | sort -u | wc -l | tr -d ' ')" "679,326"
    same "main menu: pictures at frames 22, 99" "$(frames "$R" | grep -E '^  frame (22|99):' | awk '{print $NF}' | paste -sd, -)"
    # Direct3D calls the Software Renderer still makes (set_texture_wrap 0x40a400 and set_specular
    # 0x40a470, not guarded by the Software Renderer flag): per menu frame, TEXTUREADDRESSU/V (44, 45)
    # clamp (3) then wrap (1) and SPECULARENABLE (29) off, kept by ddraw.rs.
    expect "main menu: render states set"      "$(grep '^  render state ' "$R" | sort | uniq -c | sed 's/^ *//; s/  render state //' | paste -sd, -)" "1358 29 = 0x0,1358 44 = 0x1,1358 44 = 0x3,1358 45 = 0x1,1358 45 = 0x3"
    # Flip waits for the screen's next refresh (60 a second, clock.rs; DDFLIP_WAIT), as on Windows:
    # the menu draws one frame per refresh, so frame 22 is at refresh 24 and frame 700 at 702,
    # with none skipped in between.
    expect "refresh: one per menu frame"       "$(grep -oE '^  frame (22|700): .*refresh [0-9]+$' "$R" | awk '{print $NF}' | paste -sd, -),$(grep -oE '^  frame [0-9]+: .*refresh [0-9]+$' "$R" | awk '{print $NF}' | awk 'NR>=22{if(p && $1!=p+1)n++; p=$1} END{print n+0}')" "24,702,0"
    # The span code the Software Renderer copies and calls (copied_code.c): traced once per address.
    expect "main menu: copied span code used"  "$(grep -c '^call copied code 0x63da20 (hand-written C; first call, later ones not traced)$' "$R" | tr -d ' ')" 1
    # The golden run's input (GoldenRun.txt; input.rs): onto "options", click (the options menu),
    # Escape (back), click (the options menu again), onto "back", click (back). As Windows posts it:
    # WM_MOUSEMOVE 0x200, WM_LBUTTONDOWN/UP 0x201/0x202, WM_KEYDOWN/UP 0x100/0x101 with Escape's
    # scan code 1; TranslateMessage adds Escape's character (WM_CHAR 0x102, 0x1b). All reach the
    # window procedure (0x403da0), which hands them to the game's input queue (f_00404110).
    expect "input: messages posted"            "$(grep '^  input: message' "$R" | awk '{print $3}' | tr -d , | paste -sd, -)" "0x200,0x201,0x202,0x100,0x101,0x201,0x202,0x200,0x201,0x202"
    expect "input: Escape, as the game gets it" "$(grep -E '^  -> window procedure 0x403da0\(message 0x10[012], ' "$R" | sed 's/.*(message //; s/)$//' | paste -sd';' -)" "0x100, 0x1b, 0x10001;0x102, 0x1b, 0x10001;0x101, 0x1b, 0xc0010001"
    # What the input does, fixed by the pictures (looked at: the flare on "options" at 150; the
    # options menu at 250; the main menu at 350; the options menu with the flare on "back" at 550;
    # the main menu at 700).
    same "input: pictures at 150, 250, 350, 550, 700" "$(frames "$R" | grep -E '^  frame (150|250|350|550|700):' | awk '{print $NF}' | paste -sd, -)"
    expect "two deterministic runs with the window: same log" "$(cmp -s <(grep -v '^gorky17: sound saved: ' "$d/deterministic_run_1.txt") <(grep -v '^gorky17: sound saved: ' "$d/deterministic_run_2.txt") && echo same || echo differ)" same
}

group_newgame() {
    local d="$out/newgame"; rm -rf "$d"; mkdir -p "$d"
    # The new-game run (Source/Verify/Inputs/NewGame.txt): "new game" clicked at frame 200; the cutscene
    # (introkon.asf) plays for 3 s and ends as at its end (--skip-videos-after), the first location loads behind the loading screen's thread (threads.rs:
    # one thread at a time, turns at Windows calls), and from frame 212 the location shows with its
    # opening dialogue (frame 1000: Thiery Trantigne speaking).
    run "$d/new_game.txt" --trace --deterministic --skip-intro-videos --skip-videos-after 3 --input Source/Verify/Inputs/NewGame.txt --quit-after-frames 1000 --save-sound "$d/new_game.wav" --saves "$d/Saves"
    local R="$d/new_game.txt"
    expect "new game: ends at frame 1000"      "$code $(grep -c '^gorky17: quitting after 1000 frames (--quit-after-frames)$' "$R" | tr -d ' ')" "4 1"
    # The cutscene's sound follows mvolume (amstream.rs): with all three volumes at 0 the run
    # records no sound, and with --no-videos-follow-volume only the cutscene's sound is left.
    mkdir -p "$d/SavesQuiet"
    { cat "$d/Saves/Registry.ini"; printf '\n[Game]\nmvolume = "0"\ncvolume = 0\nvvolume = 0\n'; } > "$d/SavesQuiet/Registry.ini"
    mkdir -p "$d/SavesFull"; cp "$d/SavesQuiet/Registry.ini" "$d/SavesFull/Registry.ini"
    run "$d/quiet.txt" --deterministic --skip-intro-videos --skip-videos-after 3 --input Source/Verify/Inputs/NewGame.txt --quit-after-frames 400 --save-sound "$d/quiet.wav" --saves "$d/SavesQuiet"
    run "$d/full.txt" --deterministic --skip-intro-videos --skip-videos-after 3 --no-videos-follow-volume --input Source/Verify/Inputs/NewGame.txt --quit-after-frames 400 --save-sound "$d/full.wav" --saves "$d/SavesFull"
    peak() { python3 -I -c 'import wave,array,sys
w=wave.open(sys.argv[1]); d=array.array("h",w.readframes(w.getnframes())); print(max(map(abs,d)))' "$1"; }
    expect "new game: the cutscene's sound follows mvolume" "$(peak "$d/quiet.wav"),$(peak "$d/full.wav" | awk '{print ($1>1000)}')" "0,1"
    expect "new game: no missing Windows function" "$(grep -c 'not implemented yet: ' "$R" | tr -d ' ')" 0
    expect "new game: cutscene played, 3 s"    "$(grep -E '^gorky17: video "' "$R" | sed 's/^gorky17: video //'),$(grep -oE '^  video ends after [0-9.]+ s of [0-9.]+ s' "$R" | sed 's/^  //')" '"c:\gorky17\avi\introkon.asf": 640x180, 114.2 s, sound 114.0 s from 0.200 s,video ends after 3.0 s of 114.2 s'
    # The video player (amstream.rs on FFmpeg): the game draws each picture straight onto the
    # screen (the primary surface); the pictures at screens 300, 600 and 900 are compared with the baseline.
    expect "video: DirectShow calls"           "$(grep -oE '^call AMSTREAM\.DLL![A-Za-z0-9:]+' "$R" | sort -u | sed 's/^call AMSTREAM.DLL!//' | paste -sd, -)" \
        "IAMMultiMediaStream::AddMediaStream,IAMMultiMediaStream::AddRef,IAMMultiMediaStream::GetDuration,IAMMultiMediaStream::GetMediaStream,IAMMultiMediaStream::GetTime,IAMMultiMediaStream::Initialize,IAMMultiMediaStream::OpenFile,IAMMultiMediaStream::Release,IAMMultiMediaStream::SetState,IDirectDrawMediaStream::CreateSample,IDirectDrawMediaStream::QueryInterface,IDirectDrawMediaStream::Release,IDirectDrawStreamSample::GetSurface,IDirectDrawStreamSample::Release,IDirectDrawStreamSample::Update"
    # The video's picture goes through a surface of its size (caps 0x840), locked with the old
    # IDirectDrawSurface interface: the only user of those methods.
    expect "video: its surface and methods"    "$(grep -E '^  surface 0x[0-9a-f]+: ' "$R" | sed -E 's/^  surface 0x[0-9a-f]+: //; s/, pixels at 0x[0-9a-f]+//' | tail -1),$(grep -oE '^call DDRAW\.DLL!IDirectDrawSurface::[A-Za-z]+' "$R" | sed 's/^call DDRAW.DLL!//' | sort -u | paste -sd, -)" "640x180, 16 bits, caps 0x840,IDirectDrawSurface::Lock,IDirectDrawSurface::Release,IDirectDrawSurface::Unlock"
    expect "video: released"                   "$(grep -c 'multimedia stream .* released, its video closed' "$R" | tr -d ' ')" 1
    # The video layer (display.rs, VideoPicture): the cutscene is found line-doubled from its
    # first screen and the layer ends with it (the window draws it; the game's pictures unchanged).
    expect "video: layer on and off"           "$(grep -E '^  video layer (on|off) at screen' "$R" | sed 's/^  video layer //' | paste -sd, -)" "on at screen 1,off at screen 1000"
    expect "video: screen pictures, different" "$(grep -c '^  screen [0-9]*:' "$R" | tr -d ' '),$(grep -oE '^  screen [0-9]+: picture [0-9a-f]+' "$R" | awk '{print $NF}' | sort -u | wc -l | tr -d ' ')" "1039,73"
    same "video: pictures at screens 300, 600, 900" "$(grep -E '^  screen (300|600|900):' "$R" | awk '{print $NF}' | paste -sd, -)"
    # After the cutscene's 3 s the location loads (the loading thread's first turn); the `save`
    # group skips the cutscene with Escape and gets there at 3.5 s.
    expect "new game: location loads at"       "$(grep -m1 -oE '^  thread 0 -> thread 1 at [0-9]+ ms' "$R" | grep -oE '[0-9]+ ms')" "6516 ms"
    expect "new game: loading thread, switches" "$(grep -oE '^  thread 1 (created: start 0x[0-9a-f]+|ended \([A-Za-z]+)' "$R" | sed 's/^  //' | paste -sd';' -),$(grep -c '^  thread [0-9] -> thread [0-9] at ' "$R" | tr -d ' ')" "thread 1 created: start 0x410f50;thread 1 ended (ExitThread,84"
    # The spinner stays for two full turns of its 20 frames (loading.rs): the counter must reach 40,
    # and the thread runs from the first to the last turn change for at least 800 ms (20 ms per
    # frame, 2 x 20 frames).
    expect "new game: spinner shows 2 full turns" "$(grep -oE '^  loading animation: [0-9]+ frames, counter [0-9]+ -> [0-9]+' "$R" | sed 's/^  //'),$(grep -E '^  thread [0-9] -> thread [0-9] at ' "$R" | awk '{t=$(NF-1)+0; if (!f) f=t; l=t} END {print (l-f >= 800 ? "800+" : "short")}')" "loading animation: 20 frames, counter 0 -> 40,800+"
    # Sound (miles.rs): what the location loads and plays by frame 1000 (music, ambient loops,
    # effects, the dialogue's speech), and the recording's length.
    # Only that sound works, not what this release's language has (speech differs by language):
    # music or speech (MP3) and effects (WAV) were loaded, and the saved recording is there and
    # holds sound (non-zero bytes), not silence.
    expect "new game: MP3 and WAV loaded"      "MP3 $([ "$(grep -cE '^  sound 0x[0-9a-f]+: MP3' "$R")" -gt 0 ] && echo yes || echo no),WAV $([ "$(grep -cE '^  sound 0x[0-9a-f]+: WAV' "$R")" -gt 0 ] && echo yes || echo no)" "MP3 yes,WAV yes"
    expect "new game: recording has sound"     "$(grep -c '^gorky17: sound saved: ' "$R" | tr -d ' '),$([ "$(LC_ALL=C tr -d '\0' < "${R%.txt}.wav" | wc -c)" -gt 100000 ] && echo sound || echo silent)" "1,sound"
    same "new game: pictures at 212, 1000" "$(frames "$R" | grep -E '^  frame (212|1000):' | awk '{print $NF}' | paste -sd, -)"
}

group_save() {
    local d="$out/save"; mkdir -p "$d"
    make_new_game_save "$d"
    local R="$d/new_game_save.txt"
    # One archive (save_file) with the game's three files and the port's two.
    # One archive (save_file) with the game's three files and the port's two (the picture last:
    # the save menu writes it after the save), which the system's unzip reads.
    expect "new game save: made in slot 1"     "$code $(cd "$d/NewGameSaves" && ls -- *.sav | paste -sd, -) $(unzip -Z1 "$d/NewGameSaves/1 - new game.sav" | paste -sd, -) $(unzip -tq "$d/NewGameSaves/1 - new game.sav")" "4 1 - new game.sav 1.sav,1.sav.dat,1.sav.txt,1.wide.bmp,1.bmp No errors detected in compressed data of $d/NewGameSaves/1 - new game.sav."
    # The cutscene is skipped with Escape, scripted to wait for the video (input.rs, "video"): the
    # game's player stops on Escape, Space or a mouse button (play_video, f_00436ae0).
    expect "new game save: Escape skips the cutscene" "$(grep -E '^  script at frame 200, in a video: |^gorky17: video "' "$R" | sed -E 's/^gorky17: video "[^"]*\\([a-z]+\.asf)".*/\1/; s/^  script at frame 200, in a video: //' | paste -sd, -)" "introkon.asf,Key(Escape, true),Key(Escape, false)"
    # Skipped, the location loads at 3.5 s of game time (the loading thread's first turn), not after
    # the cutscene's 114 s (`newgame`).
    expect "new game save: location loads at"  "$(grep -m1 -oE '^  thread 0 -> thread 1 at [0-9]+ ms' "$R" | grep -oE '[0-9]+ ms')" "3516 ms"
    expect "new game save: no missing Windows function" "$(grep -c 'not implemented yet: ' "$R" | tr -d ' ')" 0
}

group_battle() {
    local d="$out/battle"; rm -rf "$d"; mkdir -p "$d"
    # Loaded from the menu (which sorts the saves with CompareFileTime and shows the save's picture),
    # then a walk south-west: the game autosaves (battle.sav), loads the battle location behind a
    # JPEG loading picture, converted to the screen's format by code the game generates at run time
    # (generated_code.c), and the battle starts; at frame 1110 Cole Sullivan walks one tile. The
    # location's sprite pack is read through dat\r1.dat (its cache name read, then the pack
    # mapped), and no r-file is written (files.rs).
    use_new_game_save "$d/BattleLoad"
    run "$d/battle.txt" --trace --deterministic --skip-intro-videos --input Source/Verify/Inputs/Battle.txt --quit-after-frames 1400 --saves "$d/BattleLoad"
    local R="$d/battle.txt"
    expect "battle: ends at frame 1400, nothing missing" "$code $(grep -c 'not implemented yet: ' "$R" | tr -d ' ')" "4 0"
    expect "battle: menu sorts saves by time"  "$(grep -c '^call KERNEL32.DLL!CompareFileTime ' "$R" | tr -d ' ')" 1
    expect "battle: autosave, location, loading picture" "$(awk '/^  frame [0-9]+:/{f=$2} /^  CreateFileA\("SaveGame\\battle.sav.dat"\) -> opened for writing|^gorky17: game says: JPEG/{print f}' "$R" | paste -sd, -),$(grep -c '^  CreateFileA("dat\\r1.dat") -> opened: the sprite pack dat\\01__port_bulldozer\\sprite.kdt$' "$R" | tr -d ' '),$(grep -c '^  CreateFileA("dat\\r[1-7].dat") -> opened for writing' "$R" | tr -d ' ')" "316:,344:,2,0"
    expect "battle: generated converters (save picture, JPEG)" "$(grep '^call generated code ' "$R" | sed -E 's/^call generated code 0x[0-9a-f]+ \(//; s/; hand-written C.*//' | sort | uniq -c | sed 's/^ *//' | paste -sd'|' -)" \
        "1 pixel converter 3 -> 2 bytes per pixel, start 0: (pixel & 0xff << 8) & 0xf800 (pixel & 0xff00 >> 8 << 3) & 0x7e0 (pixel & 0xff0000 >> 16 >> 3) & 0x1f|2 pixel converter 3 -> 2 bytes per pixel, start 0: (pixel & 0xff0000 >> 16 << 8) & 0xf800 (pixel & 0xff00 >> 8 << 3) & 0x7e0 (pixel & 0xff >> 3) & 0x1f"
    same "battle: pictures at 1000, 1400" "$(frames "$R" | grep -E '^  frame (1000|1400):' | awk '{print $NF}' | paste -sd, -)"
}

group_cursor() {
    local d="$out/cursor"; rm -rf "$d"; mkdir -p "$d"
    # draw_sprite_frame (f_0041b920) is a replacement hook (`build` checks it is generated). The
    # game draws its cursor with it from mouse.spr: the pointer (frame 0) with its corner at the
    # mouse; in attack mode a 45x45 crosshair centred on the mouse, its frame picked by what's under
    # it (6 + a value / 10: 7 off target, 16 on a tile in reach). Deterministic runs keep the game's
    # own (software) cursor; --check-cursor compares cursor.rs' decoding with what the game draws:
    # equal, except in the game's own fade from black after loading the save (frames 119-128), which
    # darkens the picture it draws, cursor and all: --no-loading-fade keeps that fade (the port's
    # darkens only what the window shows), so that the check has a difference to find. The Mac's
    # cursor (the default in the window; --hardware-cursor here): the game's cursor isn't drawn into
    # the picture but sent to the window at each change: the pointer from the load menu, none while
    # the battle location loads and its dialogue plays, the crosshairs centred. The two runs go side
    # by side.
    use_new_game_save "$d/CursorLoad"
    use_new_game_save "$d/CursorLoadHardware"
    local C="$d/battle_cursors.txt" H="$d/battle_cursors_hardware.txt"
    (run "$H" --trace-game --trace-cursor --hardware-cursor --no-loading-fade --deterministic --skip-intro-videos --input Source/Verify/Inputs/BattleCursors.txt --quit-after-frames 1200 --saves "$d/CursorLoadHardware"; exit $code) &
    local hardware=$!
    run "$C" --trace-game --trace-cursor --check-cursor --no-loading-fade --deterministic --skip-intro-videos --input Source/Verify/Inputs/BattleCursors.txt --quit-after-frames 1200 --saves "$d/CursorLoad"
    local code_software=$code
    set +e; wait $hardware; local code_hardware=$?; set -e
    expect "cursor: the ways the game draws it" "$code_software|$(grep '^gorky17: cursor: ' "$C" | sed 's/^gorky17: cursor: //' | paste -sd'|' -)" \
        "4|frame 0 (32x26) at mouse +0,+0 from 0x451390|frame 0 (32x26) at mouse +0,+0 from 0x4556e1|frame 7 (45x45) at mouse -22,-22 from 0x4527bd|frame 16 (45x45) at mouse -22,-22 from 0x4527bd"
    # What the language changes is when the battle's dialogue ends (the speech's length: the cursor
    # is shown again at frame 868 in the English release, 960 in the Polish one), so the draws'
    # count and the frames of the changes are not checked exactly: the cursor is hidden before
    # frame 400 (the location loads) and shown again before 1100 (a generous limit for the dialogue).
    # Kept: that the differences are only in the fade after loading the save (frames 100-140, set
    # by the load, not by content) and that there are some (the check does compare).
    expect "cursor: decoding checked"          "$(grep '^gorky17: cursor check: [0-9]* draws' $C | sed -E 's/^gorky17: cursor check: ([0-9]+) draws, ([0-9]+) pixels, ([0-9]+) differ.*/\1 \2 \3/' | awk '{print ($1 > 0 && $2 > 0 ? "compared" : "nothing compared"), ($3 > 0 ? "some differ" : "none differ")}')" "compared some differ"
    expect "cursor: differences only in the fade" "$(grep -oE '^gorky17: cursor check: frame [0-9]+: [0-9]+ of' $C | awk '{f=$(NF-2)+0; if (f < 100 || f > 140) bad=1; n++} END {print (n > 0 && !bad ? "fade only" : "outside the fade")}')" "fade only"
    # (The hardware run went in the background: its subshell exits with the game's exit code.)
    expect "hardware cursor: changes shown"    "$code_hardware|$(grep -E '^gorky17: cursor (shown|hidden)' $H | sed -E 's/^gorky17: cursor //; s/(shown) at frame [0-9]+: (32x26|45x45)/\1 \2/; s/hidden at frame [0-9]+/hidden/' | paste -sd'|' -)" \
        "4|shown 32x26, hotspot 0,0|hidden|shown 32x26, hotspot 0,0|shown 45x45, hotspot 22,22|shown 45x45, hotspot 22,22"
    expect "hardware cursor: hidden for the dialogue" "$(grep -E '^gorky17: cursor (shown|hidden)' $H | grep -oE '^gorky17: cursor [a-z]+ at frame [0-9]+' | awk '{print $3, $6}' | awk '$1=="hidden" {h=$2} $1=="shown" && h && !s {s=$2} END {print (h > 0 && h < 400 ? "hidden in time" : "hidden late"), (s > h && s < 1100 ? "shown again in time" : "shown late")}')" "hidden in time shown again in time"
    expect "hardware cursor: not in the picture" "$(for f in 100 1100; do a=$(frames $C | grep -E "^  frame $f:" | awk '{print $NF}'); b=$(frames $H | grep -E "^  frame $f:" | awk '{print $NF}'); [ -n "$a" ] && [ "$a" = "$b" ] && echo -n "$f same," || echo -n "$f differ,"; done)" "100 same,1100 differ,"
}

group_rocket() {
    local d="$out/rocket"; rm -rf "$d"; mkdir -p "$d"
    # --repair-items puts a rocket launcher and five rockets into Sullivan's hands as the battle's first turn starts
    # (save_repair.rs "equip", "ammo"); BattleRocket.txt walks him a tile, aims and fires at the
    # spider. The rocket (class 0x509320, rocket_draw f_0049c3f0) flies for about 38
    # drawings, then explodes; effects.rs draws the effects between ticks (--log-camera prints
    # "effects:" lines, which EffectsLog.py reads): without it they stood still on every other
    # drawing. (--no-volumetric-fire: the game's own trail, for which simulated smoke stands otherwise, rocket_trail.rs.)
    use_new_game_save "$d/RocketLoad"
    run "$d/rocket.txt" --trace-game --deterministic --skip-intro-videos --input Source/Verify/Inputs/BattleRocket.txt --quit-after-script 260 --quit-after-frames 4000 --log-camera --no-volumetric-fire \
        --repair-items "turn;equip cw_rocket_launcher.s Sullivan;ammo ca_rockets.s Sullivan 5" --saves "$d/RocketLoad"
    run "$d/rocket_tick.txt" --trace-game --deterministic --skip-intro-videos --input Source/Verify/Inputs/BattleRocket.txt --quit-after-script 260 --quit-after-frames 4000 --log-camera --no-volumetric-fire --no-smooth-projectiles \
        --repair-items "turn;equip cw_rocket_launcher.s Sullivan;ammo ca_rockets.s Sullivan 5" --saves "$d/RocketLoad"
    local R="$d/rocket.txt"
    expect "rocket: the weapon and rockets made, equipped" "$(grep -E '^gorky17: repair: ' "$R" | sed 's/^gorky17: repair: //' | paste -sd'|' -)" \
        "new cw_rocket_launcher.s for Sullivan|repair_0_cw_rocket_launcher equipped by Sullivan|new ca_rockets.s for Sullivan"
    # Each kind of place effects.rs blends: on how many drawings a moving one stood still, with
    # and without (projectile: the rocket, a class rule; particles: the hit spider's blood, the
    # game's 15 drops, which still tick under blood.rs's liquid, a rule on their array; sprite: the smoke trail's puffs, through the sprite_draw_world hook).
    counts() { echo "$(Tools/Analysis/Scripts/EffectsLog.py "$R" $1 | grep '^ALL' | sed 's/^ALL //') | $(Tools/Analysis/Scripts/EffectsLog.py "$d/rocket_tick.txt" $1 | grep '^ALL' | sed 's/^ALL //')"; }
    expect "rocket: projectile: still, moving (between ticks | --no-smooth-projectiles)" "$(counts projectile)" "places=1 still=0 moving=36 | places=1 still=17 moving=35"
    expect "rocket: particles: still, moving (between ticks | --no-smooth-projectiles)" "$(counts particles)" "places=15 still=0 moving=633 | places=15 still=294 moving=603"
    expect "rocket: sprite: still, moving (between ticks | --no-smooth-projectiles)" "$(counts sprite)" "places=10 still=0 moving=500 | places=10 still=240 moving=490"
}

# play <log> <from or -> [options...]: plays the replay $rec back with saves of its own (in
# $d/play_saves, or $play_saves for one that runs beside others); prints the comparison's summary.
play() {
    local log="$1" from="$2"; shift 2
    local saves="${play_saves:-$d/play_saves}"
    rm -rf "$saves"; mkdir -p "$saves"
    local start=(); [ "$from" = - ] || start=(--replay-from "$from")
    run "$log" --skip-intro-videos --replay "$rec" --settings "$rec/Settings.ini" --saves "$saves" ${start[@]+"${start[@]}"} "$@"
    echo "code $code: $(grep -oE '(restored turn .*: ok|[0-9]+ turn boundaries compared, [0-9]+ differed)' "$log" | paste -sd'|' -)"
}
# The same lines in two replay.txt files but the time they were recorded.
same_replay() { diff <(grep -v '^recorded ' "$1/replay.txt") <(grep -v '^recorded ' "$2/replay.txt") > /dev/null && echo yes || echo no; }
group_replay() {
    local d="$out/replay"; rm -rf "$d"; mkdir -p "$d"
    # Battle replays (testing/battle_replay): a battle recorded, played back from its start and
    # from each turn's snapshot, each turn compared with the recording.
    # The first battle: the new game save, Sullivan given a rocket launcher before the battle (its
    # start save, battle.sav, then holds it), BattleReplay.txt: a walk, a rocket at the spider,
    # the end; in turn 2 he defends, the end.
    use_new_game_save "$d/saves"
    run "$d/record.txt" --deterministic --skip-intro-videos --input Source/Verify/Inputs/BattleReplay.txt --quit-after-script 30 --quit-after-frames 5000 \
        --repair-items "190;equip cw_rocket_launcher.s Sullivan;ammo ca_rockets.s Sullivan 5" --saves "$d/saves"
    local rec; rec="$(find "$d/saves/Replays" -mindepth 1 -maxdepth 1 -type d | head -1)"
    expect "first battle recorded: entered from its save, start save copied" "$(grep '^entered ' "$rec/replay.txt") $(ls "$rec" | grep '^start\.' | paste -sd, -) $(unzip -Z1 "$rec/start.sav" | paste -sd, -)" "entered save start.sav battle.sav,battle.sav.dat"
    expect "first battle recorded: turns" "$(grep '^turn ' "$rec/replay.txt" | cut -d' ' -f2-3 | paste -sd, -)" "start seed,1 heroes,1 enemies,2 heroes,2 enemies,3 heroes"
    expect "first battle recorded: actions" "$(grep -E '^[a-z]' "$rec/replay.txt" | grep -vE '^(turn|version|level|entered|recorded|built|commit|port-version) ' | cut -d' ' -f1-2 | paste -sd, -)" \
        "walk sullivan,attack sullivan,end seed,defend sullivan,end seed"
    expect "first battle recorded: a snapshot a turn" "$(ls "$rec/turns" | paste -sd, -)" \
        "000-start.txt,001-enemies.txt,001-heroes.txt,002-enemies.txt,002-heroes.txt,003-heroes.txt"
    # The battle's picture: the frame shown at the first heroes' turn, at the game's size.
    expect "first battle recorded: its picture" "$(file -b "$rec/picture.bmp" | grep -oE '^PC bitmap|640 x 480' | paste -sd' ' -)" "PC bitmap 640 x 480"
    # The battle's start whole in base/, by kind; a turn file holds only what differs from it.
    expect "first battle recorded: the base, by kind" "$(ls "$rec/base" | paste -sd, -) $(grep -c '^hero ' "$rec/base/heroes.txt") $(grep -c '^enemy ' "$rec/base/enemies.txt")" \
        "battle.txt,enemies.txt,heroes.txt,items.txt,objects.txt 4 1"
    expect "first battle recorded: turn 2's file holds only what changed" \
        "$(grep -cE '^  ' "$rec/turns/002-heroes.txt" | awk '{print ($1 < 100) ? "under 100 lines" : $1 " lines"}') $(grep -c '^item ' "$rec/turns/002-heroes.txt")" "under 100 lines 0"
    # A hero's hit, then the Sphinx's two attacks: a plan and a hit for each of the two bites.
    expect "first battle recorded: the Sphinx's plans and hits" "$(grep -cE '^  (plan|hit) ' "$rec/replay.txt")" 7
    expect "first battle played from its start" "$(play "$d/play.txt" - --deterministic)" "code 0: 6 turn boundaries compared, 0 differed"
    expect "first battle played: its own replay the same" "$(same_replay "$rec" "$(find "$d/play_saves/Replays" -mindepth 1 -maxdepth 1 -type d | head -1)")" yes
    # From a turn's snapshot: read back as recorded, then every later turn as recorded (an
    # enemies' point is compared once more, when its turn starts after the restore).
    local p n
    for p in "1 heroes:4" "1 enemies:4" "2 heroes:2" "2 enemies:2"; do
        n=${p#*:}; p=${p%:*}
        expect "first battle from $p" "$(play "$d/from_${p/ /_}.txt" "$p" --deterministic)" "code 0: restored turn $p: ok|$n turn boundaries compared, 0 differed"
    done
    expect "first battle to 1 enemies" "$(play "$d/to.txt" - --deterministic --replay-to "1 enemies") $(grep -c 'replay: reached 1 enemies' "$d/to.txt")" "code 0: 3 turn boundaries compared, 0 differed 1"
    # An edited replay: in turn 2, instead of defending, Sullivan uses his bandage (its line as
    # a recording notes it: the game has removed the used bandage by then), walks next to Ovitz,
    # pushes him (Ovitz made movable in the turn's snapshot: no unit of this battle is) and
    # turns; played from turn 2 to the enemies' turn, the playback notes the same actions.
    local first="$rec"
    rec="$d/edited"; rm -rf "$rec"; cp -R "$first" "$rec"
    awk '/^defend sullivan /{print "use sullivan su_bandage1 6 6"; print "item su_bandage1 owner \"\" place 0 deleted"; print "walk sullivan 7 4"; print "push sullivan 7 3"; print "face sullivan 6 4"; next} {print}' "$first/replay.txt" > "$rec/replay.txt"
    printf 'hero ovitz\n  var movable 1\n' >> "$rec/turns/002-heroes.txt"
    expect "edited replay played from 2 heroes" "$(play "$d/edited.txt" "2 heroes" --deterministic --replay-to "2 enemies")" "code 0: restored turn 2 heroes: ok|1 turn boundaries compared, 1 differed"
    expect "edited replay: the playback's actions" \
        "$(grep -E '^(use|walk|push|face|item|end) ' "$(find "$d/play_saves/Replays" -mindepth 1 -maxdepth 1 -type d | head -1)/replay.txt" | sed 's/ seed .*//; s/^end seed.*/end/' | paste -sd'|' -)" \
        'use sullivan su_bandage1 6 6|item su_bandage1 owner "" place 0 deleted|walk sullivan 7 4|push sullivan 7 3|face sullivan 6 4|end'
    expect "edited replay: healed, Ovitz pushed, Sullivan in his square, turned" \
        "$(grep -oE 'replay:   (sullivan: var hp [0-9]+|ovitz: grid [0-9]+ [0-9]+|sullivan: grid [0-9]+ [0-9]+|sullivan: var angle f[0-9.-]{4})' "$d/edited.txt" | sed 's/replay:   //' | paste -sd'|' -)" \
        "ovitz: grid 7 2|sullivan: grid 7 3|sullivan: var angle f1.61|sullivan: var hp 130"
    # Restored at an enemies' point, the heroes' turn before it is not played again: its item
    # lines (here one added: the bandage in Sullivan's hand) would undo the snapshot's state.
    rec="$d/handed"; rm -rf "$rec"; cp -R "$first" "$rec"
    awk '{print} /^turn 1 heroes /{print "item su_bandage1 owner Sullivan place 11 count 0"}' "$first/replay.txt" > "$rec/replay.txt"
    expect "item line before a restored enemies' turn not played" "$(play "$d/handed.txt" "1 enemies" --deterministic --replay-to "2 heroes")" \
        "code 0: restored turn 1 enemies: ok|2 turn boundaries compared, 0 differed"
    rec="$first"
    # An item given in the battle (the party's items to the leader, as the game's give does):
    # noted as item lines, applied in playback.
    use_new_game_save "$d/give_saves"
    run "$d/give.txt" --deterministic --skip-intro-videos --input Source/Verify/Inputs/Battle.txt --quit-after-frames 1250 \
        --repair-items "turn;give Trantigne" --saves "$d/give_saves"
    rec="$(find "$d/give_saves/Replays" -mindepth 1 -maxdepth 1 -type d | head -1)"
    expect "items given: item lines" "$(grep -cE '^item tr_.* owner sullivan ' "$rec/replay.txt")" 9
    expect "items given: played" "$(play "$d/give_play.txt" - --deterministic)" "code 0: 2 turn boundaries compared, 0 differed"
    # The port's heavy battle (--level, a new game; BattleEndTurns.txt ends the heroes' turns): a
    # restore that takes a unit off the grid twice writes over the memory before the grid, here a
    # model's faces, and the Software Renderer stops at the next drawing.
    run "$d/port.txt" --deterministic --skip-videos --level 01__port_heavy --input Source/Verify/Inputs/BattleEndTurns.txt \
        --skip-dialogues --quit-after-script 30 --quit-after-frames 12000 --saves "$d/port_saves"
    rec="$(find "$d/port_saves/Replays" -mindepth 1 -maxdepth 1 -type d | head -1)"
    expect "port battle from 2 heroes: restored without a stray write, drawn" \
        "$(play "$d/port_from.txt" "2 heroes" --deterministic --skip-videos --skip-dialogues --level 01__port_heavy --replay-to "3 heroes"), $(grep -c 'replay: restore ' "$d/port_from.txt" || true) problems" \
        "code 0: restored turn 2 heroes: ok|2 turn boundaries compared, 0 differed, 0 problems"
    # What is gone by a turn stays gone (01__port_silos, a new game: its barrels are obstacles on
    # the grid): turn 1 edited so that a barrel has exploded, another stands on its square and an
    # enemy is dying; Ovitz pushes that barrel (only one the grid holds can be), and the
    # playback's next turn lists the other two as gone.
    run "$d/barrels.txt" --deterministic --skip-intro-videos --skip-dialogues --level 01__port_silos --quit-after-frames 400 --saves "$d/barrels_saves"
    rec="$(find "$d/barrels_saves/Replays" -mindepth 1 -maxdepth 1 -type d | head -1)"
    printf 'push ovitz 4 6\nend\nturn 1 enemies seed 0x00000001 snapshot turns/001-enemies.txt\nturn 2 heroes seed 0x00000001 snapshot turns/002-heroes.txt\n' >> "$rec/replay.txt"
    printf 'gone object 01sl_barrel1\nobject 01sl_barrel2\n  grid 4 6\nhero ovitz\n  grid 4 5\nenemy 01sl_rc2\n  grid - -\n  away 1\n  var hp 0\n' >> "$rec/turns/001-heroes.txt"
    expect "a gone barrel, one on its square, a dying enemy: restored" \
        "$(play "$d/barrels_play.txt" "1 heroes" --deterministic --skip-dialogues --level 01__port_silos --replay-to "2 heroes" --quit-after-frames 3000 | cut -d'|' -f1)" "code 0: restored turn 1 heroes: ok"
    expect "a gone barrel, one on its square, a dying enemy: the next turn" \
        "$(awk '/^gone (object|enemy) /; /^object 01sl_barrel2$/{p=1; next} /^[a-z]/{p=0} p && /grid/{print "barrel2" $0}' "$(find "$d/play_saves/Replays" -mindepth 1 -maxdepth 1 -type d | head -1)/turns/001-enemies.txt" | sort | paste -sd'|' -)" \
        "barrel2  grid 4 7|gone enemy 01sl_rc2|gone object 01sl_barrel1"
}

group_levelup() {
    local d="$out/levelup"; rm -rf "$d"; mkdir -p "$d"
    local rec
    # A level-up (BattleLevelUp.txt: Sullivan one point short of his next level, so the rocket's
    # hit raises it): the points put in at OK, two to Luck and one to Accuracy, noted as a line
    # and played back by the game's own buttons' functions. Then Ovitz's portrait is clicked
    # and the turn ends with him selected: noted as "select ovitz" (the defend in turn 2 is his;
    # a hero the game selects by itself, as the defend button does next, is not noted).
    use_new_game_save "$d/levelup_saves"
    run "$d/levelup.txt" --deterministic --skip-intro-videos --input Source/Verify/Inputs/BattleLevelUp.txt --quit-after-script 30 --quit-after-frames 5000 \
        --repair-items "190;equip cw_rocket_launcher.s Sullivan;ammo ca_rockets.s Sullivan 5;experience Sullivan 1" --saves "$d/levelup_saves"
    rec="$(find "$d/levelup_saves/Replays" -mindepth 1 -maxdepth 1 -type d | head -1)"
    expect "level-up: its line, Sullivan's level, luck and accuracy" \
        "$(grep '^levelup ' "$rec/replay.txt" | sed 's/ seed .*//') $(awk '/^hero sullivan/{p=1; next} /^[a-z]/{p=0} p && /var (level|luck|accuracy) /{print $3}' "$rec/turns/001-enemies.txt" | paste -sd' ' -)" \
        "levelup sullivan 0 0 2 1 0 0 f91 f32 2"
    expect "level-up: actions" "$(grep -E '^[a-z]' "$rec/replay.txt" | grep -vE '^(turn|version|level|entered|recorded|built|commit|port-version) ' | cut -d' ' -f1-2 | paste -sd, -)" \
        "walk sullivan,attack sullivan,levelup sullivan,select ovitz,end seed,defend ovitz,end seed"
    expect "level-up: played" "$(play "$d/levelup_play.txt" - --deterministic)" "code 0: 6 turn boundaries compared, 0 differed"
    expect "level-up: its own replay the same" "$(same_replay "$rec" "$(find "$d/play_saves/Replays" -mindepth 1 -maxdepth 1 -type d | head -1)")" yes
    # The Decoys' Distractors made before the battle in the recording program's run (they number
    # a new one's name): set at the start from the base (here edited: 3 made), so every boundary
    # compares the same.
    local first_levelup="$rec"
    rec="$d/distractors"; rm -rf "$rec"; cp -R "$first_levelup" "$rec"
    sed -i '' 's/^distractors 0$/distractors 3/' "$rec/base/battle.txt"
    expect "Distractors made before: set at the start" "$(grep -c '^distractors 3$' "$rec/base/battle.txt") $(play "$d/distractors.txt" - --deterministic)" \
        "1 code 0: 6 turn boundaries compared, 0 differed"
    # Item lines are played with the action they were noted before. Two edited copies, Sullivan
    # with his pistol in hand (12 rounds) and the spider next to him, played side by side:
    # - he always counters and is one point short of level 3: the counter-attack's ammo line
    #   comes before the level-up's while the spider stays busy until the level-up is over
    #   (given 30 health: the 2 left of it in the recording would not outlast the counter-attack,
    #   and its death ends the battle before the level-up);
    # - he shoots enraged at a neighbour, which starts with the camera's close-up, the attacker
    #   not busy yet: the ammo line must not be played before the shot has taken its round.
    local pistol='item repair_0_cw_rocket_launcher\n  place 1\n  var place 1\nitem su_pistol\n  place 11\n  var place 11\nhero sullivan\n  hand su_pistol\n'
    local counter="$d/counter" closeup="$d/closeup" ammo='item su_am_pistol owner Sullivan place 1 count 11'
    rm -rf "$counter" "$closeup"; cp -R "$first_levelup" "$counter"; cp -R "$first_levelup" "$closeup"
    printf "$pistol  var counterAttack f100\n  var experience 499\nenemy 01b_sfinks\n  var hp 30\n" >> "$counter/turns/001-enemies.txt"
    awk -v ammo="$ammo" '{print} /^turn 1 enemies /{print "counter sullivan su_pistol 5 6"; print ammo; print "levelup sullivan 0 0 2 1 0 0"}' "$first_levelup/replay.txt" > "$counter/replay.txt"
    printf "$pistol  enraged 1\n" >> "$closeup/turns/002-heroes.txt"
    awk -v ammo="$ammo" '/^defend /{print "attack sullivan su_pistol 5 6"; print ammo; next} {print}' "$first_levelup/replay.txt" > "$closeup/replay.txt"
    (rec="$closeup"; play_saves="$d/closeup_saves"; play "$d/closeup.txt" "2 heroes" --deterministic --replay-to "2 enemies" --quit-after-frames 3000) > "$d/closeup_result.txt" &
    local beside=$!
    rec="$counter"
    expect "level-up in a counter-attack: played" \
        "$(play "$d/counter.txt" "1 enemies" --deterministic --replay-to "2 heroes" --quit-after-frames 3500) $(grep -oE 'replay:   (sullivan: var (level|luck|accuracy)|su_am_pistol: var counter) f?[0-9]+' "$d/counter.txt" | sed 's/.* var //' | paste -sd, -)" \
        "code 0: restored turn 1 enemies: ok|2 turn boundaries compared, 1 differed accuracy f92,luck f34,level 3,counter 11"
    # The same without the counter-attack's line: the game waits for the player, playback declines.
    grep -v '^counter ' "$first_levelup/replay.txt" > "$counter/replay.txt"
    expect "counter-attack with no line: declined" \
        "$(play "$d/declined.txt" "1 enemies" --deterministic --replay-to "2 heroes" --quit-after-frames 3500 | cut -d: -f1) $(grep -c 'a counter-attack of sullivan the replay holds no line for: declined' "$d/declined.txt") $(grep -c 'replay: reached 2 heroes' "$d/declined.txt")" \
        "code 0 1 1"
    wait $beside || true
    expect "attack with a close-up: one round used" "$(cat "$d/closeup_result.txt") $(grep -oE 'su_am_pistol: var counter [0-9]+' "$d/closeup.txt")" \
        "code 0: restored turn 2 heroes: ok|1 turn boundaries compared, 1 differed su_am_pistol: var counter 11"
    rec="$first_levelup"
}

group_hotel() {
    local d="$out/hotel"; rm -rf "$d"; mkdir -p "$d"
    local rec
    # The hotel entrance (--level, a new game; BattleEndTurns.txt ends the heroes' turns): six
    # enemies' plans play at once (enemy_moves.rs), with attacks from turn 2 on.
    run "$d/hotel.txt" --deterministic --skip-intro-videos --level 04__city_hotelentrance --input Source/Verify/Inputs/BattleEndTurns.txt \
        --skip-dialogues --quit-after-script 30 --quit-after-frames 12000 --saves "$d/hotel_saves"
    rec="$(find "$d/hotel_saves/Replays" -mindepth 1 -maxdepth 1 -type d | head -1)"
    expect "hotel recorded: entered as a new game, turns, plans, hits" \
        "$(grep '^entered ' "$rec/replay.txt"), $(grep -c '^turn ' "$rec/replay.txt"), $(grep -c '^  plan ' "$rec/replay.txt"), $(grep -c '^  hit ' "$rec/replay.txt")" \
        "entered new-game, 8, 18, 10"
    expect "hotel played from its start" "$(play "$d/hotel_play.txt" - --deterministic --skip-dialogues --level 04__city_hotelentrance)" "code 0: 8 turn boundaries compared, 0 differed"
    expect "hotel from its last enemies' turn" "$(play "$d/hotel_from.txt" "last enemies" --deterministic --skip-dialogues --level 04__city_hotelentrance)" \
        "code 0: restored turn 3 enemies: ok|2 turn boundaries compared, 0 differed"
}

group_aim() {
    local d="$out/aim"; rm -rf "$d"; mkdir -p "$d"
    # aim_mode_update (f_00452520) is a replacement hook (aim.rs). In the attack aiming mode the
    # game sent every left click to the tile under the mouse, the battle panel's too (a tile
    # hidden behind it); now a click on the panel is first given to battle_panel_update
    # (f_004b2440), as the normal mode does, and cancels the aim. BattleAimPanel.txt aims (20
    # frames into the heroes' turn) and clicks on the panel (100): the Mac's cursor is the crosshair
    # from 21, the pointer again at 101. (A right click still cancels: the original.) Before that, at 60, a click on
    # an empty tile next to Cole (fists: weapon class 0xa) is ignored (empty_attack.rs) and the aim
    # stays; the original punches the empty tile.
    use_new_game_save "$d/AimLoad"
    run "$d/aim.txt" --trace-game --trace-cursor --hardware-cursor --deterministic --skip-intro-videos --input Source/Verify/Inputs/BattleAimPanel.txt --quit-after-script 60 --quit-after-frames 3000 --saves "$d/AimLoad"
    local R="$d/aim.txt"
    expect "aim: ends with its script"        "$code" 4
    expect "aim: the click cancels the aim"    "$(grep -E '^gorky17: aim: ' "$R" | sed 's/^gorky17: aim: //' | paste -sd'|' -)" "mode 0x452520 is running|click on the battle panel in mode 0x452520, cancelled"
    expect "aim: the empty tile not attacked"  "$(grep -E '^gorky17: empty attack: ' "$R" | sed 's/^gorky17: empty attack: //' | paste -sd'|' -)" "nothing to hit at 5,4 (weapon class 0xa), the click ignored"
    expect "aim: crosshair, then the pointer"  "$(awk -v turn="$(turn_frame "$R")" '/^gorky17: cursor shown at frame / { f = $6 + 0; if (f > turn + 10) { sub(/.*at frame [0-9]+/, f - turn); print } }' "$R" | paste -sd'|' -)" \
        "21: 45x45, hotspot 22,22|51: 45x45, hotspot 22,22|91: 45x45, hotspot 22,22|101: 32x26, hotspot 0,0"
    # attack_preview.rs (aim_mode_draw's hook): BattleAimPreview.txt aims Sullivan's rocket
    # launcher (70 damage, his level 1: skill 10%) at the spider at full range: one card, on the
    # spider; rolls 0-80 give 35-44, its armour class not yet known ("?"), a weapon that cannot miss.
    use_new_game_save "$d/PreviewLoad"
    run "$d/preview.txt" --trace-game --deterministic --skip-intro-videos --input Source/Verify/Inputs/BattleAimPreview.txt --quit-after-script 60 --quit-after-frames 3000 \
        --repair-items "turn;equip cw_rocket_launcher.s Sullivan;ammo ca_rockets.s Sullivan 5" --saves "$d/PreviewLoad"
    expect "aim: the preview card on the spider"   "$(grep -E '^gorky17: attack preview: ' "$d/preview.txt" | sed 's/^gorky17: attack preview: //' | paste -sd'|' -)" "35-44? damage, 100% hit"
    # uzi_burst.rs: BattleRocket.txt with the Uzi (25 damage; its hit covers three tiles side by
    # side) fires at the spider, which stands on two of them: two hits of 80% of the rolled 10,
    # the second as the muzzle's flash ends, and the card shows their sum. With --no-uzi-hits-each-tile: one hit of all of it.
    local uzi_items="turn;equip cw_chaingun.s Sullivan;ammo ca_chaingun_ammo.s Sullivan 20"
    use_new_game_save "$d/UziLoad"
    run "$d/uzi.txt" --trace-game --deterministic --skip-intro-videos --input Source/Verify/Inputs/BattleRocket.txt --quit-after-script 200 --quit-after-frames 4000 \
        --repair-items "$uzi_items" --saves "$d/UziLoad"
    expect "aim: the Uzi counts both of the spider's tiles" "$(grep -E '^gorky17: (attack preview|uzi burst): ' "$d/uzi.txt" | sed 's/^gorky17: //' | paste -sd'|' -)" \
        "attack preview: 14-16? damage, 100% hit|uzi burst: 01b_sfinks on 2 tiles, 2 hits of 8 over 80 ticks|uzi burst: hit 2 of 2"
    use_new_game_save "$d/UziOriginalLoad"
    run "$d/uzi_original.txt" --trace-game --deterministic --skip-intro-videos --input Source/Verify/Inputs/BattleRocket.txt --quit-after-script 200 --quit-after-frames 4000 \
        --repair-items "$uzi_items" --saves "$d/UziOriginalLoad" --no-uzi-hits-each-tile
    expect "aim: the Uzi as the original"           "$(grep -E '^gorky17: (attack preview|uzi burst): ' "$d/uzi_original.txt" | sed 's/^gorky17: //' | paste -sd'|' -)" \
        "attack preview: 9-11? damage, 100% hit"
    # empty_attack.rs: BattleAimParty.txt aims the rocket launcher at an empty tile beside the other
    # hero (8,4; the blast covers the party, no enemy): ignored. Then at an empty tile beside the spider (3,4): its
    # blast reaches the spider, so the rocket fires (attack_cards.rs traces the attack).
    use_new_game_save "$d/PartyLoad"
    run "$d/party.txt" --trace-game --deterministic --skip-intro-videos --input Source/Verify/Inputs/BattleAimParty.txt --quit-after-script 90 --quit-after-frames 3000 \
        --repair-items "turn;equip cw_rocket_launcher.s Sullivan;ammo ca_rockets.s Sullivan 5" --saves "$d/PartyLoad"
    expect "aim: the party alone not attacked"   "$(grep -E '^gorky17: (empty attack: |attack cards: [0-9])' "$d/party.txt" | sed 's/^gorky17: //' | paste -sd'|' -)" \
        "empty attack: only the party to hit at 8,4 (weapon class 0x5), the click ignored|attack cards: 1 target(s) from 6,4 at 3,4"
    # The Decoy (weapon class 0x12) is placed only on a free tile and used up anyway: BattleDecoy.txt
    # walks Sullivan next to Ovitz (7,4), aims the Decoy at Ovitz's tile (7,3): ignored, also with
    # --no-refuse-empty-attacks (the Decoy has its own switch). Then at the free tile he came from
    # (6,4): placed (attack_cards.rs traces the use, no target). With --no-weaker-decoy the first
    # click uses the Decoy up on Ovitz's tile (his card shows), as the original does.
    use_new_game_save "$d/DecoyLoad"
    run "$d/decoy.txt" --trace-game --deterministic --skip-intro-videos --input Source/Verify/Inputs/BattleDecoy.txt --quit-after-script 60 --quit-after-frames 3000 \
        --repair-items "turn;equip cw_actracting_device.s Sullivan" --saves "$d/DecoyLoad" --no-refuse-empty-attacks
    expect "aim: no Decoy on a taken tile"        "$(grep -E '^gorky17: (empty attack: |attack cards: [0-9])' "$d/decoy.txt" | sed 's/^gorky17: //' | paste -sd'|' -)" \
        "empty attack: no room for the decoy at 7,3 (weapon class 0x12), the click ignored|attack cards: 0 target(s) from 7,4 at 6,4"
    use_new_game_save "$d/DecoyOriginalLoad"
    run "$d/decoy_original.txt" --trace-game --deterministic --skip-intro-videos --input Source/Verify/Inputs/BattleDecoy.txt --quit-after-script 60 --quit-after-frames 3000 \
        --repair-items "turn;equip cw_actracting_device.s Sullivan" --saves "$d/DecoyOriginalLoad" --no-weaker-decoy
    expect "aim: the Decoy wasted as the original" "$(grep -E '^gorky17: (empty attack: |attack cards: [0-9])' "$d/decoy_original.txt" | sed 's/^gorky17: //' | paste -sd'|' -)" \
        "attack cards: 1 target(s) from 7,4 at 7,3"
}

group_bomb() {
    local d="$out/bomb"; rm -rf "$d"; mkdir -p "$d"
    bombs() { grep -E '^gorky17: (time bomb: |empty attack: |attack cards: [0-9])' "$1" | sed 's/^gorky17: //' | paste -sd'|' -; }
    # time_bombs.rs: BattleTimeBomb.txt has Sullivan place a bomb at 5,5 and Ovitz shoot along the row
    # from 6,5 at the spider behind it (2,5). With --no-shoot-time-bombs the line ends at the bomb: out of reach.
    local items="turn;equip cw_time_bomb.s Sullivan;equip cw_pistol.s Ovitz;ammo ca_pistolammo.s Ovitz 20" v
    for v in over over_original; do
        use_new_game_save "$d/${v}_saves"
        run "$d/$v.txt" --trace-game --deterministic --skip-intro-videos --input Source/Verify/Inputs/BattleTimeBomb.txt --quit-after-script 60 --quit-after-frames 4000 \
            --repair-items "$items" --saves "$d/${v}_saves" $([ "$v" = over_original ] && echo --no-shoot-time-bombs)
    done
    expect "bomb: a shot over it"                 "$(bombs "$d/over.txt")" "attack cards: 1 target(s) from 5,6 at 5,5|attack cards: 1 target(s) from 6,5 at 2,5"
    expect "bomb: in the way as the original"     "$(bombs "$d/over_original.txt")" "attack cards: 1 target(s) from 5,6 at 5,5"
    # BattleTimeBombChain.txt: Ovitz places a second at 6,6, Trantigne shoots the first from 5,0.
    use_new_game_save "$d/chain_saves"
    run "$d/chain.txt" --trace-game --deterministic --skip-intro-videos --input Source/Verify/Inputs/BattleTimeBombChain.txt --quit-after-script 200 --quit-after-frames 4000 \
        --repair-items "turn;equip cw_time_bomb.s Sullivan;equip cw_time_bomb.s Ovitz;equip cw_pistol.s Trantigne;ammo ca_pistolammo.s Trantigne 20" --saves "$d/chain_saves"
    expect "bomb: one shot sets off another"      "$(bombs "$d/chain.txt" | sed -E 's/hit for [0-9]+/hit/g')" \
        "attack cards: 1 target(s) from 5,6 at 5,5|attack cards: 2 target(s) from 6,5 at 6,6|attack cards: 0 target(s) from 5,0 at 5,5|time bomb: TimeBomb1 hit, goes off in 4 ticks|time bomb: TimeBomb1 goes off|time bomb: TimeBomb2 hit, goes off in 4 ticks|time bomb: TimeBomb2 goes off"
    # BattleScriptedBomb.txt: the large bomb of 03__museum_redcard takes a pistol shot (a line past it
    # stays out of reach) and goes off in the sixth enemies' turn, which loses the battle. The enemies' attacks deal 1, so
    # that the heroes live to see it.
    printf '%s 1\n' wp_headnail.ss wp_jetelmer_long.ss wp_jetelmer_short.ss wp_paingod.ss > "$d/enemy_damage.txt"
    mkdir -p "$d/large_saves"
    run "$d/large.txt" --trace-game --deterministic --skip-videos --skip-dialogues --level 03__museum_redcard --input Source/Verify/Inputs/BattleScriptedBomb.txt \
        --quit-after-script 900 --quit-after-frames 6500 --no-refuse-empty-attacks --enemy-damage "$d/enemy_damage.txt" \
        --repair-items "turn;equip cw_pistol.s Ovitz;ammo ca_pistolammo.s Ovitz 20" --saves "$d/large_saves"
    expect "bomb: the battle's own shrugs off a shot" "$(bombs "$d/large.txt" | tr '|' '\n' | grep -E 'time bomb|empty|from 5,7 at 5,[89]' | paste -sd'|' -)" "attack cards: 0 target(s) from 5,7 at 5,8"
    expect "bomb: the battle's own keeps its count" "$(cat "$d"/large_saves/Replays/*/replay.txt | grep -E '^(turn [0-9]+ enemies|over)' | sed 's/ seed.*//' | tail -2 | paste -sd'|' -)" "turn 6 enemies|over defeat"
}

group_decoy() {
    local d="$out/decoy"; rm -rf "$d"; mkdir -p "$d"
    # enemy_ai.rs: the Decoy lures for one enemies' turn. BattleDecoyPull.txt places one at 8,16 in
    # 01__port_park, another at 10,15 and a third at 9,17 in the next two heroes' turns, each
    # followed by an enemies' turn, then a fourth. In each of the three every enemy is lured
    # (turns 18): hornet04 walks straight toward it, hornet02 stops behind the units in its short
    # way and later stands beside the second (which in the game lets it go for the rest of the
    # battle, so it would attack in the third's turn), garcia1 (whose class scores with its own
    # copy, which ignores the Decoy) comes near without attacking, and each plan ends turning to
    # the Decoy; at each turn's end the Decoy fades out and its rings die out, and in the fourth
    # they fight (hornet02 and garcia1 attack). With --no-weaker-decoy the first stands on:
    # hornet04 walks away (a square with no way to it counts 100, which with the Hornet's
    # aicPlayerDist 3000 overflows into the best score), garcia1 attacks from the second turn
    # and hornet02 from the third.
    # --skip-dialogues: the opening's speech is as long as the language makes it, and in English
    # the heroes' turn started after the first click.
    for v in pull pull_original; do
        rm -rf "$d/${v}_saves"; mkdir -p "$d/${v}_saves"
        run "$d/$v.txt" --trace-game --deterministic --skip-intro-videos --skip-dialogues --level 01__port_park --input Source/Verify/Inputs/BattleDecoyPull.txt \
            --quit-after-script 30 --quit-after-frames 12000 --saves "$d/${v}_saves" \
            --repair-items "turn;equip cw_actracting_device.s Sullivan;equip cw_actracting_device.s Trantigne;equip cw_actracting_device.s Ovitz" \
            $([ "$v" = pull_original ] && echo --no-weaker-decoy)
    done
    decoy_plans() {
        grep -E '^gorky17: (attack cards: [0-9]|enemy moves: plan [0-9]+ 01pr_(hornet04|hornet02|garcia1): [0-9]|enemy ai: the Decoy)' "$1" \
            | sed -E 's/^gorky17: //; s/enemy moves: plan [0-9]+ 01pr_//; s/ steps to / /; s/ by 2x2.*attack at / attack /; s/ by 2x2.*//; s/ over .*//; s/the Decoy [0-9a-f]+ /the Decoy /; s/rings [0-9a-f]+ /rings /' | paste -sd'|' -
        echo "turns $(grep -c 'turns to the Decoy' "$1" | tr -d ' ')"
    }
    expect "decoy: the Decoy lures for one turn"    "$(decoy_plans "$d/pull.txt" | paste -sd'|' -)" \
        "attack cards: 0 target(s) from 7,16 at 8,16|hornet04: 2 (7, 24)|hornet02: 3 (11, 14)|garcia1: 3 (6, 19)|enemy ai: the Decoy has had its turn and fades out|attack cards: 0 target(s) from 10,14 at 10,15|enemy ai: the Decoy's rings have died out|hornet04: 3 (7, 21)|hornet02: 0 (11, 14)|garcia1: 2 (6, 17)|enemy ai: the Decoy has had its turn and fades out|attack cards: 0 target(s) from 9,16 at 9,17|enemy ai: the Decoy's rings have died out|hornet04: 2 (9, 20)|hornet02: 0 (11, 14)|garcia1: 0 (6, 17)|enemy ai: the Decoy has had its turn and fades out|attack cards: 1 target(s) from 5,15 at 7,16|hornet04: 2 (11, 19)|attack cards: 1 target(s) from 10,12 at 10,14|attack cards: 1 target(s) from 11,14 at 10,14|hornet02: 3 (14, 14) attack (10, 14)|attack cards: 1 target(s) from 6,17 at 7,16|garcia1: 3 (6, 20) attack (7, 16)|enemy ai: the Decoy's rings have died out|turns 18"
    expect "decoy: the Decoy as the original"       "$(decoy_plans "$d/pull_original.txt" | paste -sd'|' -)" \
        "attack cards: 0 target(s) from 7,16 at 8,16|hornet04: 2 (9, 24)|hornet02: 3 (11, 14)|garcia1: 3 (6, 19)|attack cards: 0 target(s) from 10,14 at 10,15|hornet04: 2 (11, 25)|hornet02: 0 (11, 14)|attack cards: 1 target(s) from 6,17 at 7,16|garcia1: 3 (6, 18) attack (7, 16)|attack cards: 0 target(s) from 9,16 at 9,17|hornet04: 2 (13, 23)|attack cards: 1 target(s) from 11,14 at 10,14|hornet02: 3 (14, 14) attack (10, 14)|garcia1: 2 (7, 20)|attack cards: 1 target(s) from 11,14 at 10,14|hornet02: 3 (11, 14) attack (10, 14)|hornet04: 2 (11, 24)|garcia1: 2 (5, 19)|turns 0"
}

group_cards() {
    local d="$out/cards"; rm -rf "$d"; mkdir -p "$d"
    # attack_cards.rs (attack_start's hook): BattleAttackCards.txt fires the rocket at the spider
    # with the mouse moved off it, then ends the turn and the spider attacks Sullivan: each
    # target's card shows from the attack's animation on (the spider's plan, made 2 s before,
    # walks and waits first) until the hit has landed and the animation ended, plus 1 s.
    use_new_game_save "$d/CardsLoad"
    run "$d/cards.txt" --trace-game --deterministic --skip-intro-videos --input Source/Verify/Inputs/BattleAttackCards.txt --quit-after-script 120 --quit-after-frames 4000 \
        --repair-items "turn;equip cw_rocket_launcher.s Sullivan;ammo ca_rockets.s Sullivan 5" --saves "$d/CardsLoad"
    expect "cards: the targets' cards, both attacks" "$(grep -E '^gorky17: attack cards: ' "$d/cards.txt" | sed 's/^gorky17: attack cards: //' | paste -sd'|' -)" \
        "1 target(s) from 6,6 at 2,6|shown after 0.13 s|over after 3.18 s shown|1 target(s) from 4,5 at 6,6|shown after 2.07 s|over after 2.98 s shown"
    # attack_cards.rs: BattleInvisibleAttack.txt ends the heroes' turn in the Invisibles' lab; an
    # Invisible's plan is made while others are planned, its walk's steps held back
    # (enemy_moves.rs), and the hero it attacks gets a card from its wait to the hit on. It fades
    # in and winds up while its target shows (aim_ahead.rs); its wait after the hit is cut to a
    # third and its wait after its fade-out ends once it is unseen (enemy_turn.rs, enemy-gap 0).
    rm -rf "$d/InvisibleSaves"; mkdir -p "$d/InvisibleSaves"
    run "$d/invisible.txt" --trace-game --deterministic --skip-intro-videos --skip-dialogues --level 05__lab_generatorentrance \
        --input Source/Verify/Inputs/BattleInvisibleAttack.txt --quit-after-script 30 --quit-after-frames 4000 --saves "$d/InvisibleSaves"
    expect "cards: an Invisible's target's card"    "$(grep -E '^gorky17: (attack cards|aim ahead|enemy turn: pause after (the hit|fading out))' "$d/invisible.txt" | sed 's/^gorky17: //' | paste -sd'|' -)" \
        "attack cards: 1 target(s) from 5,8 at 4,8|aim ahead: 05ge_invisible3 winds up during its waits, its hit at 40|aim ahead: 05ge_invisible3 attacks, 19 ticks to the hit instead of 40|attack cards: shown after 1.87 s|enemy turn: pause after the hit 39 -> 13 ticks|enemy turn: pause after fading out 79 -> 18 ticks|attack cards: over after 2.65 s shown"
    # weapon_levels.rs: the same attack with Sullivan at level 12 with the rocket launcher and 44
    # hits landed (his hit wins the battle). The rolled damage and the card's range are 110% of the original's; the hit is his 45th, which
    # raises him to level 13. With --no-higher-weapon-levels: no bonus, no level past 10.
    use_new_game_save "$d/LevelsLoad"
    run "$d/levels.txt" --trace-game --deterministic --skip-intro-videos --input Source/Verify/Inputs/BattleRocket.txt --quit-after-script 160 --quit-after-frames 4000 \
        --repair-items "turn;equip cw_rocket_launcher.s Sullivan;ammo ca_rockets.s Sullivan 5;level Sullivan 12 44" --saves "$d/LevelsLoad"
    expect "cards: level 12 does 110%, then 13"          "$(grep -E '^gorky17: (attack preview|weapon level): ' "$d/levels.txt" | sed 's/^gorky17: //' | paste -sd'|' -)" \
        "attack preview: 70-77? damage, 100% hit|weapon level: rolled 70 x 22/20 = 77|weapon level: sullivan up to 13 (45 hits)"
    use_new_game_save "$d/LevelsOriginalLoad"
    run "$d/levels_original.txt" --trace-game --deterministic --skip-intro-videos --input Source/Verify/Inputs/BattleRocket.txt --quit-after-script 160 --quit-after-frames 4000 \
        --repair-items "turn;equip cw_rocket_launcher.s Sullivan;ammo ca_rockets.s Sullivan 5;level Sullivan 12 44" --saves "$d/LevelsOriginalLoad" --no-higher-weapon-levels
    expect "cards: level 12 as the original"        "$(grep -E '^gorky17: (attack preview|weapon level): ' "$d/levels_original.txt" | sed 's/^gorky17: //' | paste -sd'|' -)" \
        "attack preview: 64-70? damage, 100% hit"
}

group_stun() {
    local d="$out/stun"; rm -rf "$d"; mkdir -p "$d"
    # stun_resistance.rs: BattleStunTwice.txt tranquilizes the spider with a dart, ends the turn
    # and fires again in the next: resisted (the immunity's text floats). With
    # --no-stun-resistance and the opt-in --short-stuns (stun_turns.rs) the second dart stuns
    # again: each start is cut to one turn.
    local stun_items="190;equip cw_dartgun.s Sullivan;ammo ca_darts.s Sullivan 10"
    stun_lines() { grep -E '^gorky17: stun (resistance|turns): ' "$1" | sed -E 's/^gorky17: //; s/: [0-9a-f]+ /: /' | paste -sd'|' -; }
    use_new_game_save "$d/StunLoad"
    run "$d/stun.txt" --deterministic --skip-intro-videos --input Source/Verify/Inputs/BattleStunTwice.txt --quit-after-script 30 --quit-after-frames 5000 \
        --repair-items "$stun_items" --saves "$d/StunLoad"
    expect "stun: the second stun resisted"         "$(stun_lines "$d/stun.txt")" \
        "stun resistance: resists slot 6 from now on|stun resistance: resists slot 6"
    use_new_game_save "$d/StunOriginalLoad"
    run "$d/stun_original.txt" --deterministic --skip-intro-videos --input Source/Verify/Inputs/BattleStunTwice.txt --quit-after-script 30 --quit-after-frames 5000 \
        --repair-items "$stun_items" --saves "$d/StunOriginalLoad" --no-stun-resistance --short-stuns
    expect "stun: stunned again, one turn each"      "$(stun_lines "$d/stun_original.txt")" \
        "stun turns: tranquilized 2 -> 1 turn|stun turns: tranquilized 2 -> 1 turn"
    # With --no-short-boss-stuns a boss's stun keeps two turns, as the original; by default only a
    # boss's stun is cut: the new game save's spider, frozen through --repair-items
    # (fighter_start_state, as a hit) once Battle.txt has started the battle, keeps its two turns;
    # in the Incubi's boss fight, an Incubus frozen the same way gets one.
    mkdir -p "$d/StunBossOriginalSaves"
    run "$d/stun_boss_original.txt" --deterministic --skip-videos --skip-dialogues --level 05__lab_incubus --quit-after-frames 900 \
        --repair-items "800;state incubus 2" --saves "$d/StunBossOriginalSaves" --no-stun-resistance --no-short-boss-stuns
    expect "stun: a boss's stun as the original"    "$(grep -E '^gorky17: (stun turns|repair): ' "$d/stun_boss_original.txt" | sed -E 's/^gorky17: //; s/: [0-9a-f]+ /: /' | paste -sd'|' -)" \
        "repair: incubus: state 2 started"
    use_new_game_save "$d/StunBossOnlyLoad"
    run "$d/stun_boss_only.txt" --deterministic --skip-intro-videos --input Source/Verify/Inputs/Battle.txt --quit-after-frames 1040 \
        --repair-items "turn;state 01b_sfinks 2" --saves "$d/StunBossOnlyLoad" --no-stun-resistance
    expect "stun: a minion's stun as the original"  "$(grep -E '^gorky17: (stun turns|repair): ' "$d/stun_boss_only.txt" | sed -E 's/^gorky17: //; s/: [0-9a-f]+ /: /' | paste -sd'|' -)" \
        "repair: 01b_sfinks: state 2 started"
    mkdir -p "$d/StunBossSaves"
    run "$d/stun_boss.txt" --deterministic --skip-videos --skip-dialogues --level 05__lab_incubus --quit-after-frames 900 \
        --repair-items "800;state incubus 2" --saves "$d/StunBossSaves" --no-stun-resistance
    expect "stun: a boss's stun cut to one turn"    "$(grep -E '^gorky17: (stun turns|repair): ' "$d/stun_boss.txt" | sed -E 's/^gorky17: //; s/: [0-9a-f]+ /: /' | paste -sd'|' -)" \
        "stun turns: (boss) frozen 2 -> 1 turn|repair: incubus: state 2 started"
}

group_items() {
    local d="$out/items"; rm -rf "$d"; mkdir -p "$d"
    # item_list_update and item_list_draw (f_004b0f90, f_004b12f0) are replacement hooks
    # (item_list.rs): the item list shows its items in a grid (4 or 5 rows, up to 3 columns, filled row by row). The
    # first hero of the new game save has 9 entries with its two ammo stacks: 5 rows, 2 columns.
    # BattleItemList.txt opens the list with the give button (ammo is listed only for a
    # give), moves onto the second column's third item and clicks it: "Give
    # Matches" (a target mode, the list closed). Pictures with the list open and after the pick. The
    # entries are in item_order.rs's order (item ids): Rifle, Pistol, their ammo, Bayonet,
    # Matches, Bandage, Adhesive Tape, Food.
    # BattleItemListPlain.txt opens it with its own button: 7 entries, ammo left out (the pistol
    # and the rifle show theirs in their cells). Picture at 1100.
    use_new_game_save "$d/ItemsLoad"
    use_new_game_save "$d/PlainLoad"
    run "$d/items.txt" --trace-game --deterministic --skip-intro-videos --input Source/Verify/Inputs/BattleItemList.txt --quit-after-script 40 --quit-after-frames 3000 --saves "$d/ItemsLoad"
    local R="$d/items.txt"
    expect "items: ends with its script"       "$code" 4
    expect "items: 9 entries in 2 columns"     "$(grep -E '^gorky17: item list: ' "$R" | sed 's/^gorky17: item list: //' | paste -sd'|' -)" "9 entries, 5 rows, 2 columns"
    expect "items: entries by group and damage" "$(grep -E '^gorky17: item order: item list: ' "$R" | sed 's/^gorky17: item order: item list: //' | paste -sd'|' -)" "98 49 99 79 43 80 71 72 69"
    same "items: picture with the list open" "$(picture_at "$R" 60)"
    same "items: picture after the pick" "$(picture_at "$R" 140)"
    run "$d/plain.txt" --trace-game --deterministic --skip-intro-videos --input Source/Verify/Inputs/BattleItemListPlain.txt --quit-after-script 30 --quit-after-frames 3000 --saves "$d/PlainLoad"
    R="$d/plain.txt"
    expect "items: plain list ends with its script" "$code" 4
    expect "items: plain list without ammo"    "$(grep -E '^gorky17: item list: ' "$R" | sed 's/^gorky17: item list: //' | paste -sd'|' -)" "7 entries, 4 rows, 2 columns"
    same "items: picture of the plain list" "$(picture_at "$R" 60)"
    # The plain list again with two vests given to the hero (save_repair.rs: Item_New): armour is
    # left out like the ammo (7 entries); --no-usable-items-only lists all 10 (the vests one),
    # in a third column, as two would leave no empty cell at the end.
    local vests="150;ammo ci_vest.s Sullivan 1;ammo ci_vest.s Sullivan 1"
    use_new_game_save "$d/VestLoad"
    run "$d/vest.txt" --trace-game --deterministic --skip-intro-videos --input Source/Verify/Inputs/BattleItemListPlain.txt --quit-after-script 30 --quit-after-frames 3000 --saves "$d/VestLoad" --repair-items "$vests"
    expect "items: plain list without armour"  "$(grep -E '^gorky17: item list: ' "$d/vest.txt" | sed 's/^gorky17: item list: //' | paste -sd'|' -)" "7 entries, 4 rows, 2 columns"
    use_new_game_save "$d/VestOrigLoad"
    run "$d/vest_orig.txt" --trace-game --deterministic --skip-intro-videos --input Source/Verify/Inputs/BattleItemListPlain.txt --quit-after-script 30 --quit-after-frames 3000 --saves "$d/VestOrigLoad" --repair-items "$vests" --no-usable-items-only
    expect "items: original list with armour"  "$(grep -E '^gorky17: item list: ' "$d/vest_orig.txt" | sed 's/^gorky17: item list: //' | paste -sd'|' -)" "10 entries, 4 rows, 3 columns"
    # Two fingers on the trackpad (scroll_pan.rs; ScrollPanels.txt, its comments say what each
    # step should do): the load menu, the inventory's bag and the item list, with 32 weapons more
    # for Sullivan so the bag and the list have more than they show. Each line: a list that took
    # the scrolling, the rows it moved, where it got to.
    local weapons="190" w
    for w in actracting_device axe baseball bayonet blaster bomb_stun chaingun crowbar dartgun distractor energy_beam explosives \
             flame_thrower flaregun gas_grenade gasoline grenade hammer ion_rifle kduster knife_throwing lighting_strike matches \
             missile molotov napalm_launcher nitrogen_thrower pistol revolver riffle rock rocket_launcher; do
        weapons="$weapons;weapon cw_$w.s Sullivan"
    done
    use_new_game_save "$d/ScrollLoad"
    run "$d/scroll.txt" --trace-game --deterministic --skip-intro-videos --input Source/Verify/Inputs/ScrollPanels.txt --quit-after-frames 1360 --saves "$d/ScrollLoad" --repair-items "$weapons"
    expect "items: scrolling ends at frame 1360" "$code" 4
    expect "items: scrolled lists"             "$(grep -E '^gorky17: scroll pan: ' "$d/scroll.txt" | sed 's/^gorky17: scroll pan: //' | paste -sd'|' -)" \
        "menu -1 rows, first row shown 1 (of 0-27), selected 2|menu -1 rows, first row shown 2 (of 0-27), selected 3|menu -21 rows, first row shown 23 (of 0-27), selected 24|menu +42 rows, first row shown 0 (of 0-27), selected 3|bag -2 rows, position 0 -> 2 (of 0-9)|bag -43 rows, position 2 -> 9 (of 0-9)|item list -1 rows, position 0 -> 3 (of 0-21)|item list +38 rows, position 3 -> 0 (of 0-21)"
}

group_direct3d() {
    local d="$out/direct3d"; rm -rf "$d"; mkdir -p "$d/Screens"
    # Phase 4b: the battle drawn through Direct3D on Metal (the default, --metal; render/renderer.rs) at a fixed
    # 2x (1280x960). The game calibrates its Z-buffer on the way (measure_zbuffer_depths, gives up
    # with "DirectX initialization failure" on a uniform read-back), loads the battle and draws
    # its characters through Direct3D. Pictures: the 640x480 copy in guest memory (trace hash,
    # read back at every flip with --trace-game) and the full-size frame saved at 1200.
    use_new_game_save "$d/BattleLoad"
    run "$d/direct3d.txt" --trace-game --deterministic --skip-intro-videos --metal --metal-scale 2 --input Source/Verify/Inputs/Battle.txt --quit-after-frames 1200 --save-screens "$d/Screens" --screens-every 1200 --saves "$d/BattleLoad"
    local R="$d/direct3d.txt"
    expect "direct3d: ends at frame 1200, nothing missing" "$code $(grep -c 'not implemented yet: ' "$R" | tr -d ' ')" "4 0"
    expect "direct3d: Metal at 2x"            "$(grep -oE '^gorky17: Direct3D on Metal: .*' "$R" | head -1)" "gorky17: Direct3D on Metal: 1280x960, perspective-correct textures, SMAA, MetalFX upscaling"
    expect "direct3d: Z-buffer calibrated"    "$(grep -c 'DirectX initialization failure' "$R" | tr -d ' ')" 0
    expect "direct3d: full-size frame (png)"  "$(file -b "$d/Screens/frame_001200_full.png" 2>/dev/null | grep -oE '^PNG image data, [0-9]+ x [0-9]+' || echo missing)" "PNG image data, 1280 x 960"
    same "direct3d: picture at 1200" "$(frames "$R" | grep -E '^  frame 1200:' | awk '{print $NF}')"
    expect "direct3d: every texture by MetalFX" "$(grep -c 'drawn without MetalFX' "$R" | tr -d ' ')" 0
    # F3 (comparison_shots.rs) at 1140, as Cole Sullivan walks: the frame shown, at 2160p in its
    # own aspect ratio (2880x2160 for a 640 frame, no black bars: BlackFrom.py's column 5 and 2875
    # not black from the top), and the same moment drawn again in the original's looks (original_look.rs): with
    # Direct3D (its 2D sharp, so four times the game's size at any resolution of the 3D), and by the game's Software Renderer, 640x480. Drawing it again leaves nothing behind: the full-size frame at
    # 1200 differs from the one above only where the toast ("screenshots saved") fades, its top 60
    # rows (DiffBmp.py's boxes: x0,y0-x1,y1).
    use_new_game_save "$d/BattleComparison"; mkdir -p "$d/ComparisonScreens"
    run "$d/comparison.txt" --trace-game --deterministic --skip-intro-videos --metal --metal-scale 2 --input Source/Verify/Inputs/BattleComparison.txt --quit-after-frames 1200 --save-screens "$d/ComparisonScreens" --screens-every 1200 --saves "$d/BattleComparison"
    expect "comparison shots: all saved" "$(ls "$d/BattleComparison/Screenshots" | sed -E 's/^[0-9_-]+_//' | paste -sd, -)" "hardware.png,improved.png,software.png"
    expect "comparison shots: sizes" "$(for f in "$d"/BattleComparison/Screenshots/*_{improved,hardware,software}.png; do file -b "$f" | grep -oE '[0-9]+ x [0-9]+' | head -1; done | paste -sd, -)" "2880 x 2160,2560 x 1920,640 x 480"
    # The panel in the hardware look: the game's own pixels as whole blocks, those the Software
    # Renderer draws, though the 3D is 1024x768 (enlarged with it, they were a blur).
    expect "comparison shots: the hardware look's panel sharp" "$(python3 -I Tools/Analysis/Scripts/WholeBlocks.py "$d"/BattleComparison/Screenshots/*_{hardware,software}.png 430 480 | awk '/RESULT/ { split($4, s, "="); print (s[2] > 0.99 ? "yes" : "no (" $4 ")") }')" "yes"
    expect "comparison shots: no bars" "$(python3 -I Tools/Analysis/Scripts/BlackFrom.py "$d"/BattleComparison/Screenshots/*_improved.png 5 2875 | awk '/RESULT/ { split($2, r, "="); split(r[2], v, ","); print (v[1] > 0 && v[2] > 0 ? "picture" : "bars") }')" "picture"
    expect "comparison shots: no trace but the toast" "$(python3 -I Tools/Analysis/Scripts/DiffBmp.py "$d/Screens/frame_001200_full.png" "$d/ComparisonScreens/frame_001200_full.png" /dev/null 0 2>&1 | grep -oE 'box [0-9]+,[0-9]+-[0-9]+,[0-9]+|RESULT' | awk -F'[,-]' '/RESULT/ { done = 1 } /box/ { if ($4 > 60) bad = 1 } END { print !done ? "not compared" : bad ? "elsewhere" : "only the toast" }')" "only the toast"
    # F2 and F3 in a wide frame without --save-screens (WideShots.txt; that option keeps the
    # panel layer for its own pictures), with the Mac's cursor (`--hardware-cursor`; the
    # window shows it over the frame): the port's pictures are the whole 854-wide frame filling
    # 3843x2160 (no bars: BlackFrom.py's column 5 and 3838 not black from the top), with the
    # interface (the panel's rows differ from those after Space hides it; the original's pictures
    # likewise) and the cursor (at the mouse, 600,150 in the frame: 2700,675 in the picture), and
    # the original's 640x480.
    use_new_game_save "$d/WideShots"
    run "$d/wide_shots.txt" --hardware-cursor --trace-cursor --deterministic --skip-intro-videos --metal --metal-scale 2 --widescreen-width 854 --load 1 --input Source/Verify/Inputs/WideShots.txt --quit-after-frames 300 --saves "$d/WideShots"
    local -a wide_shots=("$d"/WideShots/Screenshots/*.png)
    expect "wide shots: F2, F3, F2, F3 saved" "$(ls "$d/WideShots/Screenshots" | sed -E 's/^[0-9_-]+_//' | paste -sd, -)" "improved.png,hardware.png,improved.png,software.png,improved.png,hardware.png,improved.png,software.png"
    expect "wide shots: sizes" "$(for f in "${wide_shots[@]}"; do file -b "$f" | grep -oE '[0-9]+ x [0-9]+' | head -1; done | paste -sd, -)" "3843 x 2160,2560 x 1920,3843 x 2160,640 x 480,3843 x 2160,2560 x 1920,3843 x 2160,640 x 480"
    expect "wide shots: no bars" "$(for f in "${wide_shots[0]}" "${wide_shots[4]}"; do python3 -I Tools/Analysis/Scripts/BlackFrom.py "$f" 5 3838 | awk '/RESULT/ { split($2, r, "="); split(r[2], v, ","); print (v[1] > 0 && v[2] > 0 ? "picture" : "bars") }'; done | paste -sd, -)" "picture,picture"
    same_share() { python3 -I Tools/Analysis/Scripts/SameRegion.py "$1" "$2" "$3" "$4" "$5" "$6" | awk '/RESULT/ { split($4, s, "="); print (s[2] < 0.5 ? "differs" : "same") }'; }
    expect "wide shots: interface until Space" "$(same_share "${wide_shots[0]}" "${wide_shots[4]}" 0 1980 3843 180),$(same_share "${wide_shots[2]}" "${wide_shots[6]}" 0 1980 3843 180),$(same_share "${wide_shots[1]}" "${wide_shots[5]}" 0 1760 2560 160),$(same_share "${wide_shots[3]}" "${wide_shots[7]}" 0 440 640 40)" "differs,differs,differs,differs"
    expect "wide shots: cursor until Space" "$(same_share "${wide_shots[0]}" "${wide_shots[4]}" 2700 680 60 40)" "differs"
    expect "wide shots: the window's cursor after Space" "$(grep -oE '^gorky17: cursor (shown|hidden)' "$d/wide_shots.txt" | tail -1)" "gorky17: cursor shown"
    # The original hardware look's shadows, the game's own, in a wide frame's picture and a 640
    # one's (WideShadows.txt): under the characters in both. The rest that differs is their idle
    # animation (about 19,000 pixels darker; with the shadow tiles left at the wide frame's width, 112,000).
    local v
    for v in 640 854; do
        mkdir -p "$d/WideShadows$v"
        run "$d/wide_shadows_$v.txt" --deterministic --skip-videos --skip-dialogues --metal --metal-scale 2 --widescreen-width "$v" --level 01__port_trabant --input Source/Verify/Inputs/WideShadows.txt --quit-after-frames 905 --saves "$d/WideShadows$v" &
    done
    wait
    expect "wide frame: the hardware look's shadows in place" "$(python3 -I Tools/Analysis/Scripts/DiffBmp.py "$d"/WideShadows{854,640}/Screenshots/*_hardware.png /dev/null 24 2>&1 | awk '/RESULT/ { split($2, n, "="); print (n[2] < 50000 ? "yes" : "no (" $2 ")") }')" "yes"
    # The battle started in the original's look (`start-look`, BattleStartOriginal.txt):
    # its frame 1200 is flipped as with the Software Renderer (no full-size GPU
    # picture saved with it, as in the look switch below), with no switch made.
    use_new_game_save "$d/BattleStartOriginal"; mkdir -p "$d/StartOriginalScreens"
    run "$d/start_original.txt" --trace-game --deterministic --skip-intro-videos --metal --metal-scale 2 --start-look original --original-look software --load 1 --input Source/Verify/Inputs/BattleStartOriginal.txt --quit-after-frames 1200 --save-screens "$d/StartOriginalScreens" --screens-every 1200 --saves "$d/BattleStartOriginal"
    expect "start in the original's look: frames saved" "$(ls "$d/StartOriginalScreens" | paste -sd, -) $(grep -c 'the window switches' "$d/start_original.txt")" "frame_001200.png 0"
    # The same in the original hardware look (`_hardware`), its 3D at the resolution asked for.
    use_new_game_save "$d/BattleStartHardware"; mkdir -p "$d/StartHardwareScreens"
    run "$d/start_hardware.txt" --trace-game --deterministic --skip-intro-videos --metal --metal-scale 2 --start-look original --original-look hardware --hardware-look-resolution 1600x1200 --load 1 --input Source/Verify/Inputs/BattleStartOriginal.txt --quit-after-frames 1200 --save-screens "$d/StartHardwareScreens" --screens-every 1200 --saves "$d/BattleStartHardware"
    expect "start in the hardware look: frames saved" "$(ls "$d/StartHardwareScreens" | paste -sd, -) $(file -b "$d/StartHardwareScreens/frame_001200_hardware.png" | grep -oE '[0-9]+ x [0-9]+' | head -1) $(grep -oE '^gorky17: Direct3D on Metal: [0-9x]+, affine' "$d/start_hardware.txt" | awk '{ print $5 }' | head -1)" "frame_001200.png,frame_001200_hardware.png 2560 x 1920 1600x1200,"
    # F1 at 1140 and 1220 (BattleLookSwitch.txt), with each original look (--original-look): the
    # window fades to it (0.4 s; the fade itself is the window's, display.rs' unit test), shows it
    # alone by 1200 (frames flipped as with the Software Renderer: no full-size GPU picture saved
    # with them; the hardware look's own, `_hardware`), and the port's again by 1280, with its letters
    # drawn again in the smooth fonts (`_shown`, fonts.rs). F2 at 1130 and 1210 saves one picture
    # each, of the look shown: the port's frame at 2160p (2880x2160 for a 640 frame), then the
    # original's at 640x480 (software) or 2560x1920 (hardware). At 1240, in the fade back, the port's
    # frame under it is the same whichever original look is drawn beside it: the hardware one's
    # drawing took the shadows off the characters (map.rs, `forget_frame`).
    local look
    for look in software hardware; do
        local own="" size="640 x 480"
        if [ "$look" = hardware ]; then own="frame_001200_hardware.png,"; size="2560 x 1920"; fi
        use_new_game_save "$d/BattleLookSwitch_$look"; mkdir -p "$d/LookSwitchScreens_$look"
        run "$d/look_switch_$look.txt" --deterministic --skip-intro-videos --metal --metal-scale 2 --original-look "$look" --input Source/Verify/Inputs/BattleLookSwitch.txt --quit-after-frames 1290 --save-screens "$d/LookSwitchScreens_$look" --screens-from 1200 --screens-every 40 --saves "$d/BattleLookSwitch_$look"
        expect "look switch: $look and back" "$(grep -oE 'the window switches to the [a-z]+ look' "$d/look_switch_$look.txt" | awk '{ print $6 }' | paste -sd, -)" "$look,improved"
        expect "look switch: frames saved ($look)" "$(ls "$d/LookSwitchScreens_$look" | paste -sd, -)" "frame_001200.png,${own}frame_001240.png,frame_001240_full.png,frame_001240_shown.png,frame_001280.png,frame_001280_full.png,frame_001280_shown.png"
        expect "screenshot of the look shown: one each ($look)" "$(grep -c '^gorky17: screenshot saved' "$d/look_switch_$look.txt" | tr -d ' ') $(ls "$d/BattleLookSwitch_$look/Screenshots" | sed -E 's/^[0-9_-]+_//' | paste -sd, -)" "2 improved.png,$look.png"
        expect "screenshot of the look shown: sizes ($look)" "$(for f in "$d/BattleLookSwitch_$look"/Screenshots/*.png; do file -b "$f" | grep -oE '[0-9]+ x [0-9]+' | head -1; done | paste -sd, -)" "2880 x 2160,$size"
    done
    expect "look switch: the port's frame in the fade back" "$(cmp -s "$d/LookSwitchScreens_software/frame_001240_full.png" "$d/LookSwitchScreens_hardware/frame_001240_full.png" && echo same || echo differs)" same
    # F1 in the inventory and back (InventoryLookSwitch.txt): the original software look and its message
    # drawn with the Software Renderer on a screen that never sets the rasterizer's target, to the
    # end; back in the port's look the message shows 20 frames on (most of its place differs from
    # the frame before any F1), not painted over by the inventory's unlock.
    use_new_game_save "$d/InventoryLookSwitch"; mkdir -p "$d/InventoryLookScreens"
    run "$d/inventory_look_switch.txt" --deterministic --skip-intro-videos --metal --metal-scale 2 --load 1 --original-look software --input Source/Verify/Inputs/InventoryLookSwitch.txt --quit-after-frames 520 --save-screens "$d/InventoryLookScreens" --screens-from 280 --screens-every 40 --saves "$d/InventoryLookSwitch"
    expect "look switch in the inventory: to the end" "$code $(grep -oE "the window switches to the [a-z]+ look|fatal" "$d/inventory_look_switch.txt" | awk '{ print /fatal/ ? $0 : $6 }' | paste -sd, -)" "4 software,improved"
    expect "look switch in the inventory: message shown" "$(python3 -I Tools/Analysis/Scripts/SameRegion.py "$d/InventoryLookScreens/frame_000280_full.png" "$d/InventoryLookScreens/frame_000520_full.png" 34 13 408 40 2>&1 | awk '/RESULT/ { split($4, s, "="); print (s[2] < 0.8 ? "yes" : "no (" $4 ")") }')" "yes"
    use_new_game_save "$d/BattleLoad1"
    run "$d/direct3d_textures1.txt" --trace-game --deterministic --skip-intro-videos --metal --metal-scale 2 --texture-scale 1 --input Source/Verify/Inputs/Battle.txt --quit-after-frames 1200 --saves "$d/BattleLoad1"
    same "direct3d: --texture-scale 1" "$(frames "$d/direct3d_textures1.txt" | grep -E '^  frame 1200:' | awk '{print $NF}')"
    # The "Enemy Turn" text's font is an ARGB 4444 texture; MetalFX gives opaque alpha,
    # so upscaled it would show in black boxes: its alpha comes from the game's texture
    # (render/textures/upscale.rs). Its frame 1200 (BattleTurnText.txt).
    use_new_game_save "$d/BattleLoadTurn"
    run "$d/direct3d_turn.txt" --trace-game --deterministic --skip-intro-videos --metal --metal-scale 2 --input Source/Verify/Inputs/BattleTurnText.txt --quit-after-frames 1200 --saves "$d/BattleLoadTurn"
    same "direct3d: Enemy Turn text (alpha)" "$(frames "$d/direct3d_turn.txt" | grep -E '^  frame 1200:' | awk '{print $NF}')"
    # The 3D text's letters with sharp edges (text_edges.rs); --no-crisp-text
    # gives the game's magnified alpha, so the two differ.
    use_new_game_save "$d/BattleLoadTurnOriginal"
    run "$d/direct3d_turn_original.txt" --trace-game --deterministic --skip-intro-videos --metal --metal-scale 2 --no-crisp-text --input Source/Verify/Inputs/BattleTurnText.txt --quit-after-frames 1200 --saves "$d/BattleLoadTurnOriginal"
    same "direct3d: Enemy Turn text, --no-crisp-text" "$(frames "$d/direct3d_turn_original.txt" | grep -E '^  frame 1200:' | awk '{print $NF}')"
    expect "direct3d: sharp text edges change the text" "$([ "$(frames "$d/direct3d_turn.txt" | grep -E '^  frame 1200:' | awk '{print $NF}')" != "$(frames "$d/direct3d_turn_original.txt" | grep -E '^  frame 1200:' | awk '{print $NF}')" ] && echo changed || echo same)" changed
    # The same at 3.2x (2048x1536): a game pixel covers 3 or 4 twin pixels each way (a window
    # between whole multiples).
    use_new_game_save "$d/BattleLoad32"
    run "$d/direct3d_32.txt" --trace-game --deterministic --skip-intro-videos --metal --metal-scale 3.2 --input Source/Verify/Inputs/Battle.txt --quit-after-frames 1200 --saves "$d/BattleLoad32"
    R="$d/direct3d_32.txt"
    expect "direct3d 3.2x: ends, size, calibrated" "$code $(grep -oE '^gorky17: Direct3D on Metal: [0-9]+x[0-9]+' "$R" | head -1 | awk '{print $NF}') $(grep -c 'DirectX initialization failure' "$R" | tr -d ' ')" "4 2048x1536 0"
    same "direct3d 3.2x: picture at 1200" "$(frames "$R" | grep -E '^  frame 1200:' | awk '{print $NF}')"
}

group_native() {
    local d="$out/native"; mkdir -p "$d"
    # Generated pixel converters against the game's generator (Source/Native/src/generated_code.c):
    # the generator and its template writers, translated by the recompiler from the original exe.
    local T="$d/GeneratedCode"
    mkdir -p "$T"
    Tools/Recompiler/target/release/recompiler translate "$game/gorky17.exe" Tools/Analysis/Data/Functions.json Tools/Analysis/Data/Exceptions.json "$T/ref.c" \
        0x43fae0 0x43fd60 0x43fe40 0x43ff40 0x4400b0 0x4400f0 0x4401b0 0x43ffb0 0x43fdf0 > "$T/translate.txt" 2>&1
    local CCT="clang -std=c11 -O2 -Wall -Wextra -Werror -ISource/Native/include"
    $CCT Source/Native/tests/test_generated_code.c Source/Native/src/generated_code.c "$T/ref.c" -o "$T/test"
    set +e; "$T/test" > "$T/test.txt" 2>&1; code=$?; set -e
    expect "generated code: all checks"        "$code $(grep -c '^  ok ' "$T/test.txt" | tr -d ' ') $(grep -c FAIL "$T/test.txt" | tr -d ' ')" "0 9 0"
    expect "generated code: random formats"    "$(grep 'random formats' "$T/test.txt" | sed -E 's/ +/ /g; s/^ //')" "ok random formats: C equals the reference 2000 converters, all pixels equal"
    # A deliberate mistake (the shift directions swapped) must be caught.
    sed 's/eax << ch->shifts\[s\] : eax >> -ch->shifts\[s\]/eax >> ch->shifts[s] : eax << -ch->shifts[s]/' Source/Native/src/generated_code.c > "$T/mutated.c"
    expect "generated code: mutation made"     "$(cmp -s Source/Native/src/generated_code.c "$T/mutated.c" && echo same || echo changed)" changed
    $CCT Source/Native/tests/test_generated_code.c "$T/mutated.c" "$T/ref.c" -o "$T/test_mutated"
    set +e; "$T/test_mutated" > "$T/test_mutated.txt" 2>&1; code=$?; set -e
    expect "generated code: mutation caught"   "$code $(grep -c 'FAIL random formats' "$T/test_mutated.txt" | tr -d ' ')" "1 1"

    # Guest null pointers crash (R0, Source/Native/src/memory_guard.c).
    local G="$d/test_memory_guard"
    clang -std=c11 -O2 -Wall -Wextra -Werror -ISource/Native/include \
        Source/Native/tests/test_memory_guard.c Source/Native/src/memory_guard.c -o "$G"
    guard() {  # one access per run: "<exit code>|<output>"
        local o c
        set +e; o="$("$G" "$1" 2>&1)"; c=$?; set -e
        echo "$c|$o"
    }
    expect "null read stops"                   "$(guard null_read | sed -E 's/native pc 0x[0-9a-f]+/native pc …/')" \
        '2|gorky17: fatal: guest read at guest address 0x00000010 (null pointer) in null_read+0xc (native pc …)'
    expect "write to the last guarded byte stops" "$(guard guard_write | grep -oE '^2\|.*guest write at guest address 0x0000ffff \(null pointer\) in guard_write\+')" \
        '2|gorky17: fatal: guest write at guest address 0x0000ffff (null pointer) in guard_write+'
    expect "first address past the guard works" "$(guard first_free)" '0|ok 0'
    expect "crash outside guest memory is the system's (SIGSEGV)" "$(guard host_crash | cut -d'|' -f1)" 139
    expect "crash outside guest memory is named first" "$(guard host_crash | grep -oE 'gorky17: crash: Segmentation fault: 11 at native address 0x0 in host_crash\+')" \
        "gorky17: crash: Segmentation fault: 11 at native address 0x0 in host_crash+"
}

group_launcher() {
    local d="$out/launcher"; rm -rf "$d"; mkdir -p "$d"
    # The launcher's own tests (the folders' checks, replays, saves, the window's full screen). It
    # shares only the settings and the saves' archives with the game, whose tests are in `smoke`.
    set +e
    cargo test --release --offline --quiet --manifest-path Source/Launcher/Cargo.toml > "$d/launcher_tests.txt" 2>&1
    set -e
    expect "launcher tests passed"             "$(grep -oE 'test result: ok\. [0-9]+ passed; 0 failed' "$d/launcher_tests.txt" | head -1 | grep -oE '[0-9]+ passed')" "29 passed"
}

group_recompiler() {
    local d="$out/recompiler" build=(); mkdir -p "$d"
    # The recompiler's own test script, its checks counted here. Under `all` it checks the fresh
    # build of the `build` group instead of making the same one again.
    [ -z "${FRESH_BUILD:-}" ] || build=(--build "$FRESH_BUILD")
    Tools/Recompiler/TestRecompiler.sh ${build[@]+"${build[@]}"} "$d" > "$d/output.txt" 2>&1 || true
    cat "$d/output.txt"
    expect_count=$((expect_count + $(grep -cE '^  (ok|DIFF) ' "$d/output.txt" || true)))
    expect_fails=$((expect_fails + $(grep -cE '^  DIFF ' "$d/output.txt" || true)))
    expect_skipped=$((expect_skipped + $(skipped_checks "$d/output.txt")))
    expect "recompiler: its tests finished" "$(grep -cE '^TestRecompiler: ' "$d/output.txt" || true)" 1
}
# The checks a log says were skipped (Expect.sh, skip).
skipped_checks() { grep -E '^  skip ' "$1" | grep -oE ' [0-9]+ checks: ' | awk '{ n += $1 } END { print n + 0 }' || true; }

# Builds Build/Game (Build.sh), unless a group is only `build`/`native`/`recompiler`/`launcher` or `all` built it.
build_program() {
    [ $no_build = yes ] && return 0
    echo "== Build the game (Build.sh, Build/)"
    Source/Build.sh > "$out/build_game.txt" 2>&1 || { echo "TestRuntime: Build.sh failed (log: $out/build_game.txt)" >&2; tail -5 "$out/build_game.txt" >&2; exit 1; }
}

# The groups `merge` adds for the branch's changes since it left main (uncommitted ones too).
groups_for_changes() {
    local base changed
    base="$(git merge-base main HEAD)"
    changed="$(git diff --name-only "$base"; git ls-files --others --exclude-standard)"
    # What the fresh build and the recompiler's tests check: the recompiler and its inputs (the
    # bridge's `hook =` declarations among them), the hand-written C, the build and FFmpeg's bindings.
    if grep -qE '^(Tools/Recompiler/|Tools/Bindings/|Tools/Analysis/Data/|Source/Native/|Source/Build\.sh$|Source/Bridge/(macros/|build\.rs$|declared_hooks\.rs$)|Source/Runtime/build\.rs$|Source/Runtime/Cargo\.|Source/Runtime/src/platform/mac/ffmpeg)' <<< "$changed" ||
        grep -qE '^[-+]#\[game_function.*hook = (entry|replace)' <<< "$(git diff "$base" -- Source/Bridge/src)"; then
        echo build recompiler
    fi
    if grep -q '^Source/Native/' <<< "$changed"; then echo native; fi
    if grep -qE '^Source/(Launcher/|Settings/|SaveFile/|Version\.txt$)' <<< "$changed"; then echo launcher; fi
}

selected=
case " ${groups[*]} " in
    *" all "*) selected=" smoke $ALL_GROUPS "; suite=all ;;
    *" merge "*)
        added="$(groups_for_changes)"
        selected=" smoke ${groups[*]} $(echo $added) "; suite=merge
        echo "== The branch's tests: smoke, named: $(echo "${groups[*]}" | sed -E 's/(^| )merge( |$)/ /; s/^ *$/none/'), for the changes: ${added:-none}" | tr '\n' ' '; echo ;;
esac
is_selected() { case "$selected" in *" $1 "*) return 0 ;; *) return 1 ;; esac; }

if [ -n "$selected" ]; then
    # On battery, `all` and all it starts (the builds too) run as background work, which macOS keeps
    # on the efficiency cores; `merge` is short and waited for, so it stays on the normal ones.
    # TEST_JOBS stays: there, fewer at a time only take longer, for the same energy
    # (Runtime/Testing.md, "Tests and repros").
    if [ $suite = all ] && pmset -g ps | grep -q "'Battery Power'"; then
        echo "== On battery: efficiency cores only (slower, saves energy)"
        taskpolicy -b -p $$
    fi
    build_program
    # Without the `save` group, the groups share the kept new game save: made here if missing, so that
    # two groups never make it at once.
    is_selected save || { mkdir -p "$out/kept_save"; use_new_game_save "$out/kept_save/Copy"; }
    # Every group in a process of its own, TEST_JOBS at a time (default 4: more only heats a
    # laptop, as each game keeps a core busy), in this order: `save` and `build`, which others wait
    # for, then the longest first, so that no long one is left running alone at the end. The
    # groups that start from the new game save wait for `save` and use its fresh save; `recompiler` waits
    # for `build` where it needs the built game (each only if the other runs too). Then the outputs in
    # order and one total.
    export self="$root/Source/Verify/TestRuntime.sh" out baseline selected game
    rm -f "$out/save.done" "$out/build/Build.done"
    for g in smoke $ALL_GROUPS; do rm -f "$out/$g.log"; done
    # shellcheck disable=SC2016
    for g in save build recompiler replay direct3d decoy hotel smoke levelup rocket items stun aim bomb cards newgame start cursor battle golden native launcher; do
        if is_selected "$g"; then echo "$g"; fi
    done |
        xargs -P "${TEST_JOBS:-4}" -I{} bash -c '
            case "$1" in
                battle|cursor|aim|decoy|bomb|cards|stun|items|direct3d|rocket|replay|levelup)
                    case "$selected" in *" save "*)
                        until [ -e "$out/save.done" ]; do sleep 0.2; done
                        export NEW_GAME_SAVE="$PWD/$out/save/NewGameSaves" ;;
                    esac ;;
                recompiler) case "$selected" in *" build "*) export FRESH_BUILD="$out/build/Build" ;; esac ;;
            esac
            "$self" "$1" --no-build --out "$out" --game-folder "$game" ${baseline:+--baseline "$baseline"} > "$out/$1.log" 2>&1
            # Also when the group failed: whoever waits then reports what is missing.
            case "$1" in save) touch "$out/save.done" ;; build) mkdir -p "$out/build"; touch "$out/build/Build.done" ;; esac
        ' _ {} || true
    for g in smoke $ALL_GROUPS; do
        is_selected "$g" || continue
        cat "$out/$g.log"
        expect_count=$((expect_count + $(grep -cE '^  (ok|DIFF) ' "$out/$g.log" || true)))
        expect_fails=$((expect_fails + $(grep -cE '^  DIFF ' "$out/$g.log" || true)))
        expect_skipped=$((expect_skipped + $(skipped_checks "$out/$g.log")))
        # A group that stopped part-way (a script error) has no summary line: one more difference.
        grep -qE "^TestRuntime \($g\): " "$out/$g.log" || expect "group $g finished" "no (log: $out/$g.log)" yes
    done
    expect_summary "TestRuntime ($suite)"
    exit 0
fi

case " ${groups[*]} " in *" build "*|*" native "*|*" recompiler "*|*" launcher "*) [ ${#groups[@]} -gt 1 ] && build_program ;; *) build_program ;; esac
for g in "${groups[@]}"; do
    echo "== $g"
    group=$g; rm -f "$out/values/$g.txt"
    "group_$g"
done
expect_summary "TestRuntime (${groups[*]})"

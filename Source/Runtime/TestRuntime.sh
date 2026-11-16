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
"$P" --background --trace --stop-at-winmain --saves "$out/Saves" Game/gorky17.exe > "$out/to_winmain.txt" 2>&1
code=$?
set -e
L="$out/to_winmain.txt"
expect "exit code at WinMain"              "$code" 0
expect "entered WinMain"                   "$(grep -c '^gorky17: entered WinMain (0x004012a0)$' $L | tr -d ' ')" 1
expect "FFmpeg loaded, compatible with bindings" "$(grep '^gorky17: video: ' $L | sed 's/^gorky17: video: //')" \
    "FFmpeg (LGPL version 2.1 or later): libavformat 63.1.102, libavcodec 63.1.102, libavutil 61.1.102, libswscale 10.1.102, libswresample 7.1.102; bindings from FFmpeg 9.0.2"
expect "program finds FFmpeg next to itself" "$(otool -l "$P" | grep -A2 LC_RPATH | grep -c ' path @executable_path/FFmpeg/lib ' | tr -d ' ')" 1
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
# The C runtime's startup uses the heap (heap.rs): 17 HeapAlloc, 150 HeapReAlloc (its exit-function
# table growing), 1 HeapFree; plus the runtime's own two strings (command line, environment).
expect "heap at WinMain"                   "$(grep '^gorky17: heap at WinMain' $L | sed 's/^gorky17: heap at WinMain: //')" "18 blocks in use, 189540 bytes, 0 warnings"
expect "HeapReAlloc calls before WinMain"  "$(grep -c '^call KERNEL32.DLL!HeapReAlloc ' $L | tr -d ' ')" 150
# The small-block manager reserves its 1 MB region and commits the first 32 KB group of it
# (virtual_memory.rs): both calls return the region's base.
expect "VirtualAlloc before WinMain"       "$(grep '^call KERNEL32.DLL!VirtualAlloc ' $L | sed 's/.*-> //' | paste -sd, -)" "0x40000000,0x40000000"

echo "== Unit tests of the runtime (cargo test: free ranges, heap, virtual memory, registry, files, clock, dialog, ddraw, ffmpeg, display)"
set +e
GORKY_OBJECTS="$(cd "$out/Build/Objects" && pwd)" cargo test --release --offline --quiet --manifest-path Source/Runtime/Cargo.toml > "$out/unit_tests.txt" 2>&1
set -e
expect "unit tests passed"                 "$(grep -oE 'test result: ok\. [0-9]+ passed; 0 failed' "$out/unit_tests.txt" | grep -oE '[0-9]+ passed')" "56 passed"

echo "== The committed FFmpeg bindings are what Tools/Bindings makes from this FFmpeg"
cargo run --offline --release --quiet --manifest-path Tools/Bindings/Cargo.toml -- ffmpeg "$out/Build" "$(cd "$out" && pwd)/ffmpeg_bindings.rs" > "$out/bindings.txt" 2>&1 || true
expect "FFmpeg bindings up to date"        "$(cmp -s "$out/ffmpeg_bindings.rs" Source/Runtime/src/ffmpeg_bindings.rs && echo same || echo differ)" same

echo "== The deterministic clock (clock.rs): the same times in every run"
times() { grep -E '^  (QueryPerformanceCounter|GetSystemTimeAsFileTime) -> ' "$1" | paste -sd, -; }
for n in 1 2; do
    "$P" --background --trace --stop-at-winmain --deterministic --saves "$out/Saves" Game/gorky17.exe > "$out/deterministic_$n.txt" 2>&1 || true
done
"$P" --background --trace --stop-at-winmain --saves "$out/Saves" Game/gorky17.exe > "$out/to_winmain_again.txt" 2>&1 || true
# Before WinMain the C runtime reads the system time once (its clock() start) and a static
# initializer the counter once: 2000-01-01 00:00:00 as a FILETIME, then 1 ms later (STEP).
expect "virtual times before WinMain"      "$(times "$out/deterministic_1.txt")" "  GetSystemTimeAsFileTime -> 125911584000000000,  QueryPerformanceCounter -> 1000"
expect "two deterministic runs: same log"  "$(cmp -s "$out/deterministic_1.txt" "$out/deterministic_2.txt" && echo same || echo differ)" same
expect "two real runs: different times"    "$([ "$(times "$L")" != "$(times "$out/to_winmain_again.txt")" ] && echo differ || echo same)" differ

echo "== Run on: the window (R1), the device list and the driver dialog (R2), then where the stand-ins end"
# The game thread runs the game, winit's event loop the main thread (window.rs). Every run here
# uses --background: the window is made but never shown or focused, there is no sound, and the
# game runs as if active, so the tests never take the screen from the user. This real-time run
# checks the start (it plays the start-up videos until --quit-after ends it); how far the game
# gets is checked in deterministic mode below.
set +e
"$P" --background --trace --quit-after 60 --saves "$out/Saves" Game/gorky17.exe > "$out/run.txt" 2>&1
code=$?
set -e
R=$out/run.txt
# 2: stopped at a function without a stand-in (window active); 4: paused, ended by --quit-after.
expect "real time: ends with a clear message" "$( [ "$code" = 2 ] || [ "$code" = 4 ] && echo yes || echo "no ($code)")" yes
expect "window opened"                     "$(grep '^gorky17: window ' $R)" 'gorky17: window "Gorky17": 640x480'
# Metal set up in the window without complaint (display.rs prints "gorky17: Metal: ..." if not).
expect "Metal display set up"              "$(grep -c '^gorky17: Metal: ' $R | tr -d ' ')" 0
# Messages Windows sends to the window procedure (0x403da0) while creating and showing it:
# WM_CREATE (1), WM_SHOWWINDOW (0x18), WM_SIZE (5) with 640x480.
messages() { grep -oE '^  -> window procedure 0x403da0\(message 0x[0-9a-f]+, 0x[0-9a-f]+' "$1" | sed -E 's/.*message (0x[0-9a-f]+), (0x[0-9a-f]+)/\1 \2/' | paste -sd, -; }
# (Then focus messages, which depend on whether the Mac window gets the focus: checked below
# in deterministic mode, where they don't.)
expect "messages sent to the window procedure" "$(messages $R | cut -d, -f1-3)" "0x1 0x0,0x18 0x1,0x5 0x0"
expect "DirectDraw found (DDRAW.DLL loaded)" "$(grep -c '^call KERNEL32.DLL!GetModuleHandleA from 0x43821e -> 0x70' $R | tr -d ' ')" 1
# From here on: deterministic runs (the window is activated when shown, the clock is virtual).
# The golden run: the game's start, then the main menu used with scripted input
# (Source/Runtime/GoldenRun.txt, input.rs); --quit-after-frames ends each run at frame 500.
set +e
"$P" --background --trace --deterministic --input Source/Runtime/GoldenRun.txt --quit-after-frames 700 --save-sound "$out/golden_1.wav" --saves "$out/Saves" Game/gorky17.exe > "$out/deterministic_run_1.txt" 2>&1
code=$?
"$P" --background --trace --deterministic --input Source/Runtime/GoldenRun.txt --quit-after-frames 700 --save-sound "$out/golden_2.wav" --saves "$out/Saves" Game/gorky17.exe > "$out/deterministic_run_2.txt" 2>&1
set -e
R=$out/deterministic_run_1.txt
expect "deterministic: ends at frame 700"  "$code $(grep -c '^gorky17: quitting after 700 frames (--quit-after-frames)$' $R | tr -d ' ')" "4 1"
# DirectDraw (ddraw.rs): one driver, one Direct3D device ("RGB Emulation"), one mode; every
# method call is a "call DDRAW.DLL!Interface::Method" line.
expect "DirectDraw functions and methods used" "$(grep -oE '^call DDRAW\.DLL![A-Za-z0-9:]+' $R | sed 's/^call DDRAW.DLL!//' | sort -u | paste -sd, -)" \
    "DirectDrawCreate,DirectDrawEnumerateA,IDirect3D3::CreateDevice,IDirect3D3::CreateViewport,IDirect3D3::EnumDevices,IDirect3D3::EnumZBufferFormats,IDirect3D3::FindDevice,IDirect3D3::Release,IDirect3DDevice3::AddViewport,IDirect3DDevice3::EnumTextureFormats,IDirect3DDevice3::GetCaps,IDirect3DDevice3::GetRenderTarget,IDirect3DDevice3::SetCurrentViewport,IDirect3DDevice3::SetRenderState,IDirect3DViewport3::Clear2,IDirect3DViewport3::SetViewport2,IDirectDraw4::CreateSurface,IDirectDraw4::EnumDisplayModes,IDirectDraw4::GetCaps,IDirectDraw4::GetDisplayMode,IDirectDraw4::QueryInterface,IDirectDraw4::Release,IDirectDraw4::SetCooperativeLevel,IDirectDraw4::SetDisplayMode,IDirectDraw4::TestCooperativeLevel,IDirectDraw::GetDisplayMode,IDirectDraw::QueryInterface,IDirectDraw::Release,IDirectDrawSurface4::AddAttachedSurface,IDirectDrawSurface4::AddRef,IDirectDrawSurface4::Flip,IDirectDrawSurface4::GetAttachedSurface,IDirectDrawSurface4::GetSurfaceDesc,IDirectDrawSurface4::Lock,IDirectDrawSurface4::QueryInterface,IDirectDrawSurface4::Release,IDirectDrawSurface4::Unlock,IDirectDrawSurface::Lock,IDirectDrawSurface::Release,IDirectDrawSurface::Unlock"
# Callbacks: driver, device, mode (enumeration), the renderer's Z-buffer format (0x437a20),
# then texture formats (texture_format_callback 0x407a40) once per offered format (3).
expect "callbacks (enumeration, Z-buffer, texture formats)" "$(grep -oE '^  -> callback 0x[0-9a-f]+' $R | sed 's/.* //' | paste -sd, -)" "0x438780,0x438400,0x438650,0x437a20,0x407a40,0x407a40,0x407a40"
# The driver dialog (dialog.rs): the game lists one entry, the runtime chooses it, OK.
expect "dialog: the game's list"           "$(grep -oE '^  list 1000: item .*' $R | paste -sd, -)" '  list 1000: item "Software Renderer"'
expect "dialog: chosen automatically"      "$(grep '^gorky17: dialog ' $R)" 'gorky17: dialog 0x65: chose "Software Renderer" (item 0 of 1)'
expect "dialog: result OK"                 "$(grep -c '^call USER32.DLL!DialogBoxParamA from 0x401612 -> 0x1$' $R | tr -d ' ')" 1
# The game saves the choice as rmode (0x84 bytes): name, width, height, bits, hardware,
# can draw in a window; full screen (+0x70), hardware zoom off (+0x71).
rmode() { python3 -I -c 'import re,struct,sys
t=open(sys.argv[1]).read(); m=re.search(r"\"rmode\"=hex:([0-9a-f,\\\s]+)", t)
b=bytes(int(x, 16) for x in re.findall(r"[0-9a-f]{2}", m.group(1)))
print(len(b), b[:0x54].split(b"\0")[0].decode(), *struct.unpack_from("<5I", b, 0x54), b[0x70], b[0x71])' "$1"; }
expect "rmode saved by the game"           "$(rmode "$out/Saves/Registry.reg")" "132 Software Renderer 640 480 16 0 1 1 0"
# Miles Sound System (miles.rs, R4): starts (no device in deterministic runs: silent, but
# recorded with --save-sound), and the menu plays its music and an effect.
expect "sound: Miles started"              "$(grep '^gorky17: sound: Miles started' $R)" "gorky17: sound: Miles started (44100 Hz, 16 bits, 2 channels asked); no output device (deterministic or background run, or none found): silent"
expect "sound: Miles functions called"     "$(grep -oE '^call MSS32\.DLL![A-Za-z0-9_@]+' $R | sed 's/^call MSS32.DLL!//' | sort -u | paste -sd, -)" "_AIL_quick_halt@4,_AIL_quick_load_mem@8,_AIL_quick_play@8,_AIL_quick_set_volume@12,_AIL_quick_shutdown@0,_AIL_quick_startup@20,_AIL_quick_status@4,_AIL_quick_unload@4"
expect "sound: sounds loaded, played"      "$(grep -E '^  sound 0x[0-9a-f]+: ' $R | sed -E 's/^  sound 0x[0-9a-f]+: //' | paste -sd';' -)|$(grep -cE '^  sound 0x[0-9a-f]+ plays ' $R | tr -d ' ')" "MP3, 4845400 bytes, 302.84 s;WAV, 22050 Hz, 1 channel(s), 16 bits, 8268 bytes, 0.19 s;WAV, 22050 Hz, 1 channel(s), 16 bits, 14156 bytes, 0.32 s;WAV, 22050 Hz, 1 channel(s), 16 bits, 14156 bytes, 0.32 s;WAV, 22050 Hz, 1 channel(s), 16 bits, 14156 bytes, 0.32 s;WAV, 22050 Hz, 1 channel(s), 16 bits, 8268 bytes, 0.19 s;WAV, 22050 Hz, 1 channel(s), 16 bits, 14156 bytes, 0.32 s|7"
expect "sound: two runs, the same sound"   "$(cmp -s "$out/golden_1.wav" "$out/golden_2.wav" && echo same || echo differ),$(grep '^gorky17: sound saved: ' $R | sed 's/.*(//')" "same,75.1 s)"
# Next: COM, for DirectShow (the game's videos).
# COM starts (ole32.rs). The game applies the chosen device: full screen (style WS_POPUP, the
# screen's size: the 640x480 it already has), then its renderer's DirectDraw setup.
expect "COM started"                       "$(grep -c '^call OLE32.DLL!CoInitialize from 0x40fbb1 -> 0x0$' $R | tr -d ' ')" 1
expect "full screen: style, size"          "$(grep -c '^call USER32.DLL!SetWindowLongA from 0x4058df -> 0x80000000$' $R | tr -d ' '),$(grep -c '^call USER32.DLL!SetWindowPos from 0x405900 -> 0x1$' $R | tr -d ' ')" "1,1"
# The renderer's setup (renderer_setup, f_004377b0; ddraw.rs) takes the full-screen branch:
# exclusive full-screen level 0x813, the one display mode, a primary surface with a back buffer
# (front 0x2238, back 0x201c: flip chain, 3D device), a 16-bit Z-buffer in system memory
# (0x20800), the Direct3D device and a 640x480 viewport. Every setup call succeeds.
expect "renderer: cooperative level, mode, viewport" "$(grep -E '^  (cooperative level|display mode|viewport) ' $R | sed -E 's/^  //; s/ for window 0x[0-9a-f]+//' | paste -sd, -)" "cooperative level 0x813,display mode 640x480x16,viewport 0,0 640x480"
expect "renderer: surfaces"                "$(grep -E '^  surface 0x[0-9a-f]+: ' $R | sed -E 's/^  surface 0x[0-9a-f]+: //; s/, pixels at 0x[0-9a-f]+//' | paste -sd';' -)" "640x480, 16 bits, caps 0x2238;640x480, 16 bits, caps 0x201c;640x480, 16 bits, caps 0x20800;640x320, 16 bits, caps 0x840;480x256, 16 bits, caps 0x840;640x180, 16 bits, caps 0x840"
# (DirectDraw calls that return a result code: AddRef returns a count, SetRect TRUE.)
expect "renderer: every setup call succeeds" "$(sed -n '/from 0x437845/,/from 0x437f2d/p' $R | grep -E '^call DDRAW' | grep -v '::AddRef ' | grep -vc ' -> 0x0$' | tr -d ' ')" 0
# The first frames: clear_screen (0x408710) through Direct3D's Clear2 and renderer_present
# (0x437f50) through Flip. The mouse isn't connected yet (one warning). Then the start-up
# videos (amstream.rs on FFmpeg): logo1.asf, monolith.asf and presents.asf aren't in the GOG
# release (the game skips them); topware.asf, logo.asf and intro.asf play to their end. The
# game draws each video picture straight onto the screen (the primary surface): 21126 screen
# pictures, 900 different; the pictures at screens 2000 (topware) and 16000 (intro) are fixed
# by their hashes. After the start-up comes the main menu (below).
expect "videos: played"                    "$(grep -E '^gorky17: video "' $R | sed 's/^gorky17: video //' | paste -sd';' -)" '"c:\gorky17\avi\topware.asf": 640x320, 13.1 s, sound 12.4 s from 0.200 s;"c:\gorky17\avi\logo.asf": 480x256, 6.7 s, sound 6.6 s from 0.000 s;"c:\gorky17\avi\intro.asf": 640x180, 43.6 s, sound 43.2 s from 0.000 s'
expect "videos: missing ones skipped"      "$(grep -E '^  CreateFileA\(".*\.asf"\) -> not found' $R | grep -oE '[a-z0-9]+\.asf' | paste -sd, -)" "logo1.asf,monolith.asf,presents.asf"
expect "videos: DirectShow calls"          "$(grep -oE '^call AMSTREAM\.DLL![A-Za-z0-9:]+' $R | sort -u | sed 's/^call AMSTREAM.DLL!//' | paste -sd, -)" \
    "IAMMultiMediaStream::AddMediaStream,IAMMultiMediaStream::AddRef,IAMMultiMediaStream::GetDuration,IAMMultiMediaStream::GetMediaStream,IAMMultiMediaStream::GetTime,IAMMultiMediaStream::Initialize,IAMMultiMediaStream::OpenFile,IAMMultiMediaStream::Release,IAMMultiMediaStream::SetState,IDirectDrawMediaStream::CreateSample,IDirectDrawMediaStream::QueryInterface,IDirectDrawMediaStream::Release,IDirectDrawStreamSample::GetSurface,IDirectDrawStreamSample::Release,IDirectDrawStreamSample::Update"
expect "videos: all three released"        "$(grep -c 'multimedia stream .* released, its video closed' $R | tr -d ' ')" 3
expect "videos: screen pictures, different" "$(grep -c '^  screen [0-9]*:' $R | tr -d ' '),$(grep -oE '^  screen [0-9]+: picture [0-9a-f]+' $R | awk '{print $NF}' | sort -u | wc -l | tr -d ' ')" "21126,900"
expect "videos: pictures at screens 2000, 16000" "$(grep -E '^  screen (2000|16000):' $R | awk '{print $NF}' | paste -sd, -)" "9b94c474e3b5056f,455f572253dc976c"
# Every Lock is matched by an Unlock (the run ends between frames). Each menu frame locks the
# render target (lock_render_target, the Software Renderer draws into it).
expect "frame: surfaces locked, unlocked"  "$(grep -cE '^call DDRAW.DLL!IDirectDrawSurface4?::Lock .* -> 0x0$' $R | tr -d ' '),$(grep -cE '^call DDRAW.DLL!IDirectDrawSurface4?::Unlock .* -> 0x0$' $R | tr -d ' ')" "47006,47006"
expect "no missing Windows function"       "$(grep -c 'not implemented yet: ' $R | tr -d ' ')" 0
# The game's message loop (0x403d00) runs: in deterministic mode the window is activated once
# when shown, and the loop dispatches WM_ACTIVATEAPP and WM_ACTIVATE (both "active").
expect "message loop: activation dispatched" "$(messages "$out/deterministic_run_1.txt" | cut -d, -f4-5)" "0x1c 0x1,0x6 0x1"
# Frames shown with Flip, in deterministic mode: first 21, all black (the same picture hash:
# 640x480 pixels of 0): before, between and after the videos, which draw onto the screen
# directly.
frames() { grep -oE '^  frame [0-9]+: flags 0x[0-9a-f]+, picture [0-9a-f]+' "$1"; }
expect "flipped frames: the first, black"  "$(frames $R | awk '{print $NF}' | uniq -c | head -1 | sed 's/^ *//')" "21 4f2d9f141eeda325"
# Then the main menu (draw_screen 0x405e10, screen 3: draw_main_menu 0x416330), drawn by the
# game's own Software Renderer into the locked back buffer, from frame 22 on; the lens flare
# moves. Until the first input (frame 100) the pictures are fixed by their hashes at frames 22
# and 99.
expect "main menu: frames, different pictures" "$(frames $R | sed -n '22,$p' | wc -l | tr -d ' '),$(frames $R | sed -n '22,$p' | awk '{print $NF}' | sort -u | wc -l | tr -d ' ')" "679,316"
expect "main menu: pictures at frames 22, 99" "$(frames $R | grep -E '^  frame (22|99):' | awk '{print $NF}' | paste -sd, -)" "adca9916ffa15ce8,2f8ec0829a7ae818"
# Direct3D calls the Software Renderer still makes (set_texture_wrap 0x40a400 and set_specular
# 0x40a470, not guarded by the Software Renderer flag): per menu frame, TEXTUREADDRESSU/V (44, 45)
# clamp (3) then wrap (1) and SPECULARENABLE (29) off, kept by ddraw.rs.
expect "main menu: render states set"      "$(grep '^  render state ' $R | sort | uniq -c | sed 's/^ *//; s/  render state //' | paste -sd, -)" "1358 29 = 0x0,1358 44 = 0x1,1358 44 = 0x3,1358 45 = 0x1,1358 45 = 0x3"
# Flip waits for the screen's next refresh (60 a second, clock.rs; DDFLIP_WAIT), as on Windows:
# the menu draws one frame per refresh, so frame 22 is at refresh 3812 and frame 700 at 4490,
# with none skipped in between.
expect "refresh: one per menu frame"       "$(grep -oE '^  frame (22|700): .*refresh [0-9]+$' $R | awk '{print $NF}' | paste -sd, -),$(grep -oE '^  frame [0-9]+: .*refresh [0-9]+$' $R | awk '{print $NF}' | awk 'NR>=22{if(p && $1!=p+1)n++; p=$1} END{print n+0}')" "3827,4505,0"
# The span code the Software Renderer copies and calls (copied_code.c): traced once per address.
expect "main menu: copied span code used"  "$(grep -c '^call copied code 0x63da20 (hand-written C; first call, later ones not traced)$' $R | tr -d ' ')" 1
# The golden run's input (GoldenRun.txt; input.rs): onto "options", click (the options menu),
# Escape (back), click (the options menu again), onto "back", click (back). As Windows posts it:
# WM_MOUSEMOVE 0x200, WM_LBUTTONDOWN/UP 0x201/0x202, WM_KEYDOWN/UP 0x100/0x101 with Escape's
# scan code 1; TranslateMessage adds Escape's character (WM_CHAR 0x102, 0x1b). All reach the
# window procedure (0x403da0), which hands them to the game's input queue (f_00404110).
expect "input: messages posted"            "$(grep '^  input: message' $R | awk '{print $3}' | tr -d , | paste -sd, -)" "0x200,0x201,0x202,0x100,0x101,0x201,0x202,0x200,0x201,0x202"
expect "input: Escape, as the game gets it" "$(grep -E '^  -> window procedure 0x403da0\(message 0x10[012], ' $R | sed 's/.*(message //; s/)$//' | paste -sd';' -)" "0x100, 0x1b, 0x10001;0x102, 0x1b, 0x10001;0x101, 0x1b, 0xc0010001"
# What the input does, fixed by the pictures (looked at: the flare on "options" at 150; the
# options menu at 250; the main menu at 350; the options menu with the flare on "back" at 550;
# the main menu at 700).
expect "input: pictures at 150, 250, 350, 550, 700" "$(frames $R | grep -E '^  frame (150|250|350|550|700):' | awk '{print $NF}' | paste -sd, -)" "0a49d09e768c0e0b,c950c7147f65e1c2,963636085d7aa805,2621200172042605,7adcf0c0b2c039df"
expect "two deterministic runs with the window: same log" "$(cmp -s <(grep -v '^gorky17: sound saved: ' "$out/deterministic_run_1.txt") <(grep -v '^gorky17: sound saved: ' "$out/deterministic_run_2.txt") && echo same || echo differ)" same
# --skip-intro-videos (files.rs, INTRO_VIDEOS): the start-up videos look missing, the game skips
# them and frame 22 is the main menu's first picture, as after the videos.
set +e
"$P" --background --trace --deterministic --skip-intro-videos --quit-after-frames 30 --saves "$out/Saves" Game/gorky17.exe > "$out/skip_intro_videos.txt" 2>&1
set -e
R=$out/skip_intro_videos.txt
expect "skip intro videos: hidden, none played" "$(grep -E '^  CreateFileA\(".*\.asf"\) -> not found \(hidden' $R | grep -oE '[a-z0-9]+\.asf' | paste -sd, -),$(grep -c '^gorky17: video "' $R | tr -d ' ')" "topware.asf,logo.asf,intro.asf,0"
expect "skip intro videos: frame 22 the menu" "$(frames $R | grep -E '^  frame 22:' | awk '{print $NF}')" "adca9916ffa15ce8"
# The new-game run (Source/Runtime/NewGame.txt): "new game" clicked at frame 200; the cutscene
# (introkon.asf) plays, the first location loads behind the loading screen's thread (threads.rs:
# one thread at a time, turns at Windows calls), and from frame 212 the location shows with its
# opening dialogue (frame 1000: Thiery Trantigne speaking).
set +e
"$P" --background --trace --deterministic --skip-intro-videos --input Source/Runtime/NewGame.txt --quit-after-frames 1000 --save-sound "$out/new_game.wav" --saves "$out/Saves" Game/gorky17.exe > "$out/new_game.txt" 2>&1
code=$?
set -e
R=$out/new_game.txt
expect "new game: ends at frame 1000"      "$code $(grep -c '^gorky17: quitting after 1000 frames (--quit-after-frames)$' $R | tr -d ' ')" "4 1"
expect "new game: no missing Windows function" "$(grep -c 'not implemented yet: ' $R | tr -d ' ')" 0
expect "new game: cutscene played"         "$(grep -E '^gorky17: video "' $R | sed 's/^gorky17: video //')" '"c:\gorky17\avi\introkon.asf": 640x180, 114.2 s, sound 114.0 s from 0.200 s'
expect "new game: loading thread, switches" "$(grep -oE '^  thread 1 (created: start 0x[0-9a-f]+|ended \([A-Za-z]+)' $R | sed 's/^  //' | paste -sd';' -),$(grep -c '^  thread [0-9] -> thread [0-9] at ' $R | tr -d ' ')" "thread 1 created: start 0x410f50;thread 1 ended (ExitThread,84"
# The spinner stays for two full turns of its 20 frames (loading.rs): the counter must reach 40, and the
# thread runs from the first to the last turn change for at least 800 ms (20 ms per frame, 2 x 20 frames).
expect "new game: spinner shows 2 full turns" "$(grep -oE '^  loading animation: [0-9]+ frames, counter [0-9]+ -> [0-9]+' $R | sed 's/^  //'),$(grep -E '^  thread [0-9] -> thread [0-9] at ' $R | awk '{t=$(NF-1)+0; if (!f) f=t; l=t} END {print (l-f >= 800 ? "800+" : "short")}')" "loading animation: 20 frames, counter 0 -> 40,800+"
# Sound (miles.rs): what the location loads and plays by frame 1000 (music, ambient loops,
# effects, the dialogue's speech), and the recording's length.
expect "new game: sounds loaded by kind"   "$(grep -oE '^  sound 0x[0-9a-f]+: (MP3|WAV)' $R | awk '{print $NF}' | sort | uniq -c | awk '{print $2" "$1}' | paste -sd, -),$(grep '^gorky17: sound saved: ' $R | sed 's/.*(//')" "MP3 6,WAV 7,144.9 s)"
expect "new game: pictures at 212, 1000"   "$(frames $R | grep -E '^  frame (212|1000):' | awk '{print $NF}' | paste -sd, -)" "f6edd44d6a93675b,603e50654d10a137"

echo "== The first battle (Source/Runtime/BattleSave.txt, Battle.txt)"
# A new game up to a save in slot 1 ("battle"), made where the player first gets control.
rm -rf "$out/BattleSaves"
set +e
"$P" --background --trace --deterministic --skip-intro-videos --input Source/Runtime/BattleSave.txt --quit-after-frames 1900 --saves "$out/BattleSaves" Game/gorky17.exe > "$out/battle_save.txt" 2>&1
code=$?
set -e
R=$out/battle_save.txt
expect "battle save: made in slot 1"       "$code $(ls "$out/BattleSaves/SaveGame" | paste -sd, -)" "4 1.bmp,1.sav,1.sav.dat"
# The cutscene is skipped with Escape, scripted to wait for the video (input.rs, "video"): the
# game's player stops on Escape, Space or a mouse button (play_video, f_00436ae0).
expect "battle save: Escape skips the cutscene" "$(grep -E '^  script at frame 200, in a video: |^gorky17: video "' $R | sed -E 's/^gorky17: video "[^"]*\\([a-z]+\.asf)".*/\1/; s/^  script at frame 200, in a video: //' | paste -sd, -)" "introkon.asf,Key(Escape, true),Key(Escape, false)"
# Skipped, the location loads at 3.5 s of game time (the loading thread's first turn), not after
# the cutscene's 114 s (117.7 s in the new-game run).
expect "battle save: location loads at"   "$(grep -m1 -oE '^  thread 0 -> thread 1 at [0-9]+ ms' $R | grep -oE '[0-9]+ ms'),$(grep -m1 -oE '^  thread 0 -> thread 1 at [0-9]+ ms' $out/new_game.txt | grep -oE '[0-9]+ ms')" "3516 ms,117733 ms"
expect "battle save: no missing Windows function" "$(grep -c 'not implemented yet: ' $R | tr -d ' ')" 0
# Loaded from the menu (which sorts the saves with CompareFileTime and shows the save's picture),
# then a walk south-west: the game autosaves (battle.sav), loads the battle location behind a
# JPEG loading picture, converted to the screen's format by code the game generates at run time
# (generated_code.c), and the battle starts; at frame 1110 Cole Sullivan walks one tile.
rm -rf "$out/BattleLoad"
mkdir -p "$out/BattleLoad/SaveGame"
cp "$out/BattleSaves/SaveGame/"1.* "$out/BattleLoad/SaveGame/"
set +e
"$P" --background --trace --deterministic --skip-intro-videos --input Source/Runtime/Battle.txt --quit-after-frames 1400 --saves "$out/BattleLoad" Game/gorky17.exe > "$out/battle.txt" 2>&1
code=$?
set -e
R=$out/battle.txt
expect "battle: ends at frame 1400, nothing missing" "$code $(grep -c 'not implemented yet: ' $R | tr -d ' ')" "4 0"
expect "battle: menu sorts saves by time"  "$(grep -c '^call KERNEL32.DLL!CompareFileTime ' $R | tr -d ' ')" 1
expect "battle: autosave, location, loading picture" "$(awk '/^  frame [0-9]+:/{f=$2} /^  CreateFileA\("SaveGame\\battle.sav.dat"\) -> opened for writing|^gorky17: game says: JPEG/{print f}' $R | paste -sd, -),$(grep -c '^  CreateFileA("C:\\GORKY17\\dat\\01__port_bulldozer\\sprite.dat") -> opened' $R | tr -d ' ')" "316:,344:,1"
expect "battle: generated converters (save picture, JPEG)" "$(grep '^call generated code ' $R | sed -E 's/^call generated code 0x[0-9a-f]+ \(//; s/; hand-written C.*//' | sort | uniq -c | sed 's/^ *//' | paste -sd'|' -)" \
    "1 pixel converter 3 -> 2 bytes per pixel, start 0: (pixel & 0xff << 8) & 0xf800 (pixel & 0xff00 >> 8 << 3) & 0x7e0 (pixel & 0xff0000 >> 16 >> 3) & 0x1f|2 pixel converter 3 -> 2 bytes per pixel, start 0: (pixel & 0xff0000 >> 16 << 8) & 0xf800 (pixel & 0xff00 >> 8 << 3) & 0x7e0 (pixel & 0xff >> 3) & 0x1f"
expect "battle: pictures at 1000, 1400"    "$(frames $R | grep -E '^  frame (1000|1400):' | awk '{print $NF}' | paste -sd, -)" "7394e7e6a1808289,cf25a20cc2718501"

echo "== The cursor (Source/Runtime/src/cursor.rs, Source/Native/hooks.txt)"
# draw_sprite_frame (f_0041b920) is a replacement hook: the recompiler writes the call to
# rt_replaced at its start. The game draws its cursor with it from mouse.spr: the pointer
# (frame 0) with its corner at the mouse; in attack mode a 45x45 crosshair centred on the mouse,
# its frame picked by what's under it (6 + a value / 10: 7 off target, 16 on a tile in reach).
# Deterministic runs keep the game's own (software) cursor; --check-cursor compares cursor.rs'
# decoding with what the game draws: equal, except in the fade to black after loading the save
# (frames 119-128), which darkens the finished picture, cursor and all.
expect "cursor: replacement hook generated" "$(grep -h 'rt_replaced(c, ' "$out/Build/Generated/"code_*.c | sed 's/^ *//' | paste -sd'|' -)" "if (rt_replaced(c, 0x410ef0u)) return; /* replacement hook (hooks.txt) */|if (rt_replaced(c, 0x4110a0u)) return; /* replacement hook (hooks.txt) */|if (rt_replaced(c, 0x41b920u)) return; /* replacement hook (hooks.txt) */"
rm -rf "$out/CursorLoad"
mkdir -p "$out/CursorLoad/SaveGame"
cp "$out/BattleSaves/SaveGame/"1.* "$out/CursorLoad/SaveGame/"
set +e
"$P" --background --trace --trace-cursor --check-cursor --deterministic --skip-intro-videos --input Source/Runtime/BattleCursors.txt --quit-after-frames 1200 --saves "$out/CursorLoad" Game/gorky17.exe > "$out/battle_cursors.txt" 2>&1
code=$?
set -e
expect "cursor: the ways the game draws it" "$code|$(grep '^gorky17: cursor: ' "$out/battle_cursors.txt" | sed 's/^gorky17: cursor: //' | paste -sd'|' -)" \
    "4|frame 0 (32x26) at mouse +0,+0 from 0x451390|frame 0 (32x26) at mouse +0,+0 from 0x4556e1|frame 7 (45x45) at mouse -22,-22 from 0x4527bd|frame 16 (45x45) at mouse -22,-22 from 0x4527bd"
C=$out/battle_cursors.txt
expect "cursor: decoding checked"          "$(grep '^gorky17: cursor check: [0-9]* draws' $C | sed 's/^gorky17: cursor check: //')" "531 draws, 668462 pixels, 4053 differ from the game's drawing"
expect "cursor: differences only in the fade" "$(grep -oE '^gorky17: cursor check: frame [0-9]+' $C | awk '{print $NF}' | paste -sd, -)|$(grep -oE '^gorky17: cursor check: frame [0-9]+: [0-9]+ of' $C | awk '{s+=$(NF-1)} END{print s}')" \
    "119,120,121,122,123,124,125,126,127,128|4053"
# The Mac's cursor (the default in the window; --hardware-cursor here): the game's cursor isn't
# drawn into the picture but sent to the window at each change: the pointer from the load menu,
# none while the battle location loads and its dialogue plays, the crosshairs centred.
rm -rf "$out/CursorLoad"
mkdir -p "$out/CursorLoad/SaveGame"
cp "$out/BattleSaves/SaveGame/"1.* "$out/CursorLoad/SaveGame/"
set +e
"$P" --background --trace --trace-cursor --hardware-cursor --deterministic --skip-intro-videos --input Source/Runtime/BattleCursors.txt --quit-after-frames 1200 --saves "$out/CursorLoad" Game/gorky17.exe > "$out/battle_cursors_hardware.txt" 2>&1
code=$?
set -e
H=$out/battle_cursors_hardware.txt
expect "hardware cursor: changes shown"    "$code|$(grep -E '^gorky17: cursor (shown|hidden)' $H | sed 's/^gorky17: cursor //' | paste -sd'|' -)" \
    "4|shown at frame 119: 32x26, hotspot 0,0|hidden at frame 317|shown at frame 868: 32x26, hotspot 0,0|shown at frame 1011: 45x45, hotspot 22,22|shown at frame 1162: 45x45, hotspot 22,22"
expect "hardware cursor: not in the picture" "$(for f in 100 1100; do a=$(frames $C | grep -E "^  frame $f:" | awk '{print $NF}'); b=$(frames $H | grep -E "^  frame $f:" | awk '{print $NF}'); [ -n "$a" ] && [ "$a" = "$b" ] && echo -n "$f same," || echo -n "$f differ,"; done)" "100 same,1100 differ,"
# A panic (here: a text file given as the exe) ends the program instead of leaving it hanging.
set +e
"$P" --background --quit-after 60 Source/Runtime/BattleCursors.txt > "$out/panic.txt" 2>&1
code=$?
set -e
expect "a panic ends the program"          "$code $(grep -c "^thread 'game' .* panicked at " "$out/panic.txt" | tr -d ' ')" "101 1"

echo "== Generated pixel converters against the game's generator (Source/Native/src/generated_code.c)"
# The generator and its template writers, translated by the recompiler from the original exe.
T="$out/GeneratedCode"
mkdir -p "$T"
Tools/Recompiler/target/release/recompiler translate Game/gorky17.exe Tools/Analysis/Output/Functions.json Tools/Analysis/Output/Exceptions.json "$T/ref.c" \
    0x43fae0 0x43fd60 0x43fe40 0x43ff40 0x4400b0 0x4400f0 0x4401b0 0x43ffb0 0x43fdf0 > "$T/translate.txt" 2>&1
CCT="clang -std=c11 -O2 -Wall -Wextra -Werror -ISource/Native/include"
$CCT Source/Native/tests/test_generated_code.c Source/Native/src/generated_code.c "$T/ref.c" -o "$T/test"
set +e; "$T/test" > "$T/test.txt" 2>&1; code=$?; set -e
expect "generated code: all checks"        "$code $(grep -c '^  ok ' "$T/test.txt" | tr -d ' ') $(grep -c FAIL "$T/test.txt" | tr -d ' ')" "0 6 0"
expect "generated code: random formats"    "$(grep 'random formats' "$T/test.txt" | sed -E 's/ +/ /g; s/^ //')" "ok random formats: C equals the reference 2000 converters, all pixels equal"
# A deliberate mistake (the shift directions swapped) must be caught.
sed 's/eax << ch->shifts\[s\] : eax >> -ch->shifts\[s\]/eax >> ch->shifts[s] : eax << -ch->shifts[s]/' Source/Native/src/generated_code.c > "$T/mutated.c"
expect "generated code: mutation made"     "$(cmp -s Source/Native/src/generated_code.c "$T/mutated.c" && echo same || echo changed)" changed
$CCT Source/Native/tests/test_generated_code.c "$T/mutated.c" "$T/ref.c" -o "$T/test_mutated"
set +e; "$T/test_mutated" > "$T/test_mutated.txt" 2>&1; code=$?; set -e
expect "generated code: mutation caught"   "$code $(grep -c 'FAIL random formats' "$T/test_mutated.txt" | tr -d ' ')" "1 1"

echo "== Guest null pointers crash (R0, Source/Native/src/memory_guard.c)"
G="$out/test_memory_guard"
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
# The report names the native function with dladdr, which reads the program's export table.
expect "game functions exported (named in crash reports)" "$(nm -gU "$P" | grep -c ' _f_' | tr -d ' ')" 8439

echo "== The game folder is untouched"
expect "Game/ unchanged"                   "$(Tools/Analysis/Scripts/VerifyGame.sh 2>&1 | tail -1)" "Game/ is unchanged."

expect_summary "TestRuntime"

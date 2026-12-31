#!/bin/bash
# Runs the read-only reports of Phase 1 steps 8-14 on the finished Ghidra project and checks
# every number Analysis.md documents: "ok" or "DIFF" lines; exit code 1 if anything differs.
# Run RebuildAnalysis.sh first (it creates the project and Functions.json / VTables.json /
# Undefined.json in the output dir).
#
# Usage (from the project folder):
#   Tools/Analysis/Scripts/RunReports.sh [OutputDir]
# Default: Tools/Analysis/Output (the same folder RebuildAnalysis.sh used: the Ghidra project is in
# OutputDir/GhidraProject, logs and reports go to OutputDir/Logs). Takes about 1 minute.
set -euo pipefail

root="$(cd "$(dirname "$0")/../../.." && pwd)"
cd "$root"
given="${1:-Tools/Analysis/Output}"
source Tools/Analysis/Scripts/Expect.sh
output_dir "$given"                     # $out: absolute, no "." element or space (see Expect.sh)
proj="$out/GhidraProject"
logs="$out/Logs"                        # the checks use it unquoted
mkdir -p "$logs"
export JAVA_HOME=/opt/homebrew/opt/openjdk@25/libexec/openjdk.jdk/Contents/Home
H=/opt/homebrew/opt/ghidra/libexec/support/analyzeHeadless
S=Tools/Analysis/Ghidra/Scripts
P="python3 -I Tools/Analysis/Scripts"
EXE="$(Tools/GameFolder.sh)/gorky17.exe"  # the game the player chose (the setting game-folder)
AN=Tools/Analysis/Analyzer/target/release/analyzer
num() { grep -E "$2" "$1" | head -1 | grep -oE "$3" | head -1; }
readonly_run() {
    local log="$logs/$1.out"; shift
    "$H" "$proj" Gorky17 -process gorky17.exe -noanalysis -readOnly -scriptPath "$S" "$@" > "$log" 2>&1 \
        || { echo "FAILED, see $given/Logs/${log##*/}" >&2; exit 1; }
    grep -E "^INFO  [A-Za-z]+\.java> " "$log" | sed -E 's/^INFO  [A-Za-z]+\.java> //; s/ \(GhidraScript\) *$//' > "$log.txt" || true
}

echo "== Ghidra exports: call graph, decompiled renderer and video code"
mkdir -p "$out/Decompiled"
readonly_run Reports -postScript ExportCallGraph.java "$out/CallGraph.json" \
    -postScript Decompile.java "out=$out/Decompiled/Renderer.c" 0x437640 0x4378e3 0x4382c9 \
    -postScript Decompile.java "out=$out/Decompiled/Video.c" 0x436ae0 0x413380 0x40fa10 \
    -postScript Decompile.java "out=$out/Decompiled/VideoPlay.c" 0x45d620 \
    -postScript Decompile.java "out=$out/Decompiled/Mesh.c" 0x446f20 0x447460 0x4490f0 \
    -postScript Decompile.java "out=$out/Decompiled/Exceptions.c" 0x4028c0 0x401ca0 0x44d960 0x410bb0 0x44be80 0x4012a0 0x479b70 0x44c6c0 0x4ae1e0 \
    -postScript Decompile.java "out=$out/Decompiled/Registry.c" 0x4170d0 0x41d9b0 0x411240 \
    -postScript Decompile.java "out=$out/Decompiled/Time.c" 0x402c00 0x402c70 0x437440 0x4f719c 0x4f71df \
    -postScript Decompile.java "out=$out/Decompiled/Window.c" 0x401020 0x403da0 0x4011b0 0x403d00 0x438200 \
    -postScript Decompile.java "out=$out/Decompiled/Device.c" 0x401420 0x401730 0x405470 0x4056f0 0x405850 0x406700 0x406b40 0x406e10 0x4389f2 0x438400 0x438650 0x4387a0 0x438940 \
    -postScript Decompile.java "out=$out/Decompiled/Sound.c" 0x40ec00 0x40ec70 0x40ed20 0x40eed0 0x40eff0 0x40f180 0x40f2a0 0x40f2d0 0x40fa00 0x450340 0x4503a0 0x450410 0x450490 0x4504b0 0x4504f0 0x450530 \
    -postScript Decompile.java "out=$out/Decompiled/RendererSetup.c" 0x437740 0x4377b0 0x437830 0x4378d0 0x437a20 0x437a60 0x437d80 0x437e40 0x437eb0 0x437680 \
    -postScript Decompile.java "out=$out/Decompiled/VideoStream.c" 0x436940 \
    -postScript Decompile.java "out=$out/Decompiled/Menu.c" 0x405e10 0x416330 0x40a400 0x407e80 0x407f10 0x407f50 0x40c0d0 0x40a690 \
    -postScript Decompile.java "out=$out/Decompiled/Input.c" 0x404be0 0x404110 0x404c10 \
    -postScript Decompile.java "out=$out/Decompiled/Threads.c" 0x410ef0 0x410f50 0x4110a0 0x40a330 \
    -postScript Decompile.java "out=$out/Decompiled/PositionalSound.c" 0x4325b0 0x432720 0x432570 \
    -postScript Decompile.java "out=$out/Decompiled/Ticks.c" 0x405ca0 0x403f60 0x403e80 0x406040 0x405410 0x44fdc0 \
    -postScript Decompile.java "out=$out/Decompiled/Camera.c" 0x405e10 0x4205b0 0x430200 0x42cf60 0x430070 0x4302b0 0x45c5f0 0x45c540 0x42d870 \
    -postScript Decompile.java "out=$out/Decompiled/Characters.c" 0x42a2e0 0x42a080 0x44f260 0x4adb20 0x44d310 \
    -postScript Decompile.java "out=$out/Decompiled/FacingArrow.c" 0x453380 0x453040 \
    -postScript Decompile.java "out=$out/Decompiled/Effects.c" 0x49b6e0 0x49b6f0 0x49ca40 0x49bab0 0x49b980 0x49c3f0 0x49c620 0x49d440 0x4a8760 0x4a8990 0x49eec0 0x49ed60 0x49f520 0x49f360 0x4a49d0 0x49df20 0x4cd4a0 0x4cd2b0 0x4cce20 0x4cca30 0x4cc8b0 0x4c8d50 0x4c8c20 0x4cb8b0 0x4cb800 0x4cb9d0 0x4cc1b0 0x4cc040 0x4cfd70 0x4cfd50 0x4d0ea0 0x4d0df0 0x4260a0 0x425f10 0x4a6a70 0x4a7350 0x4a7260 0x4a7ac0 0x4a7a70 0x4aa7e0 0x4aa730 0x45e150 0x44f400 \
    -postScript Decompile.java "out=$out/Decompiled/EnemyEffects.c" 0x4863c0 0x49fdc0 0x4a0270 0x4a0bf0 0x4a0fb0 0x4a1840 0x4a18d0 0x4a2d00 0x4a3000 0x4a3ba0 0x4a3c30 0x4a4f00 0x4a4f80 0x4a5c80 0x4a6280 0x4a9030 0x4a9150 0x4a9820 0x4a9b90 \
    -postScript Decompile.java "out=$out/Decompiled/Walk.c" 0x4245e0 0x424ba0 0x424d30 0x424df0 0x423680 0x4262d0 0x423620 0x4230c0 0x422f90 0x422ea0 0x44f910 0x44fae0 0x426a80 \
    -postScript Decompile.java "out=$out/Decompiled/Rockets.c" 0x49bfb0 0x49eac0 0x4a8450 0x49d8d0 0x4cd0b0 0x4cd3d0 0x49b0a0
L=$logs/Reports.out.txt
# The game's clock (Runtime/Motion.md, "The tick and draw loop"): main_loop starts
# the ticks at the rate 0x51c7c0 (30.0 = 0x41f00000; the debug keys 8 and 7 set 0, one tick per
# drawn frame, and 30 again), runs screen_update when game_tick returns 0 and draws otherwise,
# with the fraction since the last tick in 0x535958, which only animation_blend reads.
T=$out/Decompiled/Ticks.c
expect "ticks: main_loop starts the clock at the rate" "$(grep -c 'FUN_00403e80((double)_DAT_0051c7c0,1000)' "$T" | tr -d ' ')" 1
expect "ticks: screen_update sets 30 and 0" "$(grep -c '_DAT_0051c7c0 = 0x41f00000;\|_DAT_0051c7c0 = 0;' "$T" | tr -d ' ')" 2
expect "ticks: the fraction, written and read" "$(grep -c 'DAT_00535958' "$T" | tr -d ' ')" 4
expect "ticks: main_loop counts its ticks (0x54c46c)" "$(grep -c 'DAT_0054c46c = DAT_0054c46c + 1;' "$T" | tr -d ' ')" 1
# The camera between ticks (Runtime/Motion.md, "The camera", camera.rs):
# draw_screen's screen 1 is location_frame, which rebuilds the 3D projection from the camera's
# integers (0x54c158/0x54c15c) on every drawing, and adds the screen shake to them while it
# draws and puts them back.
C=$out/Decompiled/Camera.c
lf() { sed -n '/FUN_004205b0 @/,/FUN_00430200 @/p' "$C"; }
expect "camera: draw_screen's screen 1 is location_frame" "$(grep -c 'thunk_FUN_004205b0();' "$C" | tr -d ' ')" 1
expect "camera: location_frame rebuilds the projection" "$(lf | grep -c 'FUN_0042cf60();' | tr -d ' ')" 1
expect "camera: location_frame's shake saves and restores" "$(lf | grep -c 'DAT_00591770 = DAT_0054c158;\|DAT_0054c158 = DAT_00591770;' | tr -d ' ')" 2
# The characters between ticks (Runtime/Motion.md, "Characters between ticks",
# characters.rs): the character classes' draw entry (vtable +0x50) is character_draw, which
# draws through character_draw_model; that reads x, y, z and the angle through the pointers at
# +0x2456c/+0x24570/+0x24574/+0x2457c and sets the model's transform from them.
CH=$out/Decompiled/Characters.c
dm() { sed -n '/FUN_0042a080 @/,/FUN_0044f260 @/p' "$CH"; }
vt50() { $P/ReadVtable.py "$1" 21 | sed -n '21p'; }
expect "characters: draw entry of class 0x50a244" "$(vt50 0x50a244)" "+0x50 0x42a2e0"
expect "characters: draw entry of class 0x50868c" "$(vt50 0x50868c)" "+0x50 0x42a2e0"
expect "characters: character_draw calls the model draw" "$(sed -n '/FUN_0042a2e0 @/,/FUN_0042a080 @/p' "$CH" | grep -c 'FUN_0042a080(0);' | tr -d ' ')" 5
expect "characters: the model's position and angle pointers" "$(dm | grep -o 'param_1 + 0x2457[04c]\|param_1 + 0x2456c' | sort -u | paste -sd, -)" "param_1 + 0x2456c,param_1 + 0x24570,param_1 + 0x24574,param_1 + 0x2457c"
expect "characters: the transform set from them" "$(dm | grep -c 'FUN_0044f260(&local_30' | tr -d ' ')" 1
# Projectiles and effects between ticks (Runtime/Motion.md, "Projectiles and effects between ticks",
# effects.rs): the world object classes (vtables starting 0x431d30, 0x431ee0), those drawing in
# the late pass (+0x54), the 13 projectile classes (+0x20 projectile_setup) and the 3 particle
# classes (+0x24 particles_update); what the updates move per tick (4 move +0x2e0, 3 of them
# also the spin) and where the draws read it.
$P/ObjectClasses.py "$EXE" > "$logs/ObjectClasses.txt"
OC=$logs/ObjectClasses.txt
EF=$out/Decompiled/Effects.c
expect "effects: world object classes, late-pass classes" "$(grep -oE 'classes=[0-9]+ late=[0-9]+' "$OC")" "classes=151 late=66"
expect "effects: projectile classes (+0x20 0x49b6e0)" "$(grep -c '+0x20 0x49b6e0 ' "$OC" | tr -d ' ')" 13
expect "effects: particle classes (+0x24 0x4cc8b0)" "$(grep -c '+0x24 0x4cc8b0 ' "$OC" | tr -d ' ')" 3
expect "effects: projectile ticks move +0x2e0 and the spin +0x320" "$(grep -c 'pfVar1 = (float \*)(param_1 + 0xb8);' "$EF" | tr -d ' '),$(grep -c 'param_1\[200\] = (int)((float)param_1\[0xd1\] + (float)param_1\[200\]);' "$EF" | tr -d ' ')" "4,3"
expect "effects: projectile sprite and model drawn at +0x2e0" "$(grep -c 'FUN_0045e150(param_1 + 0x2e0,\|FUN_0044f400(param_1 + 0x2e0,' "$EF" | tr -d ' ')" 4
expect "effects: particles of 0x2c bytes (update, draw)" "$(grep -c 'pfVar6 = pfVar6 + 0xb;' "$EF" | tr -d ' ')" 2
# Rockets (Runtime/Fire.md, "Rockets"): three projectile classes make a smoke trail (f_004cd0b0); only class 0x509320 is a
# rocket, the others are the guided missile ("pocisk") and the Fang's poison ("trucizna"); rocket_draw reads the
# exhaust's size (0x6c592c) once.
RK=$out/Decompiled/Rockets.c
expect "rockets: classes that make a smoke trail" "$(grep -c 'FUN_004cd0b0(DAT_006c59ec,s_Trail1_005296b8);' "$RK" | tr -d ' ')" 3
expect "rockets: their classes and names" "$(grep -oE 'PTR_FUN_00509320|PTR_FUN_00509eac|PTR_FUN_0050b1f8|s_trucizna|s_pocisk' "$RK" | sort | paste -sd, -)" "PTR_FUN_00509320,PTR_FUN_00509eac,PTR_FUN_0050b1f8,s_pocisk,s_trucizna"
expect "rockets: the exhaust's size, read once" "$(grep -c '_DAT_006c592c' "$EF" | tr -d ' ')" 1
expect "effects: sparks at +0x348" "$(grep -c 'pfVar6 = (float \*)(param_1 + 0x348);' "$EF" | tr -d ' ')" 1
# The enemies' attack effects (Runtime/Motion.md, "Projectiles and effects between ticks", enemy
# attacks): attack_effect_start makes the hand stream for 3 attack kinds and the spray, the
# growing beam and the spinning tile for one each; the stream's and spray's particles (0x1c
# bytes) move each tick; 9 draws set the model matrix from points on the stack (f_0044f5d0, not
# hooked); one draws through sprite_draw_world (hooked); the beam adds a point a tick; the tile
# turns 0.05 a tick.
EE=$out/Decompiled/EnemyEffects.c
expect "enemy effects: attack kinds making stream, spray, beam, tile" "$(grep -c 'FUN_004a06f0(' "$EE" | tr -d ' '),$(grep -c 'FUN_004a1430(' "$EE" | tr -d ' '),$(grep -c 'FUN_004a37c0(' "$EE" | tr -d ' '),$(grep -c 'FUN_004aa360(' "$EE" | tr -d ' ')" "3,1,1,1"
expect "enemy effects: particles of 0x1c bytes moved (stream, spray)" "$(grep -c 'pfVar5 = pfVar5 + 7;' "$EE" | tr -d ' '),$(grep -c 'pfVar6 = pfVar6 + 7;' "$EE" | tr -d ' ')" "1,1"
expect "enemy effects: model matrix from the stack, sprite_draw_world" "$(grep -c 'FUN_0044f5d0(&local' "$EE" | tr -d ' '),$(grep -c 'FUN_0045e150(iVar1,' "$EE" | tr -d ' ')" "9,3"
expect "enemy effects: beam point a tick, tile turn" "$(grep -c '+ 0x314 + \*(int \*)(param_1 + 0x7c4) \* 0xc' "$EE" | tr -d ' '),$(grep -c '(param_1 + 0x2fc) + (float10)_DAT_0050b450' "$EE" | tr -d ' ')" "1,1"
# The facing arrows (Runtime/Motion.md, "The facing arrows", facing_arrows.rs):
# facing_arrows_draw loads facingArrow.3df and adds the step 0x5247a0 (1.0) to the phase
# 0x651c9c on every call (every drawn frame); facing_arrow_draw sizes each arrow by its sine.
FA=$out/Decompiled/FacingArrow.c
expect "facing arrows: the model's name, used by" "$($P/FindString.py "$EXE" "$out/Functions.json" facingArrow.3df | grep -oE 'function 0x[0-9a-f]+|^facingArrow.3df: 0x[0-9a-f]+' | paste -sd, -)" "function 0x00453380,facingArrow.3df: 0x0052492c"
expect "facing arrows: the step" "$($P/ReadValue.py "$EXE" 0x5247a0 | grep -oE 'float .*')" "float 1"
expect "facing arrows: the phase, used by" "$($P/FindReferences.py "$EXE" "$out/Functions.json" 0x651c9c 0x5247a0 | grep -oE 'function 0x[0-9a-f]+' | sort | uniq -c | sed 's/^ *//' | paste -sd, -)" "1 function 0x00453040,3 function 0x00453380"
expect "facing arrows: phase += step per drawing" "$(grep -c '_DAT_00651c9c = _DAT_005247a0 + _DAT_00651c9c;' "$FA" | tr -d ' ')" 1
expect "facing arrows: size from the phase's sine" "$(grep -c 'fsin((float10)_DAT_00651c9c)' "$FA" | tr -d ' ')" 1
# The sprite packs: one pixel format in all (Runtime/Platform.md, "Files in `Saves/`": the r-files).
expect "sprite packs: their pixel formats" "$($P/SpritePackFormats.py "$(dirname "$EXE")" | tail -1)" "68 packs, formats: 1"
# The items' pictures: a large one and an icon (Runtime/Interface.md, "The items' icons").
expect "sprites: the items' sets" "$($P/ItemPictures.py | tail -1)" "93 sets of two frames, 83 of them items"
# The JPEG pictures in the sprite packs: how they were compressed (Runtime/Direct3D.md, "Full colour").
expect "sprite packs: their JPEGs" "$($P/JpegBackgrounds.py "$(dirname "$EXE")" | tail -1 | sed -E 's/, sizes \{[^}]*\}//')" "jpegs 71, sampling {1x1 1x1 1x1: 12, 2x2 1x1 1x1: 59}, frames {baseline: 71}, luma DC steps {1: 12, 12: 12, 3: 47}"
# The outdoor backgrounds' cameras and height scales (Runtime/Light.md, "Cloud shadows"): those in the
# places' table (render/ground.rs) that the script does not give.
$P/BackgroundDepths.py "$(dirname "$EXE")" > "$logs/BackgroundDepths.txt"
expect "backgrounds: views and height maps" "$(tail -1 "$logs/BackgroundDepths.txt")" "views 44, maps 9"
expect "ground: numbers not the backgrounds'" "$(sed -nE 's/^    \("([^"]+)", Kind::Battle\(([0-9.]+)\)\),$/\1 view pitch \2/p; s/^    \("([^"]+)", Kind::Walk\(([0-9]+\.[0-9])\)\),$/\1 map rise \20/p; s/^    \("([^"]+)", Kind::Walk\(([0-9]+\.[0-9]{2})\)\),$/\1 map rise \2/p' Source/Runtime/src/render/ground.rs | grep -vcxFf "$logs/BackgroundDepths.txt")" 0
expect "call sites"                    "$(num $L 'exported [0-9]+ call sites' '[0-9]+')" 21434
expect "call sites to imports"         "$(num $L 'call sites' '\([0-9]+ to' | grep -oE '[0-9]+')" 383
expect "video: .avi -> .asf swap in FUN_0045d620" "$(grep -c 's__asf_\|DAT_005252e8' "$out/Decompiled/VideoPlay.c" | tr -d ' ')" 1

echo "== Step 8: iced cross-check"
cargo build --release --quiet --manifest-path Tools/Analysis/Analyzer/Cargo.toml
$AN "$EXE" "$out/Functions.json" "$out/CrossCheck.json" > "$logs/Step8CrossCheck.txt"
L=$logs/Step8CrossCheck.txt
expect "exact matches"                 "$(num $L 'exact match' '[0-9]+')" 8334
expect "we reach less"                 "$(num $L 'we reach less' '[0-9]+')" 2
expect "we reach more"                 "$(num $L 'we reach more' '[0-9]+')" 15
expect "bytes we reach"                "$(num $L 'ours \(union\)' '[0-9]+$')" 956478
expect "shared-code bytes"             "$(num $L 'shared code' '[0-9]+$')" 710
expect "switch tables resolved"        "$(num $L 'switch tables resolved' 'resolved [0-9]+' | grep -oE '[0-9]+')" 81
expect "unresolved indirect jumps"     "$(num $L 'unresolved indirect jumps \(distinct\)' '[0-9]+$')" 45

echo "== Step 9: code regions and Windows imports by caller"
$P/FindRuntimeBoundary.py "$out/Functions.json" "$out/CallGraph.json" 0x4e0000 > "$logs/Step9Boundary.txt"
L=$logs/Step9Boundary.txt
expect "C runtime starts at"           "$(num $L '<= 1 back calls' '0x[0-9a-f]+')" 0x4f6163
expect "libjpeg starts at"             "$(num $L '<= 2 back calls' '0x[0-9a-f]+')" 0x4e4ce0
expect "only back call: entry -> WinMain" "$(num $L 'back call: entry' '0x4012a0')" 0x4012a0
$P/SummarizeRegions.py "$out/Functions.json" "$out/CallGraph.json" "$EXE" game=0x401000 libjpeg=0x4e4ce0 crt=0x4f6163 > "$logs/Step9Regions.txt"
L=$logs/Step9Regions.txt
expect "game functions"                "$(num $L '^game ' '[0-9]+')" 7451
expect "libjpeg functions"             "$(num $L '^libjpeg ' '[0-9]+')" 176
expect "C runtime functions"           "$(num $L '^crt ' '[0-9]+')" 724
expect "imports called by game only"   "$(num $L '^  game \(' '[0-9]+')" 80
expect "imports called by C runtime only" "$(num $L '^  crt \(' '[0-9]+')" 49
expect "imports called by both"        "$(num $L '^  crt \+ game' '[0-9]+')" 7
expect "imports never called directly" "$(num $L 'never called directly' '\([0-9]+\)' | tr -d '()')" 13
expect "libjpeg version string"        "$(strings -a $EXE | grep -c '^6b  27-Mar-1998$' | tr -d ' ')" 1

echo "== Step 10: instruction inventory, self-modifying code"
$AN inventory "$EXE" "$out/Functions.json" "$out/Instructions.json" > "$logs/Step10Inventory.txt"
L=$logs/Step10Inventory.txt
expect "reachable instructions"        "$(num $L 'instructions reachable' '[0-9]+ \(' | grep -oE '[0-9]+')" 289583
expect "different mnemonics"           "$(num $L 'different mnemonics' '\([0-9]+' | tr -d '(')" 128
expect "x87 FPU instructions (FPU)"    "$(num $L '^  FPU +[0-9]+' '[0-9]+$')" 21112
expect "MMX instructions"              "$(num $L '^  MMX ' '[0-9]+$')" 12
$P/CheckSelfModifying.py "$EXE" > "$logs/Step10SelfModifying.txt"
expect ".text writable"                "$(num $logs/Step10SelfModifying.txt 'text-writable' '(yes|no)$')" no
expect "protection functions named"    "$(num $logs/Step10SelfModifying.txt 'protection-functions' '[a-zA-Z,]+$')" none

echo "== Step 11: API usage"
$P/ShowCallArguments.py "$EXE" "$out/CallGraph.json" LoadLibraryA GetProcAddress GetModuleHandleA CoCreateInstance > "$logs/Step11Args.txt"
L=$logs/Step11Args.txt
for name in timeGetTime MessageBoxA DirectDrawEnumerateExA IsProcessorFeaturePresent; do
    expect "loaded at run time: $name"   "$(grep -c "\"$name\"" $L | tr -d ' ' | sed 's/^[1-9][0-9]*$/yes/')" yes
done
expect "COM: CLSID_AMMultiMediaStream"  "$(grep -c '49C47CE5-9BA4-11D0-8212-00C04FC32C45' $L | tr -d ' ')" 1

echo "== Step 12: rendering technology (GUIDs used by code)"
$P/FindKnownGuids.py "$EXE" > "$logs/Step12Guids.txt"
L=$logs/Step12Guids.txt
expect "GUIDs referenced by code"      "$(grep -vc 'referenced from code at: -' $L | tr -d ' ')" 11
for g in IDirectDraw4 IDirect3D3 IDirect3DTexture2 IAMMultiMediaStream; do
    expect "used: $g"                    "$(grep -E " $g +referenced from code at: 0x" $L | wc -l | tr -d ' ')" 1
done
expect "\"Software Renderer\" string"   "$(strings -a $EXE | grep -c '^Software Renderer$' | tr -d ' ')" 1

echo "== Step 12 correction: \"Software Renderer\" is the game's own rasterizer (0x43ca40, 0x43e6e0 hand out the span routines)"
$P/SoftwareRenderer.py "$EXE" "$out/Functions.json" "$out/CallGraph.json" 0x43ca40 0x43e6e0 > "$logs/SoftwareRenderer.txt"
L=$logs/SoftwareRenderer.txt
expect "software: entry named \"Software Renderer\"" "$(grep 'RESULT software-entry' $L | cut -d= -f2)" 0x53d538
expect "software: flag (chosen device is it)" "$(grep 'RESULT software-flag' $L | cut -d= -f2)" 0x54b150
expect "software: triangle functions"   "$(num $L 'RESULT triangle-functions' 'functions=[0-9]+' | grep -oE '[0-9]+')" 4
expect "software: ... that read the flag" "$(num $L 'RESULT triangle-functions' 'reading-flag=[0-9]+' | grep -oE '[0-9]+')" 4
expect "software: ... with a Direct3D draw" "$(num $L 'RESULT triangle-functions' 'direct3d=[0-9]+' | cut -d= -f2)" 3
expect "software: Direct3D draw calls"  "$(grep -c '^  0x[0-9a-f]*: Draw' $L | tr -d ' ')" 4
expect "software: vertex format global" "$(grep 'RESULT vertex-format-globals' $L | cut -d= -f2)" 0x51c9d0

echo "== Phase 3 R0: the game's second thread (busy flag 0x54c78c, drawing-enabled flag 0x54c78b)"
$P/ThreadStudy.py "$EXE" "$out/Functions.json" "$out/CallGraph.json" 0x54c78c 0x54c78b > "$logs/ThreadStudy.txt"
L=$logs/ThreadStudy.txt
expect "thread: CreateThread calls"     "$(grep 'RESULT calls CreateThread' $L | cut -d= -f2)" 1
expect "thread: ExitThread calls"       "$(grep 'RESULT calls ExitThread' $L | cut -d= -f2)" 1
expect "thread: Sleep calls"            "$(grep 'RESULT calls Sleep' $L | cut -d= -f2)" 4
expect "thread: functions calling Sleep" "$(grep 'RESULT sleep-functions' $L | cut -d= -f2)" 0x410ef0,0x410f50,0x4110a0
expect "thread: synchronization functions" "$(grep 'RESULT sync-functions' $L | cut -d= -f2 | cut -d' ' -f1)" 0
expect "thread: start address"          "$(grep 'RESULT thread-start' $L | cut -d= -f2)" 0x410f50
expect "thread: busy flag written only by" "$(grep 'RESULT busy-writers' $L | cut -d= -f2)" 0x410f50
expect "thread: drawing enabled elsewhere" "$(grep 'RESULT enable-writes-elsewhere' $L | cut -d' ' -f3-)" "set=5 cleared=5 functions=3"
expect "thread: wait that never re-reads" "$(grep 'RESULT hang-wait' $L | cut -d' ' -f2-)" "hang-wait=0x41cc00 jmp-self=0x41cc09 callers=12"
expect "thread: functions drawing reaches" "$(num $L 'RESULT drawing-functions' 'functions=[0-9]+' | cut -d= -f2)" 11

echo "== Phase 3 R0: who calls the Windows memory functions (the heap, heap.rs)"
$P/ImportCallers.py "$out/CallGraph.json" Heap Virtual > "$logs/MemoryCallers.txt"
L=$logs/MemoryCallers.txt
expect "memory: Windows functions used"  "$(num $L 'RESULT imports' 'imports=[0-9]+' | cut -d= -f2)" 8
expect "memory: callers in game code"    "$(num $L 'RESULT imports' 'game-callers=[0-9]+' | cut -d= -f2)" 0
expect "memory: callers in the C runtime" "$(num $L 'RESULT imports' 'library-callers=[0-9]+' | cut -d= -f2)" 10

echo "== Phase 3 R0: the registry (registry.rs) and the files the game writes"
$P/ImportCallers.py "$out/CallGraph.json" ADVAPI32 > "$logs/RegistryCallers.txt"
L=$logs/RegistryCallers.txt
expect "registry: Windows functions used" "$(num $L 'RESULT imports' 'imports=[0-9]+' | cut -d= -f2)" 4
expect "registry: callers (all game code)" "$(num $L 'RESULT imports' 'game-callers=[0-9]+ library-callers=[0-9]+')" "game-callers=8 library-callers=0"
# The game's own registry functions: open (0x4170d0), set (0x417130 number, 0x4171b0 text,
# 0x417260 bytes), get (0x417160, 0x4171f0, 0x417290). The value name is the last string pushed.
$P/ShowCallArguments.py "$EXE" "$out/CallGraph.json" 0x4170d0 0x417130 0x4171b0 0x417260 0x417160 0x4171f0 0x417290 > "$logs/RegistryValues.txt"
L=$logs/RegistryValues.txt
names() { grep -E "^FUN_($1) " $L | sed -E 's/.*"([^"]*)".*$/\1/' | sort -u | paste -sd, -; }
expect "registry: key opened"             "$(grep '^FUN_004170d0 ' $L | grep -oE '"[^"]+"' | sort | uniq -c | sed 's/^ *//')" '8 "Software\Metropolis\G17"'
expect "registry: values written"         "$(names '00417130|004171b0|00417260')" "cvolume,dialog,gamma,mp3,mvolume,rlist,rmode,shadow,sound,vvolume"
expect "registry: values read"            "$(names '00417160|004171f0|00417290')" "cvolume,dialog,gamma,mp3,mvolume,rlist,rmode,shadow,sound,src,vvolume"
# 0x4170d0 opens HKEY_CURRENT_USER (0x80000001) when its first argument is 1, else
# HKEY_LOCAL_MACHINE (0x80000002): the install folder ("src", 0x40fa10) and rlist are there.
R=$out/Decompiled/Registry.c
expect "registry: hive chosen by argument" "$(grep -c -- '-0x7ffffffe - (uint)(param_2 != 0)' "$R" | tr -d ' ')" 1
expect "registry: HKEY_LOCAL_MACHINE: src, rlist" "$(cat "$out/Decompiled/Video.c" "$R" | grep -c 'FUN_004170d0(0,s_ASoftware_Metropolis_G17' | tr -d ' ')" 2
expect "registry: HKEY_CURRENT_USER: options" "$(grep -c 'FUN_004170d0(1,s_ASoftware_Metropolis_G17' "$R" | tr -d ' ')" 1
expect "registry: without src the game stops" "$(grep -c 's_Game_not_installed' "$out/Decompiled/Video.c" | tr -d ' ')" 1
# Files the game writes: everything goes through the C runtime (fopen/fwrite) but for a
# developer tool (0x40ff70: rebuilds the data packs, creates folders, deletes files).
$P/ImportCallers.py "$out/CallGraph.json" WriteFile DeleteFile CreateDirectory SetEndOfFile FlushFileBuffers SetFileAttributes > "$logs/WriteCallers.txt"
L=$logs/WriteCallers.txt
expect "writing: game callers"            "$(grep -oE '0x[0-9a-f]+ \(game\)' $L | sort -u | paste -sd, -)" "0x40ff70 (game)"
# Saves: SaveGame\<n>.sav in the game's folder; the newest is found by its last-write time
# (FindFirstFileA + CompareFileTime in 0x412f70), so FindFirstFileA must report file times.
$P/ShowCallArguments.py "$EXE" "$out/CallGraph.json" FindFirstFileA > "$logs/FindFiles.txt"
expect "saves: newest save by file time"  "$(grep -c '(in 0x00412f70): "SaveGame\\%d.sav"' $logs/FindFiles.txt | tr -d ' ')" 1
expect "saves: CompareFileTime callers"   "$($P/ImportCallers.py "$out/CallGraph.json" CompareFileTime | grep -oE '0x[0-9a-f]+ \(game\)' | paste -sd, -)" "0x412f70 (game),0x44a130 (game)"

echo "== Phase 3 R0: the clocks the game reads (clock.rs, the deterministic clock)"
$P/ImportCallers.py "$out/CallGraph.json" GetSystemTime GetLocalTime QueryPerformance TickCount Sleep > "$logs/TimeCallers.txt"
L=$logs/TimeCallers.txt
expect "time: Windows functions imported"  "$(num $L 'RESULT imports' 'imports=[0-9]+' | cut -d= -f2)" 5
expect "time: callers"                     "$(num $L 'RESULT imports' 'game-callers=[0-9]+ library-callers=[0-9]+')" "game-callers=6 library-callers=2"
T=$out/Decompiled/Time.c
# 0x402c70 sets up the game's clock: the performance counter, or timeGetTime (winmm.dll) only
# if the counter is missing; 0x402c00 reads it (seconds = counter / frequency).
expect "time: timeGetTime only as fallback" "$(grep -c 'LoadLibraryA(s_winmm_dll' "$T" | tr -d ' ')" 1
expect "time: the game's clock reads the counter" "$(grep -c 'QueryPerformanceCounter(&local_8)' "$T" | tr -d ' ')" 1
# GetLocalTime: only for time stamps in a debug log (OutputDebugStringA, same function).
expect "time: GetLocalTime beside OutputDebugStringA" "$(grep -c 'GetLocalTime\|OutputDebugStringA(' "$T" | tr -d ' ')" 3
# GetSystemTimeAsFileTime: the C runtime's clock() (milliseconds since its start, / 10000).
expect "time: clock() from the system time" "$(grep -c 'GetSystemTimeAsFileTime(&local_c)' "$T" | tr -d ' ')" 2

echo "== Phase 3 R1: the window (user32.rs, window.rs)"
W=$out/Decompiled/Window.c
$P/ImportCallers.py "$out/CallGraph.json" USER32 GDI32 > "$logs/WindowCallers.txt"
expect "window: USER32 and GDI32 functions" "$(num $logs/WindowCallers.txt 'RESULT imports' 'imports=[0-9]+' | cut -d= -f2)" 42
# 0x401020: one window class with the window procedure 0x403da0, one window: borderless
# (WS_POPUP) the size of the screen, or 640x480 with a title bar (0xc70000) with "debug".
expect "window: window procedure"          "$(grep -c 'lpfnWndProc = FUN_00403da0' "$W" | tr -d ' ')" 1
expect "window: borderless, screen-sized"  "$(grep -c 'CreateWindowExA(0,&DAT_0051bf44,param_2,0x80000000,0,0,nWidth,nHeight' "$W" | tr -d ' ')" 1
expect "window: with a title bar (debug)"  "$(grep -c 'CreateWindowExA(0,&DAT_0051bf44,param_2,0xc70000' "$W" | tr -d ' ')" 1
# The game's loop takes every message (PeekMessageA with PM_REMOVE) and dispatches it.
expect "window: message loop"              "$(grep -c 'PeekMessageA(&local_1c,(HWND)0x0,0,0,1)' "$W" | tr -d ' ')" 2
# The main handler (0x4011b0) ignores messages until WinMain sets 0x530f40 (after the window).
expect "window: handler waits for WinMain" "$(grep -c 'if (DAT_00530f40 == 0)' "$W" | tr -d ' '),$(grep -c 'DAT_00530f40 = 1;' "$out/Decompiled/Exceptions.c" | tr -d ' ')" "1,1"
# DirectDraw: found with GetModuleHandleA("DDRAW.DLL") (not loaded: "DirectX not detected");
# DirectDrawEnumerateExA if GetProcAddress has it, else the imported DirectDrawEnumerateA.
expect "window: DirectDraw by module handle" "$(grep -c 'GetModuleHandleA(s_DDRAW_DLL' "$W" | tr -d ' ')" 1
expect "window: older enumeration as fallback" "$(grep -c 'DirectDrawEnumerateA(FUN_00438780,0)' "$W" | tr -d ' ')" 1

echo "== Phase 3 R2: how the game picks its graphics device (the driver dialog, rmode)"
D=$out/Decompiled/Device.c
# WinMain builds the device list (0x406700), then always shows the driver dialog (0x401420):
# dialog template 0x65 with the procedure 0x401730; Cancel ends the game.
expect "device: dialog right after the device list" "$(grep -A1 'FUN_00406700();' "$out/Decompiled/Exceptions.c" | grep -c 'FUN_00401420();' | tr -d ' ')" 1
expect "device: template 0x65, procedure 0x401730" "$(grep -c 'lpTemplateName = &DAT_00000065' "$D" | tr -d ' '),$(grep -c 'lpDialogFunc = FUN_00401730' "$D" | tr -d ' ')" "1,1"
expect "device: Cancel ends the game"      "$(grep -A1 'if (IVar3 != 1)' "$D" | grep -c 'FUN_00401f20(0)' | tr -d ' ')" 1
expect "device: dialog functions' callers" "$($P/ImportCallers.py "$out/CallGraph.json" DialogBox | grep -oE '^USER32.DLL![A-Za-z]+: 0x[0-9a-f]+' | paste -sd, -)" "USER32.DLL!DialogBoxIndirectParamA: 0x4389f2,USER32.DLL!DialogBoxParamA: 0x401420"
# 0x4389f2 is the DirectX SDK framework's "change device" dialog: nothing calls it.
expect "device: SDK dialog never called"   "$($P/FindReferences.py "$EXE" "$out/Functions.json" 0x4389f2 | head -1 | sed 's/^0x4389f2: //')" "stored as a value at 0 place(s), target of 0 relative call/jmp"
# Device entries are 0x10c bytes, linked by +0x6c; rmode is 0x84 bytes (read by 0x401420, 0x405470).
expect "device: entry size, rmode size"    "$(grep -c 'iVar10 = iVar5 + 0x10c;' "$D" | tr -d ' '),$(grep -c 'FUN_00417290(s_rmode_0051bfcc,local_90,0x84)' "$D" | tr -d ' ')" "1,2"
# The dialog's list box (control 1000): LB_ADDSTRING (0x180) per visible entry, LB_SELECTSTRING
# (0x18c, from the start: wParam -1) with the preselected entry, LB_GETCURSEL (0x188) on OK or a double click.
expect "device: list box messages"         "$(grep -oE 'SendDlgItemMessageA\(param_1,1000,0x[0-9a-f]+' "$D" | sed 's/.*,//' | sort | uniq -c | sed 's/^ *//' | paste -sd, -)" "1 0x180,2 0x188,1 0x18c"
expect "device: only entries with +0x68 == 0 listed" "$(grep -c 'if (\*(int \*)(lParam + 0x68) == 0)' "$D" | tr -d ' ')" 1
# The "Software Renderer" entry (0x53d538) is a copy of the entry 0x406b40(0,1) picks (640x480,
# can run in a window (+0x64), not hardware (+0x60)), put first in the list; with no such entry
# the game stops ("brak trybu graficznego 640x480").
expect "device: Software Renderer copies 0x406b40's pick" "$(grep -c 'FUN_00406b40(0,1);' "$D" | tr -d ' ')" 1
expect "device: Software Renderer first"   "$(grep -c '_DAT_0053d5a4 = (int)DAT_0054b140;' "$D" | tr -d ' '),$(grep -c 'DAT_0054b140 = &DAT_0053d538;' "$D" | tr -d ' ')" "1,1"
expect "device: no fitting device stops the game" "$(grep -c 'FUN_00401f20(s_brak_trybu_graficznego_640x480' "$D" | tr -d ' ')" 1
# OK saves the choice as rmode with full screen on (+0x70 = 1); 0x405470 (from 0x40fa10) reads
# it back and 0x406e10 sets the Software Renderer flag 0x54b150 from the chosen entry.
expect "device: rmode saved, full screen on" "$(grep -c 'uStack_20 = 1;' "$D" | tr -d ' ')" 1
# The enumeration (ddraw.rs answers it): per Direct3D device 0x438400 skips the Null device, takes
# software devices only on the primary driver, and marks "can draw in a window" (+0x140) when the
# driver can (DDCAPS2_CANRENDERWINDOWED 0x80000, also needed by 0x4387a0) and a mode has the
# desktop's bit depth; 0x438650 keeps a 16-bit mode only if the device renders 16 bits (DDBD_16
# 0x400) and prefers 640x480x16.
expect "device: Null device skipped"       "$(grep -c 'piVar5 = &DAT_00513998;' "$D" | tr -d ' ')" 1
expect "device: software only on the primary driver" "$(grep -c 'if ((\*(int \*)(param_6 + 0x10) != 0) && (uVar4 == 0))' "$D" | tr -d ' ')" 1
expect "device: draws in a window needs DDCAPS2_CANRENDERWINDOWED" "$(grep -c '0x80000) != 0' "$D" | tr -d ' ')" 2
expect "device: 16-bit modes need DDBD_16" "$(grep -c 'if ((uVar1 & 0x400) == 0)' "$D" | tr -d ' ')" 1
expect "device: 640x480x16 preferred"      "$(grep -c 'if (((param_1\[3\] == 0x280) && (param_1\[2\] == 0x1e0)) && (param_1\[0x15\] == 0x10))' "$D" | tr -d ' ')" 1
expect "device: flag 0x54b150 from the choice" "$(grep -c 'DAT_0054b150 = (uint)(DAT_0054b144 == &DAT_0053d538);' "$D" | tr -d ' ')" 1

echo "== Phase 3 R2/R4: Miles Sound System (miles.rs: no sound until R4)"
$P/ImportCallers.py "$out/CallGraph.json" MSS32 > "$logs/MilesCallers.txt"
L=$logs/MilesCallers.txt
expect "sound: Miles functions and callers" "$(num $L 'RESULT imports' 'imports=[0-9]+ game-callers=[0-9]+')" "imports=8 game-callers=18"
# Started twice (0x40fa10 at startup, 0x45d620 after a video): digital, no MIDI, 44.1 kHz,
# 16 bits, stereo; the result becomes the sound flag 0x54c47c.
expect "sound: startup 44.1 kHz, 16-bit, stereo" "$(cat "$out/Decompiled/Video.c" "$out/Decompiled/VideoPlay.c" | grep -c '_AIL_quick_startup_20(1,0,0xac44,0x10,2);' | tr -d ' ')" 2
expect "sound: the result is the sound flag" "$(cat "$out/Decompiled/Video.c" "$out/Decompiled/VideoPlay.c" | grep -c 'DAT_0054c47c = (uint)(iVar[0-9] != 0);' | tr -d ' ')" 2
# Sounds are loaded (the only source of sound handles) only by three functions, and all three
# read the flag first; every other Miles call takes a handle (Decompiled/Sound.c).
expect "sound: loaders"                    "$(grep -oE 'AIL_quick_load_mem@8: .*' $L | grep -oE '0x[0-9a-f]+' | paste -sd, -)" "0x40eed0,0x40f180,0x450340"
expect "sound: loaders read the flag"      "$($P/FindReferences.py "$EXE" "$out/Functions.json" 0x54c47c | grep -cE 'function 0x00(40eed0|40f180|450340)' | tr -d ' ')" 3
expect "sound: no flag, no load"           "$(grep -c 'if (DAT_0054c47c == 0) {' "$out/Decompiled/Sound.c" | tr -d ' '),$(grep -c 'if (DAT_0054c47c != 0) {' "$out/Decompiled/Sound.c" | tr -d ' ')" "3,1"

echo "== Phase 3 R2: the renderer's DirectDraw and Direct3D setup"
RS=$out/Decompiled/RendererSetup.c
$P/Callers.py "$out/CallGraph.json" 0x437740 0x4377b0 > "$logs/RendererSetup.txt"
objdump -d --start-address=0x406ec0 --stop-address=0x406f10 --x86-asm-syntax=intel "$EXE" > "$logs/RendererSetupCall.txt"
objdump -d --start-address=0x437880 --stop-address=0x4378c0 --x86-asm-syntax=intel "$EXE" > "$logs/RendererCooperativeLevel.txt"
L=$logs/RendererSetup.txt
# 0x406e10 (applies the chosen device) calls the setup 0x437740 twice: the second time after
# 0x406b40 picked another device, if the first failed.
expect "renderer: setup called from"       "$(grep 'RESULT 0x00437740 callers' $L | sed 's/.*callers: //')" "0x00406e10 at 0x00406f06, 0x00406e10 at 0x00406f4a"
# Its steps, in order: DirectDraw and the cooperative level (0x437830), Direct3D and its device
# search (0x4378d0), the surfaces (0x437a60), the Z-buffer (0x437d80), the Direct3D device
# (0x437e40), the viewport (0x437eb0).
expect "renderer: setup steps in order"    "$(grep 'RESULT 0x004377b0 calls' $L | sed 's/.*calls: //')" \
    "0x00437830 at 0x004377bf, 0x004378d0 at 0x004377d4, 0x00437a60 at 0x004377e5, 0x00437d80 at 0x00437801, 0x00437e40 at 0x0043780d, 0x00437eb0 at 0x00437818"
# The flags 0x406e10 passes (in ebp): 6 in a window, 7 full screen (bit 1 full screen, bit 2: the
# primary surface isn't a 3D target, bit 4 a Z-buffer).
expect "renderer: flags 6 (window), 7 (full screen)" "$(grep -oE 'mov[[:space:]]+ebp, 0x[0-9a-f]+' "$logs/RendererSetupCall.txt" | grep -oE '0x[0-9a-f]+' | paste -sd, -)" "0x6,0x7"
expect "renderer: Z-buffer only with flag 4" "$(grep -c '((param_4 & 4) != 0) && (uVar1 = FUN_00437d80()' "$RS" | tr -d ' ')" 1
# Cooperative level: full screen DDSCL_EXCLUSIVE|DDSCL_ALLOWREBOOT|DDSCL_FULLSCREEN (0x13), else
# DDSCL_NORMAL (8); both with DDSCL_FPUSETUP (0x800, "or ch, 0x8") unless flag 0x10, which
# 0x406e10 never passes. The cleanup (0x437680) goes back to DDSCL_NORMAL.
expect "renderer: cooperative levels"      "$(grep -oE 'mov[[:space:]]+ecx, 0x(8|13)$|or[[:space:]]+ch, 0x8' "$logs/RendererCooperativeLevel.txt" | sed -E 's/[[:space:]]+/ /' | paste -sd, -)" "mov ecx, 0x8,mov ecx, 0x13,or ch, 0x8"
expect "renderer: cleanup back to normal"  "$(grep -c '(\*\*(code \*\*)(\*piVar1 + 0x50))(piVar1,\*param_1,8);' "$RS" | tr -d ' ')" 1
# Surfaces: full screen calls SetDisplayMode (IDirectDraw4 method 0x54) with the mode's size;
# in a window the client area is clamped to 640x480 and a clipper ties the primary to the window.
expect "renderer: full screen sets the display mode" "$(grep -c '+ 0x54))((int \*)param_1\[0x12\],param_1\[10\]);' "$RS" | tr -d ' ')" 1
expect "renderer: window clamped to 640x480" "$(grep -c 'if (0x280 < (int)param_1\[10\])' "$RS" | tr -d ' '),$(grep -c 'if (0x1e0 < (int)param_1\[0xb\])' "$RS" | tr -d ' ')" "1,1"
# The Direct3D device needs more than 8 bits per pixel (GetDisplayMode), and the Z-buffer format
# callback (0x437a20, from EnumZBufferFormats) takes the first 16-bit format.
expect "renderer: more than 8 bits per pixel" "$(grep -c 'if (uStack_30 < 9)' "$RS" | tr -d ' ')" 1
expect "renderer: 16-bit Z-buffer"         "$(grep -c 'if (param_1\[3\] == 0x10)' "$RS" | tr -d ' ')" 1

echo "== Phase 3 R5: the video player's DirectShow calls"
VS=$out/Decompiled/VideoStream.c
VP=$out/Decompiled/Video.c
$P/ShowGuids.py "$EXE" 0x514da8 0x514db8 0x514dc8 0x514dd8 0x514de8 > "$logs/VideoGuids.txt"
expect "video: the five GUIDs"             "$(grep -oE '[A-Za-z_]+$' "$logs/VideoGuids.txt" | paste -sd, -)" \
    "MSPID_PrimaryAudio,MSPID_PrimaryVideo,CLSID_AMMultiMediaStream,IID_IAMMultiMediaStream,IID_IDirectDrawMediaStream"
# create_video_stream (0x436940): DirectShow's multimedia stream (CoCreateInstance), Initialize
# (0x30: for reading, no flags, its own graph), a video stream on the renderer's DirectDraw
# (AddMediaStream 0x3c, MSPID_PrimaryVideo), an audio stream with the default sound renderer
# (flag AMMSF_ADDDEFAULTRENDERER 1, MSPID_PrimaryAudio), then OpenFile (0x40) with the path.
expect "video: the multimedia stream object" "$(grep -c 'CoCreateInstance((IID \*)&DAT_00514dc8,(LPUNKNOWN)0x0,1,(IID \*)&DAT_00514dd8' "$VS" | tr -d ' ')" 1
expect "video: Initialize, video, audio, open" "$(grep -c '+ 0x30))(param_3,0,0,0);' "$VS" | tr -d ' '),$(grep -c '+ 0x3c))(param_3,param_2,&DAT_00514db8,0,0);' "$VS" | tr -d ' '),$(grep -c '+ 0x3c))(param_3,0,&DAT_00514da8,1,0);' "$VS" | tr -d ' '),$(grep -c '+ 0x40))(param_3,&local_228,0);' "$VS" | tr -d ' ')" "1,1,1,1"
# play_video (0x436ae0): the video stream (GetMediaStream 0x10), its IDirectDrawMediaStream, a
# sample with a surface DirectShow makes itself (CreateSample 0x34: no surface, no rect, flag 1),
# the sample's surface (GetSurface 0x20), then run (SetState 0x1c, 1). Per tick: Update (0x18,
# SSUPDATE_CONTINUOUS 2), GetTime (0x20), the end when the time reaches the duration
# (GetDuration 0x24); the surface is read with Lock (IDirectDrawSurface method 0x64: a
# DDSURFACEDESC of 0x6c bytes, DDLOCK_WAIT | DDLOCK_READONLY 0x11) and Unlock (0x80).
expect "video: sample with its own surface" "$(grep -c '+ 0x34))(local_3c,0,0,1,&local_24);' "$VP" | tr -d ' '),$(grep -c '+ 0x20))(local_24,&local_30,local_18c);' "$VP" | tr -d ' ')" "1,1"
expect "video: run, update, time, duration" "$(grep -c '+ 0x1c))(local_18,1);' "$VP" | tr -d ' '),$(grep -c '+ 0x18))(local_24,2,0,0,0);' "$VP" | tr -d ' '),$(grep -c '+ 0x20))(local_18,&local_60);' "$VP" | tr -d ' '),$(grep -c '+ 0x24))(local_18,&local_70);' "$VP" | tr -d ' ')" "1,1,1,1"
expect "video: surface read with Lock, Unlock" "$(grep -c '(local_30,0,local_dc,0x11,0);' "$VP" | tr -d ' '),$(grep -c 'local_dc\[0\] = 0x6c;' "$VP" | tr -d ' '),$(grep -c '+ 0x80))(local_30,0);' "$VP" | tr -d ' ')" "1,1,1"

echo "== Phase 3: the main menu (Direct3D calls with the Software Renderer)"
MN=$out/Decompiled/Menu.c
# draw_screen (0x405e10) draws the screen 0x53d0c8 says; 3 is the main menu (draw_main_menu,
# 0x416330), which loads the lens flare's four textures.
expect "menu: drawn by screen 3"           "$(grep -A2 '  case 3:' "$MN" | grep -c 'FUN_00416330();' | tr -d ' ')" 1
expect "menu: the lens flare's textures"   "$(grep -oE 's_(MenuFlare|white_circle|lens|lens2)_3df' "$MN" | LC_ALL=C sort -u | paste -sd, -)" "s_MenuFlare_3df,s_lens2_3df,s_lens_3df,s_white_circle_3df"
# set_texture_wrap (0x40a400) calls SetRenderState (0x58) without asking whether the Software
# Renderer draws: TEXTUREADDRESSU/V (0x2c, 0x2d) clamp (3) or wrap (1). So the device must answer
# it even then.
expect "menu: texture addressing set unguarded" "$(sed -n '/FUN_0040a400 @/,/^}/p' "$MN" | grep -cE '\+ 0x58\)\)\(\*\(int \*\*\)\(DAT_0054b138 \+ 0x40\),0x2[cd],[13]\);' | tr -d ' '),$(sed -n '/FUN_0040a400 @/,/^}/p' "$MN" | grep -c 'DAT_0054b150' | tr -d ' ')" "4,0"
# begin_frame (0x407e80): BeginScene (0x24) for Direct3D, else lock_render_target (0x407f50);
# draw_sprite (0x40c0d0): DrawPrimitive (0x70, a fan of 4 vertices) for Direct3D, else two
# triangles of the game's own rasterizer (draw_triangle_spans, 0x43ca40).
expect "menu: Software Renderer draws itself" "$(sed -n '/FUN_00407e80 @/,/^}/p' "$MN" | grep -c '+ 0x24))' | tr -d ' '),$(sed -n '/FUN_0040c0d0 @/,/^}/p' "$MN" | grep -c '+ 0x70))' | tr -d ' '),$(sed -n '/FUN_0040c0d0 @/,/^}/p' "$MN" | grep -c 'FUN_0043ca40(&local_80' | tr -d ' ')" "1,1,2"

echo "== Phase 3: mouse and keyboard (window messages only)"
IN=$out/Decompiled/Input.c
# init_input (0x404be0) adds input_message_handler (0x404110) to the window procedure's handler
# list (add_message_handler, 0x403c60). The handler takes keyboard messages 0x100-0x102 and
# 0x104-0x105 and mouse messages 0x200-0x209 into the game's input queue (message, wParam,
# lParam: 12 bytes each), only while the game is active (WM_ACTIVATEAPP 0x1c).
expect "input: handler registered"         "$(grep -c 'FUN_00403c60(FUN_00404110);' "$IN" | tr -d ' ')" 1
expect "input: messages taken"             "$(grep -c 'if (param_3 < 0x106)' "$IN" | tr -d ' '),$(grep -c 'if (0x102 < param_3)' "$IN" | tr -d ' '),$(grep -c 'if (0x209 < param_3)' "$IN" | tr -d ' '),$(grep -c 'DAT_00535894 \* 0xc) = param_3;' "$IN" | tr -d ' ')" "1,1,1,1"
# init_key_names (0x404c10): the key table at 0x535124 is indexed by scan code (+0x100 for
# extended keys): F1 (scan code 0x3b) is key 1, right Alt (0x38, extended) key 0x15.
expect "input: keys by scan code"          "$(grep -c 'DAT_0053515f = 1;' "$IN" | tr -d ' '),$(grep -c 'DAT_0053525c = 0x15;' "$IN" | tr -d ' ')" "1,1"
# The only other input functions: GetAsyncKeyState (one caller) and GetCursorPos (two).
expect "input: other input functions' callers" "$($P/ImportCallers.py "$out/CallGraph.json" GetAsyncKeyState GetCursorPos | grep -oE '^USER32.DLL![A-Za-z]+: .*' | paste -sd';' -)" "USER32.DLL!GetAsyncKeyState: 0x4205b0 (game);USER32.DLL!GetCursorPos: 0x406e10 (game), 0x493090 (game)"

echo "== Phase 3: the loading screen's thread (CreateThread, ExitThread, Sleep)"
TH=$out/Decompiled/Threads.c
# The game's only thread functions, each used by the loading animation alone:
# start_loading_animation (0x410ef0) starts loading_animation_thread (0x410f50), which draws a
# picture every 20 ms until stop_loading_animation (0x4110a0) sets its flag; the threads share
# only flags and Sleep (no locks or waits are imported).
expect "threads: callers"                  "$($P/ImportCallers.py "$out/CallGraph.json" CreateThread ExitThread Sleep | grep -oE '^KERNEL32.DLL![A-Za-z]+: .*' | paste -sd';' -)" "KERNEL32.DLL!CreateThread: 0x410ef0 (game);KERNEL32.DLL!ExitThread: 0x410f50 (game);KERNEL32.DLL!Sleep: 0x410ef0 (game), 0x410f50 (game), 0x4110a0 (game)"
expect "threads: start, every 20 ms, exit" "$(grep -c 'CreateThread((LPSECURITY_ATTRIBUTES)0x0,0x10000,FUN_00410f50,(LPVOID)0x0,0,&local_4);' "$TH" | tr -d ' '),$(grep -c 'Sleep(0x14);' "$TH" | tr -d ' '),$(grep -c 'ExitThread(0);' "$TH" | tr -d ' ')" "1,1,1"
# free_all_textures (0x40a330) calls IDirect3D3::EvictManagedTextures (method 0x2c) and empties
# the 512 texture slots from 0x54a6cc to 0x54aecc.
expect "textures: evicted, slots freed"    "$(grep -c '(\*\*(code \*\*)(\*piVar3 + 0x2c))(piVar3);' "$TH" | tr -d ' '),$(grep -c 'while ((int)piVar3 < 0x54aecc);' "$TH" | tr -d ' ')" "1,1"

echo "== Phase 3: sound (Miles' quick API with real sound, miles.rs)"
SN=$out/Decompiled/Sound.c
PS=$out/Decompiled/PositionalSound.c
# Miles' status numbers: sound_is_playing (0x4504b0) takes 3 as playing, and
# positional_sound_update (0x432720) stops a sound once it no longer plays; so 1 is done,
# 2 loaded, 3 playing (miles.rs).
expect "sound: 3 means playing"            "$(sed -n '/FUN_004504b0 @/,/^}/p' "$SN" | grep -c 'return iVar1 == 3;' | tr -d ' '),$(sed -n '/FUN_00432720 @/,/^}/p' "$PS" | grep -c 'FUN_00432570();' | tr -d ' ')" "1,1"
# The files: effects are "%s.wav" (positional_sound_start, 0x4325b0), music "%s.mp3"
# (load_music, 0x40eed0).
expect "sound: effects WAV, music MP3"     "$(grep -c 's__s_wav_0051f964' "$PS" | tr -d ' '),$(sed -n '/FUN_0040eed0 @/,/^}/p' "$SN" | grep -c 's__s_mp3_0051cb28' | tr -d ' ')" "1,1"

echo "== Our names for the game's functions (the bridge's #[game_function] declarations, Source/Bridge/src)"
$P/CheckFunctionNames.py Source/Bridge/src "$out/Functions.json" > "$logs/FunctionNames.txt"
L=$logs/FunctionNames.txt
expect "function names: well-formed, real, unique, sorted" "$(num $L 'RESULT names' 'problems=[0-9]+')" "problems=0"
expect "function names: named, sure, guessed" "$(num $L 'RESULT names' 'names=[0-9]+ sure=[0-9]+ guess=[0-9]+')" "names=642 sure=432 guess=210"

echo "== Phase 3: the game's videos (AsfInfo.py: streams in the ASF headers)"
$P/AsfInfo.py "$(dirname "$EXE")"/avi/*.asf > "$logs/Videos.txt"
L=$logs/Videos.txt
expect "videos: files"                     "$(grep -c '^RESULT ' $L | tr -d ' ')" 15
expect "videos: kinds"                     "$(grep '^RESULT ' $L | sed 's/^RESULT [^:]*: //' | sed -E 's/ [0-9]+x[0-9]+$//' | sort | uniq -c | sed 's/^ *//' | paste -sd, -)" "1 audio MP3 2ch 44100Hz; video MPG4,14 audio WMA v1 2ch 44100Hz; video MP43"
expect "videos: frame sizes"               "$(grep -E '^  stream [0-9]+: video ' $L | awk '{print $5}' | sort | uniq -c | sed 's/^ *//' | paste -sd, -)" "1 480x256,13 640x180,1 640x320"
# One DirectShow player (0x436ae0), called only from 0x45d620; it plays a video to its end
# or until a key (its own loop), copying each frame from a DirectDraw surface.
expect "videos: one player, one caller"    "$($P/FindReferences.py "$EXE" "$out/Functions.json" 0x436ae0 | sed -n 2p | sed 's/^ *//')" "call/jmp at 0x45d718 (function 0x0045d620)"
expect "videos: callers of 0x45d620"       "$($P/FindReferences.py "$EXE" "$out/Functions.json" 0x45d620 | grep -oE 'function 0x[0-9a-f]+' | sort -u | sed 's/function //' | paste -sd, -)" "0x0040fa10,0x00413380,0x004763f0,0x004c2120"

echo "== Step 13: video player, unresolved jumps"
$P/FindReferences.py "$EXE" "$out/Functions.json" 0x45d240 > "$logs/Step13AviPlayer.txt"
expect "AVI player references"         "$(num $logs/Step13AviPlayer.txt '^0x45d240' 'at [0-9]+ place.*of [0-9]+' | grep -oE '[0-9]+' | paste -sd+ - | bc)" 0

echo "== Step 14: how C++ exceptions are used"
$P/ExceptionUsage.py "$EXE" "$out/Functions.json" "$out/CallGraph.json" > "$logs/Step14Exceptions.txt"
L=$logs/Step14Exceptions.txt
expect "throw sites"                   "$(num $L 'RESULT throw-sites' 'throw-sites=[0-9]+' | grep -oE '[0-9]+')" 35
expect "throw sites: Exception"        "$(num $L 'RESULT throw-sites' 'AVException@@=[0-9]+' | grep -oE '[0-9]+$')" 18
expect "throw sites: MeshTemplate"     "$(num $L 'RESULT throw-sites' 'MeshTemplate@@=[0-9]+' | grep -oE '[0-9]+$')" 11
expect "throw sites: rethrow"          "$(num $L 'RESULT throw-sites' 'rethrow=[0-9]+' | grep -oE '[0-9]+')" 6
expect "functions with try"            "$(num $L 'RESULT functions-with-try' 'try=[0-9]+' | grep -oE '[0-9]+')" 25
expect "catch handlers"                "$(num $L 'RESULT functions-with-try' 'handlers=[0-9]+' | grep -oE '[0-9]+')" 29
expect "catch(...) handlers"           "$(grep -c 'catch(\.\.\.)' $L | tr -d ' ')" 0
expect "handlers that resume"          "$(num $L 'RESULT handlers' 'resumes=[0-9]+' | grep -oE '[0-9]+')" 21
expect "handlers that throw on"        "$(num $L 'RESULT handlers' 'throws-on=[0-9]+' | grep -oE '[0-9]+')" 8
expect "WinMain (0x4012a0) catches"    "$(grep -c '^stub 0x503ef0 ' $L | tr -d ' ')" 2

echo "== Exceptions.json for the recompiler (milestone M5): functions with try blocks, the continuation jump"
$P/ExportExceptions.py "$EXE" "$out/Functions.json" "$out/Exceptions.json" > "$logs/ExportExceptions.txt"
L=$logs/ExportExceptions.txt
expect "exceptions: functions with try" "$(num $L 'RESULT try-functions' 'try-functions=[0-9]+' | grep -oE '[0-9]+')" 25
expect "exceptions: catch handlers"    "$(num $L 'RESULT try-functions' 'handlers=[0-9]+' | grep -oE '[0-9]+')" 29
expect "exceptions: stubs without one owner" "$(num $L 'RESULT try-functions' 'problems=[0-9]+' | grep -oE '[0-9]+')" 0
expect "exceptions: WinMain has a try"  "$(grep -c '^function 0x4012a0: ' $L | tr -d ' ')" 1
expect "exceptions: continuation jump" "$(grep 'RESULT continuation-jumps' $L | cut -d= -f2)" 0x004f62ae
expect "exceptions: FuncInfo tables found" "$(num $L 'RESULT funcinfos' 'funcinfos=[0-9]+' | grep -oE '[0-9]+')" 373
expect "exceptions: cleanup actions"    "$(num $L 'RESULT funcinfos' 'cleanup-actions=[0-9]+' | grep -oE '[0-9]+')" 549
expect "exceptions: cleanup actions not functions" "$(num $L 'RESULT funcinfos' 'inside=[0-9]+ none=[0-9]+' | grep -oE '[0-9]+' | paste -sd+ - | bc)" 0

echo "== Before WinMain (milestone M7): C runtime startup and static initializers, Windows functions they reach"
$P/StartupPath.py "$EXE" "$out/Functions.json" "$out/CallGraph.json" > "$logs/StartupPath.txt"
L=$logs/StartupPath.txt
expect "startup: entry point calls WinMain" "$(grep -c '^entry point 0x4f6676 .*called from it: True' $L | tr -d ' ')" 1
expect "startup: C runtime functions"   "$(num $L 'RESULT crt' 'functions=[0-9]+' | grep -oE '[0-9]+')" 59
expect "startup: C runtime imports"     "$(num $L 'RESULT crt' 'imports=[0-9]+' | grep -oE '[0-9]+')" 33
expect "startup: initializer imports"   "$(num $L 'RESULT initializers' 'imports=[0-9]+' | grep -oE '[0-9]+')" 38
expect "startup: imports before WinMain" "$(num $L 'RESULT before-winmain' 'imports=[0-9]+' | grep -oE '[0-9]+')" 50

echo "== Code copied into .data and run there: routines, patches, calls (analyzer code-copies)"
$AN code-copies "$EXE" "$out/Functions.json" > "$logs/CodeCopies.txt"
L=$logs/CodeCopies.txt
expect "code copies: copies"             "$(num $L 'RESULT copies' 'copies=[0-9]+' | grep -oE '[0-9]+')" 20
expect "code copies: copying functions"  "$(num $L 'RESULT copies' 'copying-functions=[0-9]+' | grep -oE '[0-9]+')" 3
expect "code copies: patched"            "$(num $L 'RESULT copies' 'patched=[0-9]+' | grep -oE '[0-9]+')" 20
expect "code copies: called"             "$(num $L 'RESULT copies' 'called=[0-9]+' | grep -oE '[0-9]+')" 20
expect "code copies: instructions"       "$(num $L 'RESULT copies' 'instructions=[0-9]+' | grep -oE '[0-9]+')" 1891
expect "code copies: patches"            "$(num $L 'RESULT patches' 'patches=[0-9]+' | grep -oE '[0-9]+')" 147
expect "code copies: ModRM patches"      "$(num $L 'RESULT patches' 'modrm-patches=[0-9]+' | grep -oE '[0-9]+')" 12
expect "code copies: opcode patches"     "$(num $L 'RESULT patches' 'opcode-patches=[0-9]+' | grep -oE '[0-9]+')" 4
expect "code copies: jumps leaving a routine" "$(num $L 'RESULT patches' 'leaving-jumps=[0-9]+' | grep -oE '[0-9]+')" 0
expect "code copies: immediate patches"  "$(grep -c 'immediate of' $L | tr -d ' ')" 58
expect "code copies: displacement patches" "$(grep -c 'displacement of' $L | tr -d ' ')" 73

echo "== Widescreen: where the code assumes a 640x480 screen (FindScreenSize.py, on the recompiler's output)"
if [ -d Build/Generated ]; then
    $P/FindScreenSize.py Build/Generated "$logs/ScreenSize.txt" > "$logs/ScreenSize.out"
    L=$logs/ScreenSize.out
    expect "screen size: functions"          "$(num $L 'RESULT' 'functions=[0-9]+' | grep -oE '[0-9]+')" 72
    expect "screen size: instructions"       "$(num $L 'RESULT' 'instructions=[0-9]+' | grep -oE '[0-9]+')" 271
    expect "screen size: view centre writers" "$(num $L 'RESULT' 'view-centre-writers=[0-9]+' | grep -oE '[0-9]+')" 4
    expect "screen size: renderer size reads" "$(num $L 'RESULT' 'renderer-size-reads=[0-9]+' | grep -oE '[0-9]+')" 12
    expect "screen size: renderer size functions" "$(num $L 'RESULT' 'renderer-size-functions=[0-9]+' | grep -oE '[0-9]+')" 9
    expect "screen size: camera code with 320/240" "$(num $L 'RESULT' 'camera-centring=[0-9]+' | grep -oE '[0-9]+')" 5
    # The interface (Runtime/Widescreen.md, "The battle panel").
    $P/ListCalls.py 004b1d50 > "$logs/PanelDrawCalls.txt"
    expect "interface: battle_panel_draw's calls" "$(num "$logs/PanelDrawCalls.txt" 'RESULT' 'calls=[0-9]+' | grep -oE '[0-9]+')" 34
    $P/FindCallers.py 004b1d50 > "$logs/PanelDrawCallers.txt"
    expect "interface: callers of battle_panel_draw" "$(grep -c 'called by' "$logs/PanelDrawCallers.txt" | tr -d ' ')" 14
else
    skip "screen size and interface" 8 "no Build/Generated (run Source/Build.sh)"
fi
# The battle summary (Runtime/Widescreen.md, "Screen texts and boxes"): the victory mode's vtable (its
# update plays "victory") and the summary's (its start).
$P/FindVTable.py 0x004548f0 > "$logs/VictoryVTable.txt"
expect "battle summary: the victory mode's vtable" "$(grep -oE '^vtable 0x[0-9a-f]+' "$logs/VictoryVTable.txt" | paste -sd, -)" "vtable 0x00508d34"
$P/FindVTable.py 0x00451d70 > "$logs/SummaryVTable.txt"
expect "battle summary: the summary mode's vtable" "$(grep -oE '^vtable 0x[0-9a-f]+' "$logs/SummaryVTable.txt" | paste -sd, -)" "vtable 0x00508c40"
# The location's modes: vtables (+4 update, +8 draw) holding the draws that call the panel.
$P/FindPointers.py 4526a0 450900 456c60 457970 459b40 4b3330 4585c0 > "$logs/ModeDraws.txt"
expect "interface: mode draws found in vtables" "$(num "$logs/ModeDraws.txt" 'RESULT' 'found=[0-9]+' | grep -oE '[0-9]+')" 7
$P/BattleImages.py > "$logs/BattleImages.txt"
L=$logs/BattleImages.txt
expect "battles: background pictures"     "$(num $L 'RESULT' 'battles=[0-9]+' | grep -oE '[0-9]+')" 44
expect "battles: wider than 640"          "$(num $L 'RESULT' 'wider-than-640=[0-9]+' | grep -oE '=[0-9]+' | tr -d =)" 34
expect "battles: exactly 640 wide"        "$(num $L 'RESULT' 'exactly-640=[0-9]+' | grep -oE '=[0-9]+' | tr -d =)" 10
expect "battles: size not read"           "$(num $L 'RESULT' 'unknown=[0-9]+' | grep -oE '[0-9]+')" 0
# The weapons' and attacks' classes (render/mist/attacks.rs: how each moves the ground mist).
$P/AttackKinds.py > "$logs/AttackKinds.txt"
expect "attack kinds: templates and classes"  "$(grep '^RESULT' "$logs/AttackKinds.txt")" "RESULT templates=91 classes=71"
expect "attack kinds: the shotgun, the grenade, the barrel" "$(grep -cE '^14 cw_shotgun.s$|^11 cw_explosives.s cw_grenade.s$|^17 wp_barrel_explode.ss$' "$logs/AttackKinds.txt" | tr -d ' ')" 3
# The sounds of the death animations (render/mist/falls.rs: when a body hits the ground).
$P/DeathSounds.py > "$logs/DeathSounds.txt"
expect "death sounds: which have a fall's" "$(grep '^RESULT' "$logs/DeathSounds.txt")" "RESULT deaths=44 with-fall=34 silent=@#judgebslave,cripple,incubus,lucy,madsingingmutant,mess2,needle,sister,smokepilot,smokestrzelec"
# Idle animations the scripts name and the models lack (Runtime/Motion.md).
$P/MissingIdles.py > "$logs/MissingIdles.txt"
expect "idle animations: scripts naming missing ones" "$(grep -oE 'short=[0-9]+' "$logs/MissingIdles.txt")" "short=17"
expect "idle animations: Jet Elmer's missing picks" "$(grep 'act_jetelmer' "$logs/MissingIdles.txt" | grep -oE '[0-9]+% start nothing')" "60% start nothing"
# The game's content and what is cut (Datamine.md).
$P/GameContent.py > "$logs/GameContent.txt"
L=$logs/GameContent.txt
res() { grep '^RESULT' $L | grep -oE "(^| )$1=[0-9]+" | grep -oE '[0-9]+$'; }
expect "content: item templates"            "$(res templates)" 65
expect "content: weapon templates"          "$(res weapons)" 38
expect "content: weapons never created"     "$(res unused-weapons)" 9
expect "content: other items never created" "$(res unused-items)" 3
expect "content: never created, with model and picture" "$(res unused-complete)" 9
expect "content: item templates in the exe" "$(res exe-item-templates)" 0
expect "content: ammo only as empty stacks" "$(res orphan-ammo)" 2
expect "content: revolver and flare ammo, 7 empty stacks each" "$(grep -cE '^\| `ca_(flares|revolverammo)\.s` \| [^|]+ \| 7 \|.*only empty stacks' $L | tr -d ' ')" 2
expect "content: locations"                 "$(res locations)" 23
expect "content: battles"                   "$(res battles)" 44
expect "content: locations nothing loads"   "$(res unloaded-locations)" 0
expect "content: battles nothing live starts" "$(res cut-battles)" 0
expect "content: boss battles (bossmonsterLevel)" "$(res boss-battles)" 10
expect "content: fighter templates"         "$(res fighter-templates)" 45
expect "content: fighters never placed"     "$(res cut-fighters)" 3
expect "content: fighters made by the engine" "$(res engine-fighters)" 3
expect "content: attack templates"          "$(res attacks)" 53
expect "content: attacks never given"       "$(res cut-attacks)" 2
expect "content: dialogues"                 "$(res dialogues)" 85
expect "content: dialogues never shown"     "$(res unused-dialogues)" 2
expect "content: dialogues partly shown"    "$(res partly-unused-dialogues)" 3
expect "content: dialogue pages never shown" "$(res unused-pages)" 14
expect "content: dialogues named but missing" "$(res missing-dialogues)" 0
expect "content: scriptlets never started"  "$(res dead-scriptlets)" 11

echo "== The healing items and the heroes' ids (HealingItems.py; walk_heal.rs, Runtime/Items.md \"Healing items\")"
$P/HealingItems.py > "$logs/HealingItems.txt"
L=$logs/HealingItems.txt
expect "healing items: id=value" "$(grep '^item' $L | sed -E 's/item id=([0-9]+) hp=([0-9]+).*/\1=\2/' | paste -sd, -)" "72=30,71=35,1042=40,1043=100,69=20,1044=0,1045=50,83=10,1047=10,1048=80,1049=120"
expect "heroes: MacFadden's id (0x18)" "$(grep -o 'hero id=[0-9]* .*macfadden.hro' $L | grep -oE 'id=[0-9]+')" "id=24"

echo "== The enemies' health in a normal battle (BattleHealth.py; dynamic_loot.rs, Runtime/Items.md \"Dynamic loot\")"
$P/BattleHealth.py > "$logs/BattleHealth.txt"
expect "normal battles: part=average health" "$(grep '^RESULT' "$logs/BattleHealth.txt" | sed -E 's/RESULT ([0-9]+) .* average ([0-9]+)/\1=\2/' | paste -sd, -)" "01=214,02=190,03=349,04=392,05=400"
$P/LootBalance.py > "$logs/LootBalance.txt"
expect "loot model: firepower/healing given, percent" "$(grep '^RESULT' "$logs/LootBalance.txt" | grep -v original | sed -E 's/RESULT (.)[a-z]+ (..)[a-z]+ /\1-\2=/' | paste -sd, -)" "e-th=78/77,e-ty=96/87,e-wa=128/115,e-lo=130/115,n-th=66/57,n-ty=86/80,n-wa=103/97,n-lo=107/97,h-th=58/50,h-ty=79/72,h-wa=99/90,h-lo=103/90"
$P/ChestLists.py > "$logs/ChestLists.txt"
expect "chests' lists fit a line of a save" "$(grep '^RESULT' "$logs/ChestLists.txt" | cut -d' ' -f2-)" "rows 150 longest 127 problems 0"

expect_summary "RunReports"

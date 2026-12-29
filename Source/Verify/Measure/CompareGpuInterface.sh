#!/bin/bash
# Checks the interface drawn on the GPU (render/pictures.rs): each case is run (Metal,
# deterministic, background) with --check-interface-lock, and the pictures the window shows
# (`--save-screens`' `_shown`, else the twin's `_full`) are compared (DiffBmp.py, threshold 40)
# with the reference pictures a run with --save kept (Build/Repro/GpuInterfaceReference/<case>/:
# save them with a build known to be right, before a change to the interface's drawing; runs are
# deterministic, so an unchanged picture matches). Prints, per case, the number of pictures, the largest "darker +
# brighter" pixel count and the frame it is at, and the pixels the unread pictures were written
# all the same (`interface lock` lines: drawings the window leaves out; 0 expected), and the
# pictures the window upscaled, in all and in the run's last 200 frames (`picture upscaled`
# lines between `bridge: timing` lines; 0 in steady frames). Pictures in
# Build/Repro/GpuInterfaceCompare/<case>/new/, differences in diff_*.png beside them.
# Usage: Source/Verify/Measure/CompareGpuInterface.sh [--save] [case ...]
#   cases: attack-cards (the targets' cards and the panel's bars, ReproBattle.sh), item-list,
#   level-up, game-blit and sharp (attack-cards with the game's own background blit,
#   --no-upscale-whole-map or --filter sharp: the next frame's background is painted only where
#   the interface pass left memory marked; a miss keeps old 3D frames, hundreds of thousands of
#   pixels), fire, turn-text, cursors, walk-heal (their input scripts on the new game save),
#   new-game (the cutscene's letterbox and caption, then the first dialogue), dialogue-854,
#   victory and step (WideDialogueResize, WideVictory and WideBattleStep at 854), and Wide*.txt
#   input scripts (ReproWidescreen.sh on the player's battle save, copied, 854 wide);
#   default: all of the first five and WideTooltip.txt WideScaledStats.txt WideScaledSkills.txt
#   WideLevelUp.txt WideTurn.txt.
set -o pipefail
root="$(cd "$(dirname "$0")/../../.." && pwd)"
cd "$root"
save=; [ "$1" = --save ] && { save=1; shift; }
cases=("$@")
[ ${#cases[@]} = 0 ] && cases=(attack-cards item-list level-up game-blit sharp WideTooltip.txt WideScaledStats.txt WideScaledSkills.txt WideLevelUp.txt WideTurn.txt)
out=Build/Repro/GpuInterfaceCompare
reference=Build/Repro/GpuInterfaceReference
rm -rf "$out"; mkdir -p "$out"
rockets="turn;equip cw_rocket_launcher.s Sullivan;ammo ca_rockets.s Sullivan 5"
for c in "${cases[@]}"; do
    n=${c%.txt}
    extra=(--check-interface-lock --log-frame-timing)
    shots="$out/$n/new"; mkdir -p "$shots"
    common=(--background --full-picture --deterministic --metal --metal-scale 3 --save-screens "$shots" --screens-every 50 "${extra[@]}")
    case "$c" in
        attack-cards) INPUT=Source/Verify/Inputs/BattleAttackCards.txt Source/Verify/Repro/ReproBattle.sh "${common[@]}" \
            --screens-from 850 --quit-after-frames 1650 --repair-items "$rockets" ;;
        game-blit|sharp) blit=(--no-upscale-whole-map); [ "$c" = sharp ] && blit=(--filter sharp)
            INPUT=Source/Verify/Inputs/BattleAttackCards.txt Source/Verify/Repro/ReproBattle.sh "${common[@]}" "${blit[@]}" \
            --screens-from 850 --quit-after-frames 1650 ;;
        item-list) INPUT=Source/Verify/Inputs/BattleItemList.txt Source/Verify/Repro/ReproBattle.sh "${common[@]}" \
            --screens-from 600 --quit-after-frames 1400 ;;
        level-up) Source/Verify/Repro/ReproBattle.sh "${common[@]}" --level-up 1150 --screens-from 1100 --quit-after-frames 1600 ;;
        fire|turn-text|cursors|walk-heal) input=(BattleFire 1200 1500); [ $c = turn-text ] && input=(BattleTurnText 1000 1300)
            [ $c = cursors ] && input=(BattleCursors 1000 1300); [ $c = walk-heal ] && input=(WalkHeal 1000 1400)
            INPUT=Source/Verify/Inputs/${input[0]}.txt Source/Verify/Repro/ReproBattle.sh "${common[@]}" --screens-from ${input[1]} --quit-after-frames ${input[2]} ;;
        dialogue-854) INPUT=Source/Verify/Inputs/WideDialogueResize.txt Source/Verify/Repro/ReproBattle.sh "${common[@]}" \
            --widescreen-width 854 --no-wide-menu --screens-from 700 --quit-after-frames 850 ;;
        victory) INPUT=Source/Verify/Inputs/WideVictory.txt Source/Verify/Repro/ReproBattle.sh "${common[@]}" --victory 1100 \
            --widescreen-width 854 --screens-from 1500 --quit-after-frames 1900 ;;
        step) INPUT=Source/Verify/Inputs/WideBattleStep.txt Source/Verify/Repro/ReproBattle.sh "${common[@]}" \
            --widescreen-width 854 --screens-from 1100 --quit-after-frames 1300 ;;
        new-game) rm -rf "$out/NewGameSaves"; mkdir -p "$out/NewGameSaves"
            Build/Game "${common[@]}" --skip-intro-videos --skip-videos-after 3 --input Source/Verify/Inputs/NewGame.txt \
            --screens-from 600 --quit-after-frames 1300 --saves "$out/NewGameSaves" --game-folder "$(Tools/GameFolder.sh)" ;;
        *) RENDERER="--metal --metal-scale 3" INPUT="Source/Verify/Inputs/$c" SCREENS_EVERY=50 \
            Source/Verify/Repro/ReproWidescreen.sh battle 1400 854 "${extra[@]}"
           cp Build/Repro/WidescreenScreens/frame_*_shown.png Build/Repro/WidescreenScreens/frame_*_full.png "$shots/" 2>/dev/null
           cat Build/Repro/Widescreen.txt ;;
    esac > "$out/$n.log" 2>&1
    if [ -n "$save" ]; then rm -rf "$reference/$n"; mkdir -p "$reference"; cp -R "$out/$n/new" "$reference/$n"; fi
    count=0; worst=0; at=-
    for f in "$out/$n/new"/frame_*_full.png; do
        [ -f "$f" ] || continue
        b=$(basename "$f" _full.png)
        pick() { [ -f "$1/${b}_shown.png" ] && echo "$1/${b}_shown.png" || echo "$1/${b}_full.png"; }
        new=$(pick "$out/$n/new"); old=$(pick "$reference/$n")
        [ -f "$old" ] || continue
        r=$(python3 -I Tools/Analysis/Scripts/DiffBmp.py "$new" "$old" "$out/$n/diff_$b.png" 40 | tail -1)
        t=$(echo "$r" | sed -E 's/RESULT darker=([0-9]+) brighter=([0-9]+)/\1 \2/' | awk '{print $1+$2}')
        count=$((count+1)); [ "$t" -gt "$worst" ] && { worst=$t; at=$b; }
    done
    left=$(grep -oE 'left [0-9]+ pixels' "$out/$n.log" | awk '{s+=$2} END {print s+0}')
    ups=$(awk '/bridge: timing/ {f++} /picture upscaled/ {u[NR] = f; n++} END {for (i in u) if (u[i] > f - 200) l++; print n + 0, l + 0}' "$out/$n.log")
    echo "$n: $count pictures, most changed pixels $worst at $at, unread pictures written: $left, upscales (last 200 frames): ${ups% *} (${ups#* })"
done

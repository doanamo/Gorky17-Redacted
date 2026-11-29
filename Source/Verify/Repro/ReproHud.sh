#!/bin/bash
# Repro for hud_restore.rs (the interface panel hidden with Space coming back by itself). Loads
# the battle repro save, hides the panel with Space on the first location and walks into the
# battle (BattleHudHidden.txt, through ReproBattle.sh), once with the fix and once with
# --no-panel-returns. Background, deterministic, Software Renderer; logs in Build/Repro/Hud-fixed.txt
# and Build/Repro/Hud-original.txt, pictures at frames 250 (hidden) and 1250 (the battle) in
# Build/Repro/Hud-<mode>/. The fix prints "gorky17: hud: shown again (...)" and the battle
# picture has the panel; the original's has none.
# Usage: Source/Verify/Repro/ReproHud.sh
set -euo pipefail
root="$(cd "$(dirname "$0")/../../.." && pwd)"
cd "$root"
mkdir -p Build/Repro
for mode in fixed original; do
    opts=(); [ $mode = original ] && opts=(--no-panel-returns)
    rm -rf "Build/Repro/Hud-$mode"; mkdir -p "Build/Repro/Hud-$mode"
    set +e
    INPUT=Source/Verify/Inputs/BattleHudHidden.txt Source/Verify/Repro/ReproBattle.sh --background --no-metal --deterministic \
        --quit-after-frames 1260 --save-screens "Build/Repro/Hud-$mode" --screens-every 250 ${opts[@]+"${opts[@]}"} \
        > "Build/Repro/Hud-$mode.txt" 2>&1
    set -e
    printf '%-9s hud lines: %s | fatal: %s\n' "$mode" \
        "$(grep '^gorky17: hud:' "Build/Repro/Hud-$mode.txt" | sed 's/^gorky17: hud: //' | paste -sd'|' -)" \
        "$(grep -c 'fatal' "Build/Repro/Hud-$mode.txt" || true)"
done

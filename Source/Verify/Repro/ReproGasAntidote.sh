#!/bin/bash
# Repro for gas_antidote.rs (the combat gas antidote cures poison). Starts the first battle from
# the battle repro save (ReproBattle.sh), poisons Sullivan (the game's own fighter_start_state,
# kind 3, as a gas grenade does) and gives him an antidote at frame 1000 with --repair-items,
# deleting three of his items so the antidote shows without scrolling, then uses it on him
# (BattleAntidote.txt). Runs once with the fix and once with --no-working-gas-antidote and prints
# the hook's line and how many antidotes are left (--dump-items: it is used up either way). The
# screen saved at frame 1400 (Build/Repro/GasAntidote-*/) shows whether "poisoned" is still over him.
# Background, deterministic; logs in Build/Repro/GasAntidote-fixed.txt and GasAntidote-original.txt.
# Usage: Source/Verify/Repro/ReproGasAntidote.sh
set -euo pipefail
root="$(cd "$(dirname "$0")/../../.." && pwd)"
cd "$root"
mkdir -p Build/Repro
repair="1000;state Sullivan 3;ammo ci_gas_antidotes.s Sullivan 1;delete su_matches;delete gs_transmitter_s;delete su_bayonet.s"
for mode in fixed original; do
    opt=""; [ $mode = original ] && opt="--no-working-gas-antidote"
    log="Build/Repro/GasAntidote-$mode.txt"
    mkdir -p "Build/Repro/GasAntidote-$mode"
    INPUT=Source/Verify/Inputs/BattleAntidote.txt Source/Verify/Repro/ReproBattle.sh --background --no-metal --deterministic \
        --quit-after-frames 1420 --dump-items 1410 --repair-items "$repair" \
        --save-screens "Build/Repro/GasAntidote-$mode" --screens-every 100 --screens-from 1400 $opt > "$log" 2>&1 || true
    printf '%-9s %s, antidotes left: %s, fatal: %s\n' "$mode" \
        "$(grep -a 'gorky17: gas antidote:' "$log" | sed 's/^gorky17: //' || echo 'no hook line')" \
        "$(grep -a -c 'id58=0x414' "$log" || true)" "$(grep -a -c fatal "$log" || true)"
done

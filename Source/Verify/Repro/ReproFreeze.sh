#!/bin/bash
# A frozen enemy in the first battle, for the label over it (status_label.rs): the battle repro
# (ReproBattle.sh, Battle.txt) with the spider (01b_sfinks) frozen at frame FRAME by
# --repair-items "state" (save_repair.rs: the game's own fighter_start_state, as a liquid nitrogen
# hit does). The label reads "frozen" (in the release's language) above it from then on; with
# STATES="2 4" it is flammable too ("flammable + frozen"); --original-status-label shows the
# original's (none for frozen alone).
#
# Usage (from anywhere): Source/Verify/Repro/ReproFreeze.sh [game options]
#   e.g. Source/Verify/Repro/ReproFreeze.sh --background --deterministic --quit-after-frames 1100 --save-screens Build/Repro/Freeze --screens-every 50 --screens-from 1050
#   FRAME=frame  when the states start (default 1000, for deterministic runs; in real time the
#                battle is up by about 2000)
#   STATES="kind ..."  the states started (fighter_start_state's kinds: 2 frozen, 4 flammable,
#                      6 tranquilized; default 2)
# Needs the built program and the battle repro save (ReproBattle.sh makes it).
set -euo pipefail
cd "$(dirname "$0")/../../.."
actions="${FRAME:-1000}"
for kind in ${STATES:-2}; do
    actions+=";state 01b_sfinks $kind"
done
exec Source/Verify/Repro/ReproBattle.sh --repair-items "$actions" "$@"

#!/bin/bash
# RepairSaveStunGun.sh: takes the museum observatory's Stun Gun (`03mob_shocker01`) out of a saves
# folder's newest save and adds a stack of 5 darts to its owner's darts instead, as stun_guns.rs
# now gives a party that has the port chief's Stun Gun already (RUNTIME.md, "The observatory's
# Stun Gun"). The port chief's Stun Gun (`01pch_shocker`) stays.
#
# Loads the newest save of the folder (the main menu's continue), runs save_repair.rs's
# `replace 03mob_shocker01 78 5` (nothing is done when that Stun Gun is in a hero's hand: put it
# in the bag and save first), then quick-saves to slot 31 (F5). A run in the background; the game
# must not be running on that folder. Prints the repair line and the quick save's.
# Usage: Tools/RepairSaveStunGun.sh SAVES_FOLDER     (the user's own: Saves)
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"
saves="${1:?usage: Tools/RepairSaveStunGun.sh SAVES_FOLDER}"
[ -d "$saves/SaveGame" ] || { echo "no SaveGame folder in $saves"; exit 1; }
if pgrep -f "gorky17.*--saves $saves( |$)" > /dev/null || { [ "$saves" = Saves ] && pgrep -x gorky17 > /dev/null; }; then
    echo "a game is running: close it first"; exit 1
fi

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cat > "$work/input.txt" <<'EOF'
100 move 320 207    # onto "continue"
200 click left      # loads the newest save
700 key f5          # quick save, after the repair at 600
EOF
mkdir -p Build/Logs
set +e
./RunGame.sh --background --skip-intro-videos --saves "$saves" --input "$work/input.txt" \
    --repair-items "600;replace 03mob_shocker01 78 5" --quit-after-frames 900 > Build/Logs/RepairSaveStunGun.txt 2>&1
set -e
grep -E '^gorky17: (repair:|quick save|.*fatal)' Build/Logs/RepairSaveStunGun.txt | sed 's/^gorky17: //'
ls -l "$saves/SaveGame/31.sav"

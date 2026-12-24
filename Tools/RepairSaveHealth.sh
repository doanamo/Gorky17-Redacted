#!/bin/bash
# RepairSaveHealth.sh: repairs a saves folder whose characters got the enemies' extra health by
# mistake. Builds whose enemy_health.rs scaled every fighter not in the party raised the
# characters met earlier (Kozov, BT, Slavsky: carried in every battle's object list) by 30% in
# every battle, and an ally who joined (Hutchens) by one step; the saves keep it
# (Runtime/EnemyAI.md, "Enemy health").
#
# Loads the newest save of the folder (the main menu's continue), runs save_repair.rs's
# `health NAME MAX` for every .hro character with its file's max_hp (read here from the game folder's dat/),
# which sets back only a maximum on that value's x1.3 chain (100, 130, 170, ... 670) and the
# health in proportion, then quick-saves to slot 31 (F5). A run in the background; the game
# must not be running on that folder. Prints the repair lines and the quick save's.
# Usage: Tools/RepairSaveHealth.sh SAVES_FOLDER     (the user's own: Saves)
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"
game="$(Tools/GameFolder.sh)" || exit 1  # the game the player chose (the setting game-folder)
saves="${1:?usage: Tools/RepairSaveHealth.sh SAVES_FOLDER}"
[ -d "$saves" ] || { echo "no saves folder $saves"; exit 1; }
if pgrep -f "Build/Game.*--saves $saves( |$)" > /dev/null || { [ "$saves" = Saves ] && pgrep -x Game > /dev/null; }; then
    echo "a game is running: close it first"; exit 1
fi

# Every .hro file's own max_hp (an other.dat archive: the file count, then from byte 32 one
# entry of 128 bytes per file: offset, size, time, name).
actions=$(python3 -I - "$game/dat" <<'EOF'
import os, re, struct, sys
seen = {}
for location in sorted(os.listdir(sys.argv[1])):
    path = os.path.join(sys.argv[1], location, "other.dat")
    if not os.path.isfile(path):
        continue
    data = open(path, "rb").read()
    for i in range(struct.unpack_from("<I", data, 0)[0]):
        entry = 32 + 128 * i
        offset, size = struct.unpack_from("<II", data, entry)
        name = data[entry + 16:entry + 128].split(b"\0")[0].decode("latin1").lower()
        if name.endswith(".hro"):
            found = re.search(rb"(?<![A-Za-z0-9_])max_hp\s*=\s*(\d+)", data[offset:offset + size])
            if found:
                seen[re.split(r"[\\/]", name)[-1][:-4]] = int(found.group(1))
print(";".join(f"health {name} {max_hp}" for name, max_hp in sorted(seen.items())))
EOF
)
[ -n "$actions" ] || { echo "no .hro characters found in $game/dat"; exit 1; }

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
    --repair-items "600;$actions" --quit-after-frames 900 > Build/Logs/RepairSaveHealth.txt 2>&1
set -e
grep -E '^gorky17: (repair:|quick save|.*fatal)' Build/Logs/RepairSaveHealth.txt | sed 's/^gorky17: //'
ls -l "$saves/quick.sav"

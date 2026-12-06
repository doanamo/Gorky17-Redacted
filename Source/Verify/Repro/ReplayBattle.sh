#!/bin/bash
# Plays a battle replay back (testing/battle_replay; RUNTIME.md, "Battle replays"): the replay's
# start (its save, or a new game at its level), then each recorded action carried out by the
# game's own functions, each turn compared with its recorded snapshot. With --from it starts at
# that turn's snapshot instead. The player's replay is only read: it is copied into
# Build/Repro/Replay and played from the copy, with saves of its own; the run records its own
# replay into Build/Repro/Replay/Saves/Replays (the log names it), to diff with the original.
#
# Usage (from anywhere): Source/Verify/Repro/ReplayBattle.sh REPLAY [--from POINT] [--to POINT]
#          [--then quit|play] [--resync] [game options]
#   REPLAY  a replay folder, or `latest`: the one written to last in the main checkout's Replays/
#           (also from a worktree), the battle the player fought last
#   POINT   `start`, `Nh` or `N heroes`, `Ne` or `N enemies`, `last h`, `last e` or `last`
#   --then  quit (default; exit code 0, 3 when an action failed) or play (hand the battle over:
#           the game runs in its window, not in the background)
#   --resync  restore each recorded snapshot as its point is reached (after code changes)
#   e.g. "I had a problem in the last enemies' turn":
#        Source/Verify/Repro/ReplayBattle.sh latest --from "last enemies" > Build/Logs/Replay.txt 2>&1
# Runs in the background with the replay's own Settings.ini unless --then play or --settings is
# given; --deterministic is optional (the seed is set at every turn and action). Videos are
# always skipped: the intros, and every other one ends at once (--skip-videos-after 0; a battle
# may open with one, as the Incubus's does). Other game options go to the program (main.rs).
set -euo pipefail

root="$(cd "$(dirname "$0")/../../.." && pwd)"
cd "$root"
game="$(Tools/GameFolder.sh)" || exit 1  # the game the player chose (the setting game-folder)
P=Build/Game
test -x "$P" || { echo "ReplayBattle: $P missing: run Source/BuildGame.sh first" >&2; exit 1; }
test $# -ge 1 || { sed -n '9,20p' "$0" >&2; exit 1; }

replay="$1"
shift
if [ "$replay" = latest ]; then
    main="$(cd "$(git rev-parse --path-format=absolute --git-common-dir)/.." && pwd)"
    # The replay written to last (folder names hold only the minute, then a random tag).
    newest="$( (ls -t "$main/Replays"/*/replay.txt 2>/dev/null || true) | head -1)"
    test -n "$newest" || { echo "ReplayBattle: no replays in $main/Replays" >&2; exit 1; }
    replay="$(dirname "$newest")"
fi
test -f "$replay/replay.txt" || { echo "ReplayBattle: $replay is not a replay (no replay.txt)" >&2; exit 1; }

options=()
then_play=no
settings_given=no
while [ $# -gt 0 ]; do
    case "$1" in
        --from) options+=(--replay-from "$2"); shift 2 ;;
        --to) options+=(--replay-to "$2"); shift 2 ;;
        --then) options+=(--replay-then "$2"); [ "$2" = play ] && then_play=yes; shift 2 ;;
        --resync) options+=(--replay-resync); shift ;;
        --settings) settings_given=yes; options+=("$1" "$2"); shift 2 ;;
        *) options+=("$1"); shift ;;
    esac
done

work=Build/Repro/Replay
# Copied out first: the replay may be one an earlier playback recorded inside $work.
mkdir -p Build/Repro
copy="$(mktemp -d Build/Repro/ReplayCopy.XXXXXX)"
cp -R "$replay" "$copy/Replay"
rm -rf "$work"
mkdir -p "$work/Saves"
mv "$copy/Replay" "$work/Replay"
rmdir "$copy"
echo "ReplayBattle: playing $replay"

level="$(sed -n 's/^level //p' "$work/Replay/replay.txt" | head -1 | tr -d '"')"
start=()
if grep -q '^entered new-game' "$work/Replay/replay.txt"; then
    start=(--level "$level")
fi
[ $settings_given = no ] && options+=(--settings "$work/Replay/Settings.ini")
[ $then_play = no ] && options+=(--background)

exec "$P" --skip-intro-videos --skip-videos-after 0 --saves "$work/Saves" --replay "$work/Replay" ${start[@]+"${start[@]}"} "${options[@]}" --game-folder "$game"

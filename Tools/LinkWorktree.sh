#!/bin/bash
# Prepares a git worktree of this project so it can build and run the game. A fresh worktree has
# only the tracked files: no game files, no analysis output, no saves, no FFmpeg. This links the
# main checkout's untracked inputs into the worktree (all git-ignored here too):
#   Game/*, Soundtrack/*          links to each file (read-only input: the runtime only reads them)
#   Tools/Analysis/Output         a link (the build reads Functions.json and Exceptions.json; too big
#                                 to copy; note: analysis scripts run here would write into the main one)
#   Saves                         a link: the user's own saves, shared, so a playthrough can go on
#                                 with a worktree's build (automated runs only read it: --saves elsewhere)
# Everything else is the worktree's own: Source/BuildGame.sh builds its Build/ from nothing (FFmpeg
# included: downloaded and built once per worktree), and its tests write only there.
# Usage (from anywhere inside the worktree): Tools/LinkWorktree.sh   (safe to run again; it also undoes
# the older layout: links under Build/ are removed, an old copy of Saves/ is left for you to delete)
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"
main="$(git worktree list --porcelain | sed -n '1s/^worktree //p')"
if [ "$main" = "$root" ]; then
    echo "This is the main checkout, not a worktree: nothing to do."
    exit 0
fi
echo "main checkout: $main"

link_entries() {  # links every untracked entry of $main/$1 into $1, keeping the tracked ones
    local dir="$1" n=0
    mkdir -p "$dir"
    for f in "$main/$dir"/* "$main/$dir"/.[!.]*; do
        [ -e "$f" ] || continue
        local name="$(basename "$f")"
        git ls-files --error-unmatch "$dir/$name" > /dev/null 2>&1 && continue
        [ -e "$dir/$name" ] || [ -L "$dir/$name" ] || { ln -s "$f" "$dir/$name"; n=$((n + 1)); }
    done
    echo "$dir: $n new links"
}
link_one() {  # links $main/$1 to $1 if it exists there and not here
    if [ -e "$main/$1" ] && [ ! -e "$1" ] && [ ! -L "$1" ]; then
        mkdir -p "$(dirname "$1")"
        ln -s "$main/$1" "$1"
        echo "$1: linked"
    fi
}

link_entries Game
link_entries Soundtrack
link_one Tools/Analysis/Output
link_one Saves
for old in Build/FFmpeg Build/Downloads; do  # linked by older versions of this script
    if [ -L "$old" ]; then rm "$old"; echo "$old: link removed (built here now)"; fi
done
if [ -d Saves ] && [ ! -L Saves ]; then
    echo "Saves: an old copy, not the user's saves; delete it (rm -rf Saves) and run this again to link them"
fi

#!/bin/bash
# Prepares a git worktree of this project so it can build and run the game. A fresh worktree has
# only the tracked files: no game files, no analysis output, no saves, no FFmpeg. This links the
# main checkout's untracked inputs into the worktree (all git-ignored here too):
#   Game/*, Soundtrack/*          links to each file (read-only input: the runtime only reads them)
#   Tools/Analysis/Output         a link (the build reads Functions.json and Exceptions.json;
#                                 note: analysis scripts run here would write into the main one)
#   Build/FFmpeg, Build/Downloads links (FFmpeg is built once; Source/BuildGame.sh sees its stamp)
#   Saves/                        a COPY, so the worktree's game runs never touch the user's saves
# The worktree's own Build/ (generated C, objects, gorky17) is still made by Source/BuildGame.sh.
# Usage (from anywhere inside the worktree): Tools/LinkWorktree.sh      (again: refreshes Saves/ only
# when it is missing; delete it first to copy the main saves again)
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
link_one Build/FFmpeg
link_one Build/Downloads
if [ ! -e Saves ] && [ -d "$main/Saves" ]; then
    cp -R "$main/Saves" Saves
    echo "Saves: copied ($(du -sh Saves | cut -f1))"
fi

#!/bin/bash
# Prepares a git worktree of this project so it can build and run the game. A fresh worktree has
# only the tracked files: no game files, no analysis output, no saves, no FFmpeg. This links the
# main checkout's untracked inputs into the worktree (all git-ignored here too):
#   the game's and soundtrack's   links to each file of the folders the settings game-folder and
#   folders                       soundtrack-folder name, when they are in the project's folder (a full
#                                 path needs nothing; read-only input: the runtime only reads them)
#   Tools/Analysis/Output         a link (the analysis and one runtime test read it; too big to copy;
#                                 note: analysis scripts run here would write into the main one)
#   Saves                         a link: the user's own saves, shared, so a playthrough can go on
#                                 with a worktree's build (automated runs only read it: --saves elsewhere)
#   Replays                       a link: the battle replays the user's games record (made empty in the
#                                 main checkout if missing), so a battle fought with a worktree's build is
#                                 where ReplayBattle.sh's `latest` looks (automated runs record elsewhere)
# Everything else is the worktree's own, and its tests write only there. To save the first build's
# time, the main checkout's build results are cloned in (APFS clones: copies that take no time or
# space until one side changes; the worktree's copy is its own, never shared). Only what the build
# checks before reusing is cloned, so a stale or different clone is simply rebuilt:
#   Build/Downloads               the FFmpeg tarball (checked by its SHA-256)
#   Data/Upscalers                the upscaling models (checked by their SHA-256)
#   Build/FFmpeg                  FFmpeg's libraries (reused only if BuildSettings.txt matches)
#   Build/Objects                 compiled objects (reused only if each one's content key matches)
#   */target                      cargo's build folders of the runtime, launcher, recompiler and bindings
#                                 (cargo checks its own fingerprints; crates.io crates are reused, our
#                                 own are compiled anew in each folder, so without their incremental
#                                 data, which nothing here would read)
# Each is cloned only if the worktree doesn't have it yet; without them (or on a disk without
# clones) Source/Build.sh builds from nothing.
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

for name in game-folder soundtrack-folder; do
    folder="$(Tools/GameFolder.sh --value "$name" 2> /dev/null || true)"
    if [ -z "$folder" ] && [ -f "$main/Saves/Settings.ini" ]; then  # Saves/ not linked yet
        folder="$(sed -n "s/^[[:space:]]*$name[[:space:]]*=[[:space:]]*//p" "$main/Saves/Settings.ini" | tail -1 | sed 's/[[:space:]]*$//')"
    fi
    case "$folder" in
        "") echo "$name: none chosen (the launcher asks for it)" ;;
        /*) echo "$name: $folder (a full path: nothing to link)" ;;
        *) [ -d "$main/$folder" ] && link_entries "$folder" || echo "$name: no $main/$folder" ;;
    esac
done
link_one Tools/Analysis/Output
link_one Saves
mkdir -p "$main/Replays"
link_one Replays
for old in Build/FFmpeg Build/Downloads; do  # linked by older versions of this script
    if [ -L "$old" ]; then rm "$old"; echo "$old: link removed (cloned or built here now)"; fi
done
clone_one() {  # clones $main/$1 to $1 (APFS clone, file dates kept) if it exists there and not here
    if [ -d "$main/$1" ] && [ ! -L "$main/$1" ] && [ ! -e "$1" ] && [ ! -L "$1" ]; then
        mkdir -p "$(dirname "$1")"
        if cp -cRp "$main/$1" "$1.part" 2> /dev/null && rm -rf "$1.part"/*/incremental && mv "$1.part" "$1"; then
            echo "$1: cloned"
        else
            rm -rf "$1.part"
            echo "$1: not cloned (no APFS clones here?); the build makes it"
        fi
    fi
}
clone_one Build/Downloads
clone_one Data/Upscalers
clone_one Build/FFmpeg
clone_one Build/Objects
clone_one Source/Runtime/target
clone_one Source/Launcher/target
clone_one Tools/Recompiler/target
clone_one Tools/Bindings/target
if [ -d Saves ] && [ ! -L Saves ]; then
    echo "Saves: an old copy, not the user's saves; delete it (rm -rf Saves) and run this again to link them"
fi

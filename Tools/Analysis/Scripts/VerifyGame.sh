#!/bin/bash
# Checks that Game/ still matches Game/Game.sha256:
#   1. every listed file exists and has the same SHA-256 hash
#   2. no files were added that aren't on the list
# Game/Game.sha256 itself, the placeholder PutGameFilesHere.txt and .DS_Store are ignored.
# Usage (from the project folder):  Tools/Analysis/Scripts/VerifyGame.sh
# The baseline is written by Installer/ExtractGame.sh right after extraction (ours: 2026-11-12).
set -u
root="$(cd "$(dirname "$0")/../../.." && pwd)"
list="$root/Game/Game.sha256"
cd "$root/Game" || exit 2

ok=1
echo "Checking hashes of $(wc -l < "$list" | tr -d ' ') files..."
shasum -a 256 -c --quiet "$list" || ok=0

extra=$(comm -13 <(sed 's/^[0-9a-f]*  //' "$list" | LC_ALL=C sort) \
                 <(find . -type f ! -name .DS_Store ! -name Game.sha256 ! -name PutGameFilesHere.txt | LC_ALL=C sort))
if [ -n "$extra" ]; then
    echo "Files in Game/ that are not on the list:"
    echo "$extra"
    ok=0
fi

if [ $ok = 1 ]; then echo "Game/ is unchanged."; exit 0; else echo "Game/ HAS CHANGED."; exit 1; fi

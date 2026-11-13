#!/bin/bash
# Extracts Gorky 17 from the GOG Windows installer into Game/, without running the installer.
#
# Two ways to provide the game:
#   A) Put the GOG installer files here, in Installer/:
#        setup_gorky_17_<version>.exe  and  setup_gorky_17_<version>-1.bin
#      then run:  Installer/ExtractGame.sh
#   B) Copy the files of an already installed game (the folder containing gorky17.exe)
#      directly into Game/. This script is then not needed.
#
# Usage: Installer/ExtractGame.sh [TargetDir] [Language]
#   TargetDir defaults to Game/ (must not already contain game files).
#   Language  defaults to en-US (the GOG release contains English game data only).
#
# Needs innoextract (https://constexpr.org/innoextract/), e.g.: brew install innoextract
# Afterwards it writes TargetDir/Game.sha256, the baseline for Tools/Analysis/Scripts/VerifyGame.sh.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
target="${1:-$here/../Game}"
language="${2:-en-US}"

if ! command -v innoextract >/dev/null; then
    echo "innoextract is not installed. Install it first, e.g.:  brew install innoextract" >&2
    exit 1
fi

shopt -s nullglob
installers=("$here"/setup_gorky_17*.exe)
if [ ${#installers[@]} -ne 1 ]; then
    echo "Expected exactly one setup_gorky_17*.exe in $here, found ${#installers[@]}." >&2
    echo "Put the GOG installer (.exe and its -1.bin) there, or copy an installed game into Game/ instead." >&2
    exit 1
fi
installer="${installers[0]}"

mkdir -p "$target"
target="$(cd "$target" && pwd)"
existing=$(find "$target" -mindepth 1 ! -name PutGameFilesHere.txt ! -name .DS_Store -print -quit)
if [ -n "$existing" ]; then
    echo "$target already contains files (e.g. $existing). Empty it first." >&2
    exit 1
fi

echo "Checking the installer..."
innoextract --gog --test "$installer" | tail -1
echo "Extracting $(basename "$installer") ($language) into $target ..."
innoextract --gog --silent --language "$language" -d "$target" "$installer"

echo "Writing checksum baseline $target/Game.sha256 ..."
cd "$target"
find . -type f ! -name .DS_Store ! -name Game.sha256 ! -name PutGameFilesHere.txt -print0 \
    | LC_ALL=C sort -z | xargs -0 shasum -a 256 > Game.sha256
echo "Done: $(wc -l < Game.sha256 | tr -d ' ') files, $(du -sh . | cut -f1)."

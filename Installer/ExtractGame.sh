#!/bin/bash
# Extracts Gorky 17 from a GOG Windows installer into Game/, without running the installer.
#
# Two ways to provide the game:
#   A) Put the GOG installer files here, in Installer/:
#        setup_gorky_17_<version>.exe  and  setup_gorky_17_<version>-1.bin
#      (any language GOG sells, e.g. setup_gorky_17_<version>_(polish)_<build>.exe for Polish)
#      then run:  Installer/ExtractGame.sh
#   B) Copy the files of an already installed game (the folder containing gorky17.exe)
#      directly into Game/. This script is then not needed.
#
# Usage: Installer/ExtractGame.sh [Installer.exe]
#   Always extracts into Game/ (which must not already contain game files).
#   Installer.exe: which installer to extract when Installer/ holds more than one.
#
# The game is one language at a time: each GOG release holds one language's game files (all
# releases have the same gorky17.exe), and the script extracts that language, read from the
# installer itself.
#
# Needs innoextract (https://constexpr.org/innoextract/), e.g.: brew install innoextract
# Afterwards it writes Game/Game.sha256, the baseline for Tools/Analysis/Scripts/VerifyGame.sh.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
target="$here/../Game"
chosen="${1:-}"

if ! command -v innoextract >/dev/null; then
    echo "innoextract is not installed. Install it first, e.g.:  brew install innoextract" >&2
    exit 1
fi

if [ -n "$chosen" ]; then
    case "$chosen" in */*) installer="$chosen" ;; *) installer="$here/$chosen" ;; esac
    if [ ! -f "$installer" ]; then
        echo "No installer $installer." >&2
        exit 1
    fi
else
    shopt -s nullglob
    installers=("$here"/setup_gorky_17*.exe)
    if [ ${#installers[@]} -eq 0 ]; then
        echo "No setup_gorky_17*.exe in $here." >&2
        echo "Put the GOG installer (.exe and its -1.bin) there, or copy an installed game into Game/ instead." >&2
        exit 1
    fi
    if [ ${#installers[@]} -gt 1 ]; then
        echo "$here holds ${#installers[@]} installers; name the one to extract:" >&2
        for exe in "${installers[@]}"; do echo "  Installer/ExtractGame.sh \"$(basename "$exe")\"" >&2; done
        exit 1
    fi
    installer="${installers[0]}"
fi

mkdir -p "$target"
target="$(cd "$target" && pwd)"
existing=$(find "$target" -mindepth 1 ! -name PutGameFilesHere.txt ! -name .DS_Store -print -quit)
if [ -n "$existing" ]; then
    echo "Game/ already contains files (e.g. ${existing#$target/}). Empty it first (keep PutGameFilesHere.txt)." >&2
    exit 1
fi

# The language the installer's game files are tagged with (e.g. en-US, pl-PL). The installer's
# own list of languages (de, en, es, fr, pl, ru) is only for its screens; the files carry one.
language=$(innoextract --gog --list "$installer" | grep -v '\[temp\]' | grep -oE '\[[a-z]{2}-[A-Z]{2}\]' \
    | sort | uniq -c | sort -rn | head -1 | grep -oE '[a-z]{2}-[A-Z]{2}' || true)
if [ -z "$language" ]; then
    echo "Can't tell the language of $(basename "$installer") (no language-tagged files)." >&2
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

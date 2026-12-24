#!/bin/bash
# The models' shapes (Runtime/Models.md, "The models' shapes"):
# plays the battle repro (1200 frames) and a location with the heroes (the MacFadden repro's
# 02_serwers, 1100 frames: before she is deleted) deterministically in the background with
# --log-meshes, and measures
# every mesh part with Tools/Analysis/Scripts/MeshAngles.py: part sizes, seams, open edges and the
# angles between neighbouring faces (what a smoothing that keeps sharp edges would meet).
# About a minute; logs in Build/Logs/Meshes/.
#
# Usage (from anywhere): Source/Verify/Measure/StudyMeshes.sh
set -euo pipefail
root="$(cd "$(dirname "$0")/../../.." && pwd)"
cd "$root"
mkdir -p Build/Logs/Meshes
Source/Verify/Repro/ReproBattle.sh --background --deterministic --skip-intro-videos --metal --metal-scale 2 --quit-after-frames 1200 --log-meshes > Build/Logs/Meshes/battle.txt 2>&1 || true
Source/Verify/Repro/ReproMacFadden.sh 1100 --log-meshes > /dev/null 2>&1 || true
cp Build/Repro/MacFadden.txt Build/Logs/Meshes/walk.txt
for place in battle walk; do
    echo "== $place"
    python3 -I Tools/Analysis/Scripts/MeshAngles.py "Build/Logs/Meshes/$place.txt"
done

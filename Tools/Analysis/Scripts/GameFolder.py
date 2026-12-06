"""The game's folder (the one with gorky17.exe) that the player chose in the launcher: the setting
game-folder, through Tools/GameFolder.sh. The scripts take the game from here unless given a path.
Stops the script with that tool's message when no folder is chosen or it holds no gorky17.exe."""
import os
import subprocess
import sys

TOOL = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "GameFolder.sh")


def game_folder(*parts):
    """The game folder's full path, joined with `parts` (e.g. "dat", "common")."""
    run = subprocess.run([TOOL], stdout=subprocess.PIPE, text=True)
    if run.returncode:
        sys.exit(1)
    return os.path.join(run.stdout.strip(), *parts)

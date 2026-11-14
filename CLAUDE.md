# Gorky 17 for macOS

Read `PROJECT.md` first. It is the project's checklist, decision log and condensed memory. The detailed results it refers to are in `Tools/Analysis/RESULTS.md` (Phase 1 steps) and `Tools/Recompiler/RESULTS.md` (Phase 2 milestones) and `Source/Runtime/RESULTS.md` (Phase 3 milestones); read those when a task needs them. Update its checkboxes, decision log and **Current status** section when work is done.

- `Game/` and `Installer/` are read-only input. Never modify them, **not even from the running game**: the runtime opens `Game/` files for reading only; everything the game writes (saves, settings, profiles) goes to `Saves/` at the project root (git-ignored). Exceptions: our checksum list `Game/Game.sha256` (git-ignored), the tracked placeholders `Game/PutGameFilesHere.txt` and `Installer/PutGogInstallerHere.txt`, and the tracked extraction script `Installer/ExtractGame.sh`.
- Ask before installing anything (Homebrew, pip, downloads).
- Never publish game files or generated analysis data (`Tools/Analysis/Output/`, `Tools/Analysis/Backup/`, `Build/`). Recompiled binaries are published only at release (Phase 6), never during development.
- **Never commit generated C** (the recompiler's output, in `Build/Generated/`): it is the game's code in another form. Our changes live in committed files the build combines with it (recompiler rules, override lists, replacement code), never as edits to generated files.
- Top-level and project folders use capitalized names; script and document file names use PascalCase (`VerifyGame.sh`, `PrintStats.java`); `CLAUDE.md`, `PROJECT.md` and `RESULTS.md` keep their all-caps names. **C and Rust code follow their standard style instead:** lowercase with underscores for files and folders inside a C or Rust project (`Source/Native/include/guest.h`, `src/main.rs`). **No phase or milestone abbreviations in file names** (not `M1Test.c`, but `test_mov_ret.c`); in code and comments they're fine. Ghidra scripts (Java) go in `Tools/Analysis/Ghidra/Scripts/`; all other analysis code (Python, shell) goes in `Tools/Analysis/Scripts/`. **Source and generated output stay apart:** `Tools/Analysis/Ghidra/` holds only `SKILL.md` and `Scripts/`; everything generated (Ghidra project, logs, reports, exports) goes to `Tools/Analysis/Output/`, the build to `Build/`. **Top level:** `Source/` holds what becomes the game port (`Source/Native/`: hand-written C; later `Source/Runtime/`: the Rust runtime); `Tools/` holds what we use to make it (`Tools/Analysis/`, `Tools/Recompiler/`).
- Languages: **Java only for Ghidra scripts** (Ghidra requires it); **Python for analysis helpers** (raw-byte checks, JSON processing, target lists), run with `python3 -I`; **Rust for the recompiler** (`Tools/Recompiler/`) and the runtime; **C for generated code** and the hand-written C it needs (`Source/Native/`). Save every helper as a script; never leave a step only as an inline command.
- **Reproducibility:** `Tools/Analysis/Scripts/RebuildAnalysis.sh` (Ghidra project + stage reports) and `Tools/Analysis/Scripts/RunReports.sh` (final reports) regenerate the whole analysis and **check every number documented in PROJECT.md and `Tools/Analysis/RESULTS.md`** (`ok`/`DIFF`). Every new step: a saved script, added to one of the two, **with an `expect` check for each number you document**. Re-test in a separate folder (both scripts with `Tools/Analysis/Backup/RebuildTest`) before saying a step is done. No conclusion may rest on an inline command.
- After any step that touches the game, run `Tools/Analysis/Scripts/VerifyGame.sh` to prove `Game/` is unchanged.
- Git: the repo exists, but **never commit**. The user commits.

## Where to save what we learn
Save anything worth remembering right away, in one of these places:
- **This file (`CLAUDE.md`)**: rules and how we work. It loads every session, so keep it short.
- **`PROJECT.md`**: the key facts about the game, the decision log, open questions, the checklist and current status. Keep it short enough to read in one go. **Bugs in the original game** go in its "Known bugs in the original game" table as soon as they're found; the port keeps the original behaviour until Phase 5b fixes them.
- **`RESULTS.md`** next to the tool it belongs to (`Tools/Analysis/`, `Tools/Recompiler/`; a new one when the runtime needs it): the detailed results of each step or milestone, with every documented number. `PROJECT.md` gets only the summary and a pointer.
- **`PROJECT.md` also:** Its "How to run Ghidra here" section has only the Gorky-specific commands and paths.
- **`Tools/Analysis/Ghidra/SKILL.md`**: general Ghidra know-how (setup, commands, script conventions, API calls that work, reading results), written to be reusable in other projects. It's a plain project file, not an installed skill or plugin. **Read it before any Ghidra work**, and add to it whenever you learn something general about Ghidra.
- No Claude plugins or installed skills.

## Working style
- Small steps. Report back after each one; don't run ahead.
- Explain what you're doing and why. The user is learning. After a success, explain exactly what was done and why it worked.
- Use subagents for less demanding tasks: Sonnet for moderate tasks, Haiku for very simple ones. **Never use Fable.**
- If a big problem blocks you, stop and tell the user so you can weigh options together.

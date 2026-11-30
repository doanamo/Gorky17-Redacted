# Gorky 17 for macOS

**Before your first edit of any file (code, docs, scripts):** run `git branch --show-current`. If it says `main`, stop: create a worktree and branch first (see Git). Never edit the main checkout, however small the change.

Then read `Docs/PROJECT.md`. It has the project's facts, conventions, test and run rules, layout, commands and decisions in force, and it says which other document holds what. Read those only when the task needs them.

## Never
- **Modify `Game/` or `Installer/`** (read-only input, also for the running game). Everything the game writes goes to `Saves/`. Exceptions: `Game/Game.sha256` and the tracked placeholders and `Installer/ExtractGame.sh`.
- **Install or download anything without asking** (Homebrew, pip, crates). `cargo generate-lockfile` and `cargo tree` download too. Look at a crate's dependencies through `https://crates.io/api/v1/crates/<name>/<version>/dependencies`; builds run `--offline`.
- **Commit or publish game files, generated C (`Build/Generated/`) or generated analysis data** (`Tools/Analysis/Output/`, `Tools/Analysis/Backup/`, `Build/`). Generated C is the game's code in another form. Our changes live in committed files the build combines with it (recompiler rules, hooks, replacement code), never in generated files. Recompiled binaries are published only at release.
- **Touch a `gorky17` you didn't start** (it may be the user's game), or write to the user's `Saves/` from an automated run.
- **Start the game in a way that can disturb the user's other work** (a window, focus, sound). Every game run you start uses `--background`, including a run only to see options or usage: read those from the script or `main.rs` instead (an unknown option starts the game normally).
- **Make a merge commit, reset, or force** anything in git.

## Git: worktree, commit, merge, clean up
1. **Worktree:** each change gets its own worktree and branch, prepared with `Tools/LinkWorktree.sh`.
2. **Before every commit**, update the documents (next section). Every commit includes `Docs/TODO.md`. Then build (`Source/BuildGame.sh > Build/Logs/BuildGame.txt 2>&1`) and check `grep -iE 'warning|error' Build/Logs/BuildGame.txt` prints nothing: no compiler or linker warning or error may be committed, whether your change caused it or not. Fix the cause; don't silence it (no `#[allow]`, no flags) unless the code needs it and a comment says why.
3. **Commit** finished work to the branch without asking. The subject has no prefix (no phase, step or milestone) and no semicolons ("X and Y", not "X; Y"). After the commit, show its full message (subject and body, no file list), then stop for the user's review. If the user has you work directly on `main`, ask before committing.
4. **Merge** only when the user approves, with `git merge --ff-only <branch>` in the main checkout. If `main` has moved on and a rebase is simple (no conflicts, or only trivial ones), run `git rebase main` in the worktree, then fast-forward. Otherwise stop and ask. If the main checkout has uncommitted changes to `Docs/TODO.md` (the user's), adopt them: copy them into the branch's `TODO.md` and commit them there, restore the file in the main checkout once the copy matches, then fast-forward.
5. **Clean up, without asking,** as the last step from the main checkout: after a merge, or when a thread ends without one (it only read or answered something), if the worktree has nothing left over (`git status` clean, no commits that are not on `main`), run `git worktree remove` (or `git worktree prune` if the folder is gone) and `git branch -d`. Use `-D` only after checking the changes are on `main` (e.g. cherry-picked). If `-d` refuses or anything is left over, tell the user.

## Keeping the documents current
Save what you learn right away, in one place only:
- **`TODO.md`:** remove every bug and task the change fixes or does (git keeps them), update entries it changes, and add only problems the user raised or approved. A problem you find yourself goes to the user first: say what you saw and what you checked, and file it only if they agree. Never file an unverified observation or an open "find whether" question: settle it with the cheap checks first (see "Finish the job" below).
- **`FEATURES.md`:** consider it for any new work. When a change adds, changes or removes a feature or fix the player can notice, update its entry, following the format at the top of that file. Read the file only then.
- **`PROJECT.md`:** decisions in force (one line each, only those that constrain future work) and project conventions. No open questions: an unknown the task depends on is settled in the task, and only an unknown separate from it is a `TODO.md` task.
- **Results files** (`ANALYSIS.md`, `RECOMPILER.md`, `RUNTIME.md`, `DATAMINE.md`): whenever work teaches you something about the original game or the platform, or finds a limit or a point that cannot be verified, write it down there; the next agent depends on it. Write hard facts the code doesn't show: what the original game does and relies on, platform constraints, why an approach was chosen, known limits, how to check it. Name the module instead of walking through our code, our function and constant names, or addresses the reader doesn't need. `PROJECT.md` gets at most a pointer.
- **`PERFORMANCE.md`:** current costs and how to measure them.
- **Refine, don't append.** When you add to a document (most of all the results files), work the new finding into the section it belongs to and rewrite that section so it stays concise: merge what overlaps, drop what the finding makes redundant, cut wording that adds nothing. Never just tack a new paragraph or clause onto existing text.
- **This file:** only general rules for working here; keep it short.
- **Every document describes the current state**, and so does every code comment. No dates, history, before/after numbers, step or milestone logs, or superseded approaches: git and commit messages keep those. When a change makes something untrue, rewrite it rather than append. Don't state facts that go stale (file sizes, timings, line counts) unless a check script verifies them.
- The documents are for any agent. Tool-specific workflow notes go in that tool's own memory or settings.

## Working style
- **Read only what the task needs.** Grep the large documents instead of reading them whole; the user watches token use.
- **Keep big output out of the conversation.** Send builds, game runs, test runs, Ghidra output and logs to a file (`Build/Logs/` or `Tools/Analysis/Output/Logs/`), then show only what matters (`tail`, `grep`, the `DIFF` lines, a count). Use a subagent for wide searches when only the conclusion is needed.
- **The shell is zsh:** an unquoted `$var` is not split into words, so options in a variable silently go missing. Write the calls out, use arrays, or run such loops under `bash -c '…'`. Scripts start with `#!/bin/bash`.
- **Check your own work** with the tests and with `--background` game runs (`PROJECT.md`, "Testing and game runs"). End with the command that lets the user see the result on screen: that checkout's `RunGame.sh` with its full quoted path and the options the check needs (e.g. `--fullscreen` for widescreen), in its own `bash` block.
- **Finish the job in the same change.** Do the whole task, its loose ends, and anything closely related you find along the way (the same bug elsewhere, a caller or test it breaks, a document it makes untrue) in the same branch. Verifying the change is part of it too: check what it relies on and that it works (tests, a `--background` run, the disassembly) before committing. Never leave part of it, or a check of it, as a `TODO.md` entry for later. `TODO.md` is for real problems separate from the task, raised or approved by the user. If related work is too big for this change or needs the user's decision, say so and ask instead of filing it.
- **If a big problem blocks you,** stop and tell the user so you can weigh the options together.

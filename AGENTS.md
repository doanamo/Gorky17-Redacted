# Gorky 17 for macOS

**Before your first edit of any file (code, docs, scripts):** run `git branch --show-current`. If it says `main`, stop: create a worktree and branch first (see Git). Never edit the main checkout, however small the change.

Then read `Docs/Project.md`: the project's facts, conventions, commands, and which other document to read for which task. Read those only when the task needs them.

## Never
- **Modify the user's game files** (`Game/`, `Installer/`, `Soundtrack/` or wherever the folder settings point: read-only input, also for the running game). Everything the game writes goes to `Saves/`.
- **Install or download anything without asking** (Homebrew, pip, crates). `cargo generate-lockfile` and `cargo tree` download too. Look at a crate's dependencies through `https://crates.io/api/v1/crates/<name>/<version>/dependencies`; builds run `--offline`.
- **Commit or publish game files, generated C (`Build/Generated/`) or generated analysis data** (`Tools/Analysis/Output/`, `Tools/Analysis/Backup/`, `Build/`; only `Tools/Analysis/Data/`, addresses and names, is committed). Generated C is the game's code in another form. Our changes live in committed files the build combines with the generated C (recompiler rules, hooks, replacement code), never in generated files. Recompiled binaries are published only at release.
- **Touch a game process (`Build/Game`) you didn't start** (it may be the user's game), or write to the user's `Saves/` from an automated run.
- **Start the game in a way that can disturb the user's other work** (a window, focus, sound). Every game run you start uses `--headless` or `--background`, including a run only to see options or usage: read those from the script or `main.rs` instead (an unknown option starts the game normally).
- **Make a merge commit, reset, or force** anything in git.
- **Push.** The user pushes by hand.

## Git
1. **Worktree.** Each session works in its own, on its own branch, both named after the task: `.worktrees/<feature>` on branch `<feature>`, unless your tool has its own folder or branch prefix. Create it at the first edit, then run `Tools/LinkWorktree.sh` in it.
   - The players' page is on the `site` branch: use a worktree and branch named `site-<feature>`, cut from `site`, without `LinkWorktree.sh`. Never edit or commit in the shared `site` checkout. Merge as below, with `site` in place of `main`.
2. **Before every commit:**
   - Update the documents (next section). Check `Docs/Todo.md` and update it if the change fixes, finishes or affects an entry.
   - Build: `Source/Build.sh > Build/Logs/Build.txt 2>&1`. Then `grep -iE 'warning|error' Build/Logs/Build.txt` must print nothing, whether your change caused it or not. Fix the cause; don't silence it (no `#[allow]`, no flags) unless the code needs it and a comment says why.
3. **Commit** finished work to the branch without asking.
   - The subject has no prefix (no phase, step or milestone) and no semicolons ("X and Y", not "X; Y").
   - A follow-up is a new commit. Amend only when the user asks, and never a commit you didn't make.
   - Then show the full message (subject and body, no file list) and stop for the user's review.
   - If the user has you work directly on `main`, ask before committing.
4. **Merge** only when the user's own message says to merge ("looks good" is not that).
   1. If `main` has moved on, run `git rebase main` in the worktree. If there are more than trivial conflicts, stop and ask.
   2. If the main checkout has uncommitted changes to `Docs/Todo.md` (the user's), copy them into the branch's `Todo.md` and commit them there. Once the copy matches, restore the file in the main checkout.
   3. In the main checkout: `git merge --ff-only <branch>`.
5. **Clean up, without asking,** once all of the session's changes are on `main`: remove its worktree and branch. If anything is left over, tell the user.

## Documents
Save what you learn right away, in one place only. `Project.md` lists what each document holds.
- **`Todo.md`:** remove every bug and task the change fixes or does, and update entries it changes. Add an entry only after the user says yes to that entry. A problem you find goes to the user first: say what you saw and what you checked. Never file an unverified observation or an open question.
- **`Features.md`:** when a change adds, changes or removes something the player can notice, update its entry in the format at the top of that file.
- **Results files** (`Analysis.md`, `Recompiler.md`, `Datamine.md` and the topic files in `Docs/Runtime/`): write down what the work teaches about the original game or the platform, and limits found. Write hard facts the code doesn't show: what the original does and relies on, why an approach was chosen, how to check it. Name the module instead of walking through our code or listing addresses the reader doesn't need.
- **`Project.md` and this file** are read in every session: keep them short. A rule that only some tasks need goes in the document for those tasks.
- **Refine, don't append.** Work a new finding into its section and rewrite the section so it stays concise.
- **Describe the current state**, in documents and code comments: no dates, history, before/after numbers or superseded approaches. Don't state facts that go stale (file sizes, timings, line counts) unless a check script verifies them.
- **The documents are for any agent.** Notes on one tool's workflow go in that tool's own memory or settings.
- **The user writes** every word of `README.md` and the players' page: only build structure there, with placeholder text.

## Working style
- **Read only what the task needs.** Search the large documents and read one section; never read them whole.
- **Search with `git grep`** (or scope to `Source/*/src/` and `Tools/Analysis/Scripts/`): `target/`, `Build/`, `Game/` and `Tools/Analysis/Output/` are large ignored trees inside `Source/` and `Tools/`.
- **Keep big output out of the conversation.** Send builds, game runs, tests and Ghidra output to a file (`Build/Logs/` or `Tools/Analysis/Output/Logs/`), then show only what matters (`tail`, `grep`, the `DIFF` lines, a count).
- **Spare the computer.** Other agents and the user work on it too. Avoid heavy parallel work: it overheats a laptop and drains its battery. Run the game with the least that answers your question: **`--headless` first** (no picture, the log tells); only when you find you need to see something, run it again with `--background`, whose light picture has the effects you name (`--bloom`); `--full-picture` only when the finished look or the speed is the question (`Docs/Testing.md`, "Game runs").
- **Give yourself a view of what you work on.** While you build or fix something, make it say what it does: a `--log-…` or `--dump-…` option, a line in `--trace-game`, a console command, a check script. The state, decisions and numbers in a log answer more than a screenshot, and let you work headless. Keep what the next agent can use, documented in main.rs, and remove the rest. Work on how the picture looks often has to be seen: there, judge for yourself which of the two helps.
- **The shell is zsh:** an unquoted `$var` is not split into words, so options in a variable silently go missing. Write the calls out, use arrays, or use `bash -c '…'`. Scripts start with `#!/bin/bash`.
- **Sandboxed shells:** mutating `git` commands (lockfiles under `.git/`) and anything needing real Metal GPU or CoreAudio access (`TestRuntime.sh`, Metal `--background` runs such as `ReproVideo.sh` or `ReproBattle.sh`) fail or lose GPU access in a restricted sandbox and should run unsandboxed; builds, `CheckBoundary.sh`, `CheckFunctionNames.py` and `--headless` or `--no-metal` runs work inside one.
- **Show results early; run no tests,** not before a commit and not before a merge, unless the user asks (`Docs/Testing.md`): the user decides the direction from what they see. Check your own work with a `--headless` run (or `--background`, if it has to be seen) that shows the change works, then end with the command that shows the user the result: that checkout's `RunGame.sh`, full quoted path, in its own `bash` block, with the options the check needs. Add `--skip-videos` and `--skip-dialogues` unless the check is about them, and set up what it needs (e.g. `--repair-items`). For a battle replay, give that checkout's `Source/Verify/Repro/ReplayBattle.sh ... --then play` (after building) so it uses the replay's own `Settings.ini` and isolated saves rather than the player's.
- **Finish the job in the same change:** its loose ends, the same bug elsewhere, callers, tests and documents it breaks. Don't leave part of it, or a check of it, as a `Todo.md` entry. If related work is too big or needs a decision, ask.
- **If a big problem blocks you,** stop and tell the user so you can weigh the options together.
- Don't correct the user's spelling or grammar.

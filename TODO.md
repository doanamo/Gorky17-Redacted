# TODO

Future tasks to consider. Not a plan: just things worth remembering.
Kept separate from `PROJECT.md` so it stays out of the working context.

## How tasks are filed

There are two kinds of task:

- **Tasks** (ideas and improvements) are grouped into sections by **category**.
- **Bugs** (something broken in the current game or port) have their own section at the top, so they stand out. Each bug is also tagged with the category it belongs to.

Each task is one checkbox line with its **priority** in brackets at the end:

`- [ ] Task description [Priority]`

Bugs add their category before the priority:

`- [ ] Bug description [Category · Priority]`

**Categories** (follow the folders in `CLAUDE.md`):

- **Analysis**: Ghidra work and analysis helpers (`Tools/Analysis/`)
- **Recompiler**: the Rust recompiler (`Tools/Recompiler/`)
- **Runtime**: the Rust runtime (`Source/Runtime/`)
- **Bindings**: the generated library bindings (`Tools/Bindings/`)
- **Native**: hand-written C (`Source/Native/`)
- **Process**: docs, scripts, and how we work

**Priorities:**

- **High**: blocks the current phase, or the game cannot run or be verified without it
- **Medium**: improves the current phase, but nothing waits on it
- **Low**: a later idea, or only worth doing once everything else is done

Priorities are my best estimate from the task itself. Change any tag if you disagree.

## Bugs

- [ ] Hide the in-game cursor during videos; the macOS spinner cursor appears instead [Runtime · Medium]
- [ ] Fix the in-game cursor staying visible after the real cursor leaves the window [Runtime · Medium]

## Analysis

_(none yet)_

## Recompiler

_(none yet)_

## Runtime

- [x] Allow the window to be resized while keeping the internal game resolution and aspect ratio [Medium] *(done 2026-11-15: also full screen with Ctrl+Cmd+F, the green button or `--fullscreen`)*
- [ ] Uncap the cursor's update rate, or use the hardware cursor, before uncapping the frame rate [Medium]
- [ ] Render at an uncapped frame rate, with only game logic running at a fixed rate [Medium]
- [ ] Allow the player to skip videos [Medium]
- [ ] Keep the loading-screen spinner visible for a minimum of 2-3 seconds, since it disappears too fast on modern computers [Medium]

## Bindings

_(none yet)_

## Native

_(none yet)_

## Process

_(none yet)_

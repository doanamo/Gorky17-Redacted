# TODO

Future tasks to consider. Not a plan: just things worth remembering.
It holds real problems and ideas, mostly raised by the user, that are separate from the work at hand. Work related to a change, and checking that it is right, is done in that change, not filed here (`AGENTS.md`, Working style).
Kept separate from `PROJECT.md` so it stays out of the working context.

## How tasks are filed

There are two kinds of task:

- **Tasks** (ideas and improvements) are grouped into sections by **category**.
- **Bugs** (something broken in the current game or port) have their own section at the top, so they stand out. Each bug is also tagged with the category it belongs to.

Each task is one list line with its **priority** in brackets at the end:

`- Task description [Priority]`

Bugs add their category before the priority:

`- Bug description [Category · Priority]`

A finished task or bug is removed (git keeps it).

A category gets a section only while it has an entry: add the section (in the order above) when its first task is filed, and remove it when its last one is done. Long sections are split into `###` groups by topic.

**Categories** (the tools follow the folders in `PROJECT.md`, "Project layout"; the port's own work is split by topic):

- **Analysis**: Ghidra work and analysis helpers (`Tools/Analysis/`)
- **Recompiler**: the Rust recompiler (`Tools/Recompiler/`)
- **Bindings**: the generated library bindings (`Tools/Bindings/`)
- **Native**: hand-written C (`Source/Native/`)
- **Bridge**: the layer between the generated C and the runtime (`Source/Bridge/`)
- **Runtime**: the Rust runtime (`Source/Runtime/`) itself; what it changes in the game goes in the sections below
- **Verify**: the runtime tests, input scripts, repros and measurement runs (`Source/Verify/`)
- **Graphics**: how the game looks: rendering, widescreen, models, shadows, filters, the video layer
- **Frame rate**: drawing faster than the game's 30 ticks a second, and what moves between ticks
- **Interface**: menus, panels, text, tooltips, the mouse and the trackpad
- **Gameplay**: new features and changes to how the game plays
- **Balance**: numbers in the game's rules (weapons, stats, status effects, enemies)
- **Settings**: the game's options, where they are kept, and applying them
- **Optimisation**: CPU, GPU and power cost
- **Process**: docs, scripts, and how we work
- **Release**: packaging and publishing the port

**Priorities:**

- **High**: blocks the current phase, or the game cannot run or be verified without it
- **Medium**: improves the current phase, but nothing waits on it
- **Low**: a later idea, or only worth doing once everything else is done

Priorities are my best estimate from the task itself. Change any tag if you disagree.

## Bugs

- A battle replay can use up two rounds for one shot, so its ammo is one short from that turn on. After an attack the replay's `item … count N` line writes the ammo that was left, as soon as every unit is idle, which can be before the shot has taken its round: the shot then takes it from the count just written. Playback should write that line only once the attack is done with the ammo, or leave out a count the attack itself changes. To see it: `ReplayBattle.sh` with `2026-12-18_21-03_CW42YBNB`, turn 4, `su_am_rifle: var counter 10 (recorded var counter 11)` [Runtime · Medium]

## Balance

- Dynamic loot (`RUNTIME.md`, "Dynamic loot"), now only printed, its difficulties drafted on a model: change the ammo in the chests, then the throwables and healing items (objects of their own), each chest once and kept through saving and loading, with the setting `dynamic-loot` (easy, normal, hard, off), and adjust the difficulties after longer playthroughs [Medium]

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

## Graphics
- Light from the scenery with a direction: turn the cells around a character into 3D with their depth and shade each vertex normal with the light they give (spherical harmonics), so the side facing a bright window or fire is lighter (`scenery_light.rs` gives one colour for the body and a fall-off up the legs) [Low]
- A rim of light from a bright backdrop around a character's outline [Low]
- Light sources marked by hand per location (position on the map, colour, strength, radius, flicker), with an in-game tool to place them and a helper that proposes bright spots; their pixels left out of the gathered light [Low]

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

### In the original game

Bugs in `gorky17.exe` itself (how fixes are made: `PROJECT.md`, Conventions). Numbers stay as they were, since code and `RUNTIME.md` refer to them; a fixed bug is removed and its number not reused. Add every new find here.

- **2. Only pistols and rifles set a flammable target on fire**: of the heroes' weapons, only the pistols' and rifles' hit methods turn the flammable state into burning (`RUNTIME.md`, "What the classes do"; read from the hit methods, not seen in a run). The other guns (Uzi, shotgun) and the explosives (grenade, rocket launcher, Molotov) don't, so an enemy made flammable with a petrol or vodka bottle burns only when a pistol or rifle hits it. Not checked: whether the flame thrower and the Molotov set a fighter burning on their own. Fix: let the other guns and explosives set a flammable target burning too, behind an `--original-…` switch [Gameplay · Medium]


### Improvements to the original game

Things the original game does on purpose or by oversight that the port could do better. Each change keeps a switch for the original (`--original-…`).

- The fight with the "mine" boss can be triggered earlier by walking into the teleporter [Gameplay · Low]
- In the park battle (`01__port_park`, the battle that pairs Garcias with the Hornets for the fire combo) the second Garcia walks to (10, 17), diagonally beside Trantigne at (9, 16), and then neither moves nor attacks for the rest of the battle (`BattleFireCombo.txt`, the heroes only ending turns; the same with `--original-fire-combo`; why is not known) [Gameplay · Medium]

### In the port

- The arrival cutscene's zoomed DOLLY (new game, zoom 150 %, about frame 1750 of a real-time run clicking through the dialogue) shows black specks in the scenery and ragged black streaks along the picture's top and bottom, also with `--whole-pixel-camera` and with the build before the camera's sub-pixel drawing: find whether the zoom path (`zoom.rs`, the stretched depths) or the original game draws them, against `--software-zoom` [Graphics · Medium]

## Gameplay

- Invisible enemies should be introduced earlier in the game [Low]

## Balance

- Rebalance weapon armor penetration: many weapons have similar values. Low-caliber weapons should still do good damage to lightly armored enemies, and large calibers should be saved for armored ones [Medium]
- Redesign stat distribution: players dump every point into Luck, because it is unclear what each stat does and why there is a choice. Make each stat's effect clear and give the choice a real trade-off [Medium]
- The flammable status effect should last longer than one player turn [Medium]
- Items that make enemies flammable (e.g. vodka) do almost nothing: the status should clearly raise fire damage, also on enemies already weak to fire, and on flame-resistant enemies (where it now has no effect) it could remove or reduce the resistance instead of being cancelled by it [Medium]
- Soften the Puppet's front (`04__city_passing`): its own hit function passes on a tenth of the damage (at least 4) unless the attacker is behind it (`RUNTIME.md`, "Attacks: hit chance and damage"), so most hits feel like none, and fighting from behind hides the hero behind its body. Let the front and sides take e.g. half and keep the back as the weak spot (a hook on `f_004e1bb0`, off with an `--original-…` switch) - Needs total rebalance. Worst boss fight by far, before after Messiaha. [Medium]

## Settings

- Change `Saves/Registry.reg` into a readable config file (INI, JSON or similar) [Medium]

## Optimisation


### Profiling and background mode


## Release

Recompiled binaries are published only at release, never during development.

- Settle two questions first: which exe versions the prebuilt binaries support (today one GOG `gorky17.exe`, the same in the English and Polish releases), and whether prebuilt binaries count as "the game's code in another form" (fallback: build on the user's Mac, which needs clang and `Functions.json`, today from Ghidra) [Low]
- Setup and launcher app in Rust: provide the game (GOG installer or folder), verify it by checksum, run it with the prebuilt binaries, offer the start-up choices (device and options) [Low]
- Packaging: Mac app bundle + prebuilt binaries + runtime; never game files or the exe [Low]
- FFmpeg: ship its license and credit, link to the exact upstream tarball and our build script; libraries stay dynamic [Low]
- Final check of what's distributed and how it's presented (credit the original developers, link to GOG) [Low]
- Signing and notarization (Developer ID); Apple Silicon only [Low]
- Option (undecided, not planned): a web version via WebAssembly. Keep it possible: one 32-bit guest address space, platform code behind one runtime layer, no reliance on real OS threads in the core, exception unwinding in our own runtime [Low]

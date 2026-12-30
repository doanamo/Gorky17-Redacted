# The runtime

Hard facts about running the recompiled game on macOS that the code doesn't show: what the original game does and relies on, platform constraints, why an approach was chosen, known limits, and how to check each part. How our code does it: read the module named in each section. What the player gets and each feature's off switch: `Features.md`. Costs: `Performance.md`. The recompiler: `Recompiler.md`.

One file per topic, in `Docs/Runtime/`. Find a section with `grep -n '^#' Docs/Runtime/*.md`, or a word with `grep -n WORD Docs/Runtime/*.md`, then read that section only. References name the file and the section: `Runtime/Light.md`, "Shadow maps". Lines are wrapped at 120 characters, so a phrase can span two lines.

| File | What |
|---|---|
| `Platform.md` | Guest memory, crashes, threads, files, the registry, the clock, the window, start-up, the main menu, input, and the bridge with its hooks. |
| `Settings.md` | The settings file and the launcher. |
| `Direct3D.md` | What the game draws, resolution, the background, filters, full colour and Locks. |
| `Screenshots.md` | The original's look drawn again, for F1 to F3. |
| `Light.md` | Shadow maps, the game's own shadows, the scenery's light on characters, the clouds' shadows, the bloom and the colour grade. |
| `Mist.md` | The ground mist: where it lies, its wisps and drift, its light, the fluid that walkers, blasts and the scenery move. |
| `DepthOfField.md` | The depth of field: what is sharp in a fight, the lens for each camera, and the blur. |
| `Dust.md` | The floating dust: which rooms have it, the room behind the picture, the specks, the fluid that walkers stir, and the light. |
| `Fire.md` | The simulated fire on burning characters and ground, from flame throwers, Molotovs and explosions, the smoke of rockets, grenades and shots, the Medusa's jet of plasma, and the fires, embers and scorch marks explosions leave: what burns, the fluid, its picture and light. |
| `Blood.md` | A hit's blood: the liquid in flight, the film on the ground, how it is drawn, and the order of the late pass. |
| `Models.md` | Smooth models, effect passes over them, and see-through models. |
| `Motion.md` | Motion between the game's 30 ticks a second: camera, characters, projectiles, popups and zoom. |
| `FramePacing.md` | The display link, Low Power Mode, background runs and the fps overlay. |
| `Widescreen.md` | Locations, battles, panels, popups and menus in a wide frame. |
| `Sound.md` | Miles, the mixer, volume, positional sounds and music. |
| `Video.md` | The game's videos, the video layer, picture clean-up and FFmpeg. |
| `Attacks.md` | Hit chance and damage, weapon levels, attacks on empty ground, delayed blasts, double attacks and aiming. |
| `EnemyAI.md` | How enemies choose, how hard they hit and how much health they have. |
| `EnemyTurns.md` | Turn pauses, turning, deaths, simultaneous enemy moves and aiming ahead. |
| `Items.md` | Item lists, tooltips, badges, chests, loot, healing items and the inventory. |
| `Interface.md` | Window size, cursors, the panel, fades, states and the port's own texts; fonts, portraits, icons and pictures drawn again, and the interface drawn on the GPU. |
| `Testing.md` | The replay format, the developer console, tests and repros. |

# Widescreen

In full screen the location (walks and battles) and the main menu are as wide as the display's shape, never showing
scenery past what 4:3 shows; the interface keeps its 4:3 layout, scaled or centred. Code: `widescreen.rs`,
`wide_menu.rs`, `width` lines in `hooks.txt`; behaviour and switches: `Features.md`.

## Widths: surfaces, frames, window
- **Surfaces are sized once,** at start-up for the widest display (up to 960); each frame uses only the width it needs.
- **Only the location and main menu widen;** other screens stay 640, centred with bars (the inventory over the
  location, below). A window always shows exactly the original.
- **The game recomputes the view centre while drawing** from the renderer's own width, so that width changes along with
  the projection's and Lock's.
- **Between frames the active width is 640 again:** mouse, sound and update code use the last drawn frame's width.

## Where the game assumes 640×480
- `Tools/Analysis/Scripts/FindScreenSize.py` (checked by `RunReports.sh`) lists every use of 640/480, the screen-size
  globals and 320/240 camera constants.

## The location's view
- **The game's own clamp does the work:** it caps the view at 640×480 and keeps it inside the map; raising the cap keeps
  a wide view inside the scenery on any map at least that wide.
- **The CPU zoom buffer is 640 wide** in the original and is replaced, or zoomed frames stay 640.

## Battles and narrow maps: zoom to fit
- **Battle backgrounds:** 34 of 44 are wider than 640 (up to 1640); 10 are exactly 640. They are separate art, not
  cut-outs of the location (`FindCrop.py`), so nothing can be borrowed from beside them.
- **Narrow maps use the game's critical-hit zoom** (scales scenery and characters, not the interface); at 854 it shows
  640 × 360 and the camera pans vertically.
- **The base zoom lives in the game's zoom value** because picking, projection and battle code read it; the game resets
  it to 1.0 and clamps targets to 1.0–2.0, so it is re-applied before every tick and draw.
- **Small walking rooms keep their floor in view:** a room no taller than 480 shows whole in the original but for the 50
  rows under the panel; zoomed, 480 / zoom rows fit, and the follow, centring the party, put the floor and its exit
  under the panel (640 × 480 at 764: the camera at y 44 of 82). The follow's own aim can't reach lower: it caps its y at
  the 640 screen's lowest (map height plus the rows under the panel, minus 480), 39 rows above the zoomed view's.
  Outside battles and DOLLYs, the follow's moves there (`camera_move_to` from `camera_follow`, `camera_centre_unit`,
  `camera_centre_party`) go to the lowest row instead, the follow's a sixth of the way a tick (at least a row:
  truncated, it stopped 5 short). The top is cut; edge scrolling, other code, still reaches it, and the camera eases
  back down after. Off: `--no-floor-in-zoomed-rooms`. Check: `--log-camera` in such a room, the mouse a moment at the
  top edge: the camera goes to the top, then back to the lowest row.

## Tile picking under the zoom
- **Ground picking ignores the zoom in the original** (it only zooms for critical hits, when nothing is picked), so it
  would miss by (mouse − middle) × (zoom − 1); it now undoes it as unit picking does.

## Walking on a zoomed map
- **The walk goes through the screen:** `character_walk_path` turns each square of the grid path into a screen point
  (map − camera − half the frame, times the zoom, plus half the frame, truncated) and back into a world point with
  `floor_pick` (the camera's ray through the current projection) as a waypoint; each `character_walk_step` that comes
  near a blocked square snaps along its edge the same way. At zoom 1 the screen points are whole pixels and the round
  trip is exact.
- **Zoomed, the truncation comes after the zoom,** so waypoints land up to a few tenths of a unit off. Beside a blocked
  square that can aim a step into it: the step refuses it every tick, and after 40 ticks the walk ends. Seen in a room
  640 wide at 764 (the zoom 1.19): no click on the floor or the exit moved the hero, unless the camera stood lower or
  the window showed the original's look.
- **Port:** while a map is zoomed to fit, both run in the original's 640 view around the same middle (no fit zoom,
  camera moved by half the extra width, projection rebuilt, all put back after; `in_original_view`), so their points are
  the original's. Battles on a narrow map walk as before (854, the battle repro's grid moves: identical).
- **Check:** load a save in a 640-wide room with `--widescreen-width 764 --log-camera` and click the floor: the hero
  ends where the same map point leaves him at 640 (`--no-widescreen`).

## Walking round blocked corners
- **Original:** a walk step (`character_walk_step`) that would enter a blocked square goes into the open square beside
  it nearer to the step's point instead: left or right, else above or below. For a point in the square's lower half it
  looks at the square above but moves to the one below, so with only the one below open it refuses the step, and every
  later one, until the walk ends after 40 ticks. The same path starts again at the next click, so the character is
  stuck, at 640 as well.
- **Where it shows:** a waypoint counts as reached within about a step's length, so the longer the step on the map, the
  more a path's corner is cut. In the port chief's office (`01_port_chief`), seen from close by, a step is up to 14 map
  pixels, nearly two squares: from map point (234, 475) near the safe the way to the exit, or to any floor right of it,
  cuts the corner at square (30, 58), and only the bottom row below it is open. Clicks on that row land on the panel, so
  nothing frees the hero.
- **Port** (`walk_corners.rs`): when the next step leads into the lower half of a blocked square with the one below
  open, the square above counts as open during the original's step, which then moves to the one below as it does for an
  open one.
- **Check:** `--log-camera` prints the characters' places. A save at that point: a click on the exit leaves the room;
  with `--no-fix-corner-walking` the hero stays.

## The party on two levels
- **Original:** a location has one walk grid, or two where a walkway crosses over ground (`01_port`,
  `03_museum_oldship`, `05_laboratory`; the script of `03_museum_forgotten` names the regions below, but it has none).
  Every character is on one of them, saved with its place, and finds its way on that grid only. It changes grids when it
  stands in a region of the location's script (`TestActorMapChange("MapGoUp", 1)`, `("MapGoDown", 0)`, on every update);
  at a crossing the squares are open on both.
- **How the party splits:** the party's walk picks each companion a free square around the target, up to 15 squares away
  on the leader's grid, and leaves one standing that is near enough on the map. A companion whose square lies short of
  the region stays on the old grid when the leader changes. From then on its squares are still picked on the leader's
  grid but its way is found on its own, so it walks below or above the leader until it happens to cross the region.
- **Port** (`party_level.rs`): at each party walk, a companion on another grid than the leader walks to the region that
  leads to the leader's, by the shortest way over both grids, and from there to its square. If there is no such way, it
  walks as in the original. A walk ends up to a step short of its point, so it aims at a square whose neighbours are in
  the region too: at the region's edge it could stop outside and never change. The original's order must be held back,
  not replaced: a character that has started one refuses another until its first step is done.
- **Limit:** nothing happens between clicks: a companion left behind sets off at the next one.
- **Check:** a save with the party split (the hero on the port's gantry, the others below): a click on the gantry logs
  `party levels: … walks by …` for each, and `--log-camera` prints their heights (0 on the ground, 135 on the gantry).

## Width patches
- **Mechanism:** a `width` line adds the frame's extra width (optionally scaled) to one instruction's immediate;
  `TestRecompiler.sh` checks them.
- **The mouse reaches the game unclamped past 640,** but edge-scroll, ground clicks and cursor text assume 640; they are
  patched. Inputs `WideEdge.txt`, `WideClick.txt`.

## The battle panel
- **Scaled:** the game draws the panel for a 640 screen into a wide scratch picture (magenta 0xf81f is see-through),
  plus a closed small button each side (718 wide), scaled to the frame width and aligned to the bottom. The window
  scales it once as a sharp layer; saved frames and fade copies keep a baked-in copy, so fade frames get no layer. Side
  buttons do nothing.
- **Rows below the map:** the original lets the camera go 50 rows below the map (2 rows short of its 52-row small-button
  bar, covering the 2-px bevel notches between sections) and nothing draws there. The scaled panel matches its scaled
  52-row bar (`floor(52 × w / panel)`: 55 at 764/768, 61 at 854, 69 at 960) and compensates for zoom truncation on
  narrow maps so the map's bottom row stays visible above the low bar without opening a gap; 4:3, `--no-wide-battle-panel`
  and F1's original look keep 50.
- **Centred mode:** the panel stays unscaled, with strips of closed small buttons (frame 9 of `game_box.spr`) that slide
  away with it.
- **Not moved:** other modes' own windows, the location caption, the developer console; none looked wrong in a full
  play-through.
- **Unverified:** the unscaled fallback (target or canvas outside the locked picture) has not been seen.

## Side popups and the level-up screen
- **Popups are placed from the screen edges** (skills left, stats right), so they are drawn unscaled at the frame's
  edges.
- **Level-up:** the stats popup slides in from x 700 and eases out in ever smaller steps, which a wide frame would show;
  it ends centred and starts fully off the right edge. No test group covers it; input `WideLevelUp.txt`.

## The inventory over the location
- **The original** neither ticks nor draws the location while the inventory (screen 2) is open.
- **The inventory's frame stays 640,** so its mouse and drawing are the original's. Before it, each frame, the game draws
  the location once more as wide as the screen, and the window shows that behind the 640 frame (`behind_inventory.rs`,
  `display::Behind`). Both go into the back surface, so each has a twin and a picture in memory of its own
  (`renderer/behind.rs`): a twin is painted by comparing it with the memory that goes with it.
- **No interface in it,** only because the window draws that itself (`render/pictures.rs`): with the interface painted
  into the frame (`--no-gpu-interface`, no upscaled interface) the bars stay black.
- **What moves:** clock-driven effects by themselves; of the location's tick only looping scenery's frames (.ba, without
  its scripts' handlers) and the own tick of characters with nothing queued. The whole tick would run scripts, the
  party's following, enemies and the battle. Idle animations' rand calls are no part of a battle replay's.
- **The location's zoom and camera are left alone:** `draw_screen` gives the camera its scale back after the inventory
  with its place clamped, for a 640 view, which moved it on a map zoomed to fit (seen after closing too).
- **F1's fade** goes over the location behind too, black beside the original's 640 picture as on the location
  (`display::set_fade`). `--save-screens`' `_shown` pictures have the fade to and from the hardware look.
- **Notes of another screen are dropped** at its first Unlock (`Target::noted_on`), whatever pixels it writes: by pixels
  alone, letters of the stats popup half under the inventory's right edge stayed, with the neural upscaler on.
- **Check:** `INPUT=Source/Verify/Inputs/WideStatsInventory.txt Source/Verify/Repro/ReproBattle.sh --background
  --deterministic --widescreen-width 854 --no-wide-menu --metal --metal-scale 2 --save-screens DIR --screens-from 290
  --screens-every 50 --quit-after-frames 520`: frames 350 and 400's `_shown` have the location at both sides and no
  popup. `--log-camera` prints what each tick animates, and the camera, the same before and after.

## Drawing over the panel layer
- **The layer hides later draws** (tooltips, the quick-save toast, cursor text, software cursor) that go into the frame:
  with `--check-interface-lock` or `--no-gpu-interface` it is cleared under the pixels they change, plus one for
  smoothing, and so are the panel's sprites drawn again over it. With the interface pass unread they are pictures and
  letters, which the window draws over the layer: no hole. Input `WideTooltip.txt`.

## Camera centre
- **The game centres with 320/240 constants,** and the projection reads the camera's position, so the constants change
  rather than the camera shifting.
- **Script camera moves** use −320 immediates a patch can't change; their x argument is adjusted. The scriptlet path is
  not reached in any repro.

## Screen texts and boxes
- **Fixed at 320 (or x 10) in the original:** turn texts, victory text, battle summary, dialogue box, game-over texts;
  all move by half the extra width and are placed per frame. Repro `ReproWidthChange.sh`.
- **One text routine draws them all:** the turn texts, damage numbers and state labels go through the menu font's draw
  like the victory and game-over texts, and a turn text still shows when the battle ends in the enemies' turn. So the
  victory and game-over texts are moved only inside those modes' own draws, never by which mode is current. Check:
  `WideTurn.txt` with `--victory 1135` or `--game-over 1135` at 854: "Enemy Turn" stays in the middle.
- **Game over** copies the screen after a 90-tick wait, during which the width can change; the copy is drawn centred
  (in full colour: `Direct3D.md`, "Full colour", "The game over's picture").
  The copy goes into the interface pass and the texts over it in 3D, so with the interface on the GPU that pass is read
  while the copy is up (`game_over_still`); unread, the live battle shows behind the texts. The game draws no cursor in
  this mode, though the mouse's height picks the answer; the port adds the pointer (`--no-game-over-cursor`).
- **Gaps:** the opening's caption (a 640-wide picture) starts at x 0; the dialogue's x-100 layout is not seen.

## Fades, the squeeze and the loading spinner
- **Location changes and fades draw outside the normal frame** into 640-wide buffers (patched); these frames keep the
  location's width until the loading screen, which stays 640.
- **MMX fades step 4 pixels,** so MMX is disabled around them when the width isn't a multiple of 4 (854); the flag is
  shared with sprite code, so only inside those calls. The cross-fade's MMX path is not seen.
- **Loading spinner:** drawn straight to the screen centred on 640, never clearing the rest, so the wide centre's box is
  blacked out first. That Unlock is shown at once, but the thread draws nothing until loading has got far enough (the
  loading functions switch its drawing off, around the depth calibration among others), so the same Lock also switches
  the frame to 640 and draws the animation's current frame where the thread will: without it a walk-in's squeeze was
  followed by one black screen without a spinner. `LitColumns.py` measures lit columns (`-` for a blank picture).
- **The spinner upscaled** (`loading.rs`, with `upscale-interface`): the squeeze draws it into the back buffer, upscaled
  whole as the background is; the loading thread draws it onto the primary, whose pictures the window only magnifies. So
  the frame drawn there goes to the window with the screen's picture at the Unlock, and the window draws it again over
  the pixels, upscaled once per frame and size. The game still writes its pixels; its 20 frames are opaque boxes
  (nothing of the frame before stays), so the upscaled frame covers them. Check: `--save-screens` writes `window_N.png`
  (as the window shows it) beside `screen_N.png` (the game's pixels).

## Cutscene letterbox
- **The bars are 640 wide** (patched); the panel layer leaves out rows wholly under the bottom bar.

## Shadows (Direct3D path)
- **The 8×8 shadow cells are built once for 640×480** while casters follow the projection's width, so the cells are
  spread every frame. Software shadows need nothing.

## Positional sounds
- **The game measures from camera + 320/240:** full volume within 320 pixels all round, silent at 570, no pan within
  320 across. The volume at a sound's start decides whether it plays at all.
- **Port:** a wide frame shows more only at the sides, so the centre moves toward the sound, sideways only, by up to half
  the extra width. Growing the full-volume distance instead also let sounds far above and below the picture be heard.
- **Check:** `--log-camera` prints each sound's volume and pan beside those of a 640 screen with the same middle: the same
  for a sound straight above or below. In the original's looks (F1) the frame is 640, so sounds past its sides are quieter.

## Main menu
- **Background is a 3D mesh** seen as x ±320, y ±240; wide frames keep x and narrow y, shown by a slow vertical pan.
- **Logo** is centred, but eases back to its 4:3 place in load/save menus, where the slot picture sits right of it. Lens
  flares mirror the mouse through the frame centre.
- **Check:** `ReproMenuWidths.sh`; `ReproWidescreen.sh 1 1500 854` with
  `INPUT=Source/Verify/Inputs/WideMenu.txt RENDERER=--metal`.

## Study switches and repros
- `ReproWidescreen.sh`, `ReproBattle.sh --widescreen-width 854` (with `--no-wide-menu` for scripts made for the 640
  menu); inputs `Source/Verify/Inputs/Wide*.txt`.
- **Gap:** test groups run in the background at 640; widescreen is covered only by unit tests and repros.

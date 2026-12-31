# Drawing between ticks

The game decides everything in ticks (30 a second) and draws on every refresh in between, given the elapsed fraction of
a tick. The port sets the game's values to the blend at that fraction for the drawing only and restores the tick's
values afterwards, so the game's decisions see the original's state. The picture is up to one tick behind, as the game's
own pose blending already is. Player view and switches: `Features.md`.

## The tick and draw loop
- **Ticks:** input reaches the game only on a tick; UI logic runs at 30 Hz too. Drawing runs at the display rate.
- **The fraction** (`main_loop`): ticks fall on a fixed grid from the tick timer's start (tick n due n / 30 s after it,
  run at the loop's first look after that), and just before drawing the game takes ((clock − zero) × 30) mod 1. A
  drawing starts a varying time after the refresh `Flip` waited for (the game thread's wake-up, the window's messages,
  on some frames a whole tick), but the display shows frames at even intervals, so blended at the drawing's time a
  steady move draws uneven steps (an edge scroll of 23 pixels a tick: 9.9 to 13.2 a frame for an even 11.5). The port
  computes the fraction the game's way from the refresh's time instead (`frame_time.rs`: the display link's `timestamp`,
  or the timer's refresh), 0 when the last tick fell between the refresh and the drawing, the game's own for a frame
  more than a tick late and in deterministic runs; the game's value is put back after the drawing. `--fraction-at-draw`
  keeps the game's. What the port moves by itself (mist, clouds, dust, fire, embers, blood) goes by the same refresh's
  time (`State::frame_time`), never by the clock as it is drawn.
- **The game's blending:** only model poses are blended by the fraction (between keyframes, and into the next
  animation). The hold at the end of an animation change is the original's (`Todo.md`).
- **Deterministic runs:** the location takes two refreshes per frame, because the virtual clock moves on every timer
  read.
- **Debug turbo:** key 8 gives one tick per drawn frame, key 7 restores 30.
- **Entry point:** `ui_mouse.rs` hooks the game's draw step and calls `frame_time.rs`, then `camera.rs`, which runs the
  rest on the location screen.

## The mouse between ticks
- **Original:** the game's mouse position updates only on a tick, so dragged items, tooltips and highlights lag the Mac
  cursor in 33 ms steps.
- **Port:** the drawing uses the newest queued position (the one the next tick would set anyway); hit-testing and clicks
  still wait for the tick.
- **Repro:** `Source/Verify/Inputs/InventoryDrag.txt`: with the original behaviour each drag picture repeats twice;
  blended, every one differs.

## The camera
- **Original:** the camera position is whole map pixels and moves only on ticks; every mover truncates before
  `camera_move_to`: a DOLLY's straight line (`zoom_step`: start × (1 − p) + goal × p, p growing by 1 / (0.3 × time) a
  tick, the script's time in hundredths of a second), a glide's quarter sine over 15 ticks (`camera_glide_update`), the
  follow of the party (`camera_centre_party`, also in cutscenes) or of a unit, edge scrolling. The 3D projection and 2D
  world drawing are rebuilt from it on every draw, so at 60 Hz the scenery stands still every other frame, then jumps by
  uneven whole pixels, and a slow pan goes 1, 1, 0, 1 pixels a tick.
- **Port:** each tick's position between pixels: exact for a DOLLY (from its state) and a glide (its tick, hooked),
  checked against the truncated camera; otherwise a tracker (a position and a speed toward the middle of the tick's
  pixel, never leaving it, since the mover's meant position lies there); at the map's edge, the whole pixel. While the
  whole pixel stays, the tracker goes on only the way it last changed (a slow move between two changes), never back and
  never from rest, and once the move has ended it stays where it is: pulled to the pixel's middle or settled back onto
  the whole pixel, a still camera moves the picture by up to a pixel, about 5 screen pixels in full screen on a Retina
  display. Blended between the last two ticks along a cubic curve whose speed at each tick is the step that led there
  (limited so it never overshoots: a steady move stays straight, a start eases in), so a slowing move's speed changes
  smoothly instead of once a tick. The curve is worked out as the last tick's position plus the way from it, so a
  standing axis is exactly its pixel: as a weighted sum of the two positions, -62 came out a hair below it at about 4%
  of fractions, was drawn at -63 moved by almost a pixel, and at the edge of the camera's range (a narrow battle map in
  widescreen) the game clamped it back while the world kept the shift, so the still background jumped by a pixel now and
  then (the display link's fractions hit it, the background runs' 60 Hz timer did not). Big moves, map changes and a
  camera or zoom changed without a tick are cuts, and several ticks at once (a slow frame) show the last one as it is,
  the tracker carrying on at its speed. Shake applies on top.
- **Drawn between pixels** (Direct3D only): the game draws at the whole pixel below and the renderer moves the world by
  the rest times the zoom: the paints into the render target and its depths, the zoom's stretch (its source rectangle,
  where it is used) and every 3D vertex, from the drawing's start to the location's interface pass. Pinned turn texts
  stay; the shadow pass maps pixels back without the shift; uncovered edge pixels show the map beyond the view where the
  background is drawn as a plane ("The location's background" in `Runtime/Direct3D.md`), else repeat the picture's edge; a
  changed shift repaints every pixel. The Software Renderer, `--no-skip-empty-locks` (the renderer can't tell its
  interface pass) and `--whole-pixel-camera` round to whole pixels.
- **Limits:** the tracker aims at the middle of the tick's pixel, so a move of whole pixels a tick (edge scrolling) is
  drawn up to a pixel ahead, and a camera that has stopped stays up to a pixel off the game's whole pixel (holding the
  shift costs nothing measurable: `Performance.md`, background Lock), except while F1 fades to the original's look,
  which draws the whole pixel: then a still camera goes onto it, a tenth of a pixel a tick (within the fade's 12 ticks),
  and back from the original's look the first drawing is a cut on the whole pixel. Left off it, the scenery and the
  characters jumped by up to a pixel (about 5 screen pixels in full screen) at the switch (checked: after an edge scroll
  to the right in the Trabant battle at 768, the last port frame of the fade and the first after the return match the
  original's picture to the pixel). The interface pass's world-anchored sprites (the selection brackets) stay on the
  whole pixel, so up to a pixel off the world, also while the camera stands between pixels. A screen-anchored 3D draw
  other than a turn text would move with the world (none seen). The deterministic Metal pictures depend by a few faint
  pixels on where earlier frames drew the camera.
- **After a cutscene** (`camera_return.rs`; off: `--no-smooth-camera-return`): the scriptlet command `GUI_NORMAL` gives
  control back (`return_control`, also run on entering a location) and centres the camera on the active hero in one
  tick, wherever the cutscene left it; from the next tick on the walk's follow (`camera_follow`, run every tick by the
  walk's edge scrolling) goes there anyway, a sixth of the way a tick. The port leaves out that one move and glides, its
  steps growing by 2 pixels a tick to at most 60 (under the blending's cut) and then a sixth of the way left, to where
  the original put the camera. The goal is kept in the camera's range (the follow clamps for 640, so in a wide frame it
  ran into the edge at full speed). A DOLLY the cutscene leaves running still moves the camera until the scriptlet ends
  (in the original it pulls it back off the hero), so the glide starts anew after it. The end drops the DOLLY where it
  is but leaves its flag set (`CAMERA_DOLLY_ON`): only with `SCRIPT_CAMERA` set too does it move (`dolly_moves`). Taken
  for running by the flag alone, it held the picture at its goal after MacFadden's meeting (`sewers-macfadden_found`)
  while the game's camera, which clicks go by, went to the hero. Faded out (`FADE_LEVEL` or its
  target not 0) the camera jumps, the fade in showing the hero at once. `ReproCameraReturn.sh LOCATION SCRIPTLET` plays
  any cutscene and prints the camera's last moves and how far the picture ends from the game's camera.
- **Toward a walk's end in battles** (`walk_camera.rs`; off: `--no-walk-camera`): in the heroes' turn the original moves
  the camera only by edge scrolling and by a glide to a hero as it is selected, so a hero sent to the picture's edge
  walks out of view or under the panel; out of battles its follow keeps the hero in the picture. A walk whose end leaves
  the hero whole in the middle 80% of the picture above the panel moves nothing, nor does one nearer an edge where the
  map ends. For any other the port moves the camera half the way to centring the walk's last square: the player most
  likely wants to act there and must see what is around it, but keeps much of the view before. When half the way leaves
  the square outside the middle part, the camera goes as far as brings it in. It goes by the last square, not after the
  hero, so it doesn't turn with the path, with the spring of the enemies' camera (`EnemyTurns.md`, "The camera on the
  group"); a glide would start at full speed. The picture judged is the one the camera is on its way to (for another
  walk, or by the glide to a hero selected), as a walk often starts while it still moves. That glide goes on when
  the camera needn't move for the walk; otherwise, as it sets the camera's place each tick, it runs out without moving
  it. Whatever else moves the camera ends the way there. Check: `ReplayBattle.sh … --deterministic --log-camera
  --walk-camera` prints `camera: walk to square …` with its map point, and `in view already` or where the camera goes,
  kept on the map; the turns compare as recorded.
- **To a hero selected in battles** (`walk_camera.rs`, `select`; off: `--no-select-camera`): the original glides the
  camera for 15 ticks until the hero is in the picture's middle, on every selection (`unit_select`) and as the heroes'
  turn starts (`player_turn_start`), nothing else makes such a glide. The port leaves the camera where it is while the
  hero, with the marks around the square the hero stands on or walks to, is wholly visible: a hero selected only has to
  be seen, a walk's end needs room around it. The bottom limit is the top of the panel's tallest parts, the weapon's box
  and the portraits (68 rows of its picture; the low bar between them, which the walk's middle part goes by, has 52).
  Otherwise the camera goes by the rule for a walk's end, with the game's glide. Making a glide ends the one under way,
  and one that starts where it should end is deleted at once: so for a hero that comes into view anyway the new glide
  takes over the old one's line and time, or the camera would stop halfway. A hero selected in the enemies' turn (a
  counter-attack) is centred as before. Check: the same run with `--select-camera` prints `camera: hero selected …` with
  the hero's place in the picture, the panel's top row and where the original's glide would have gone (`centred`).
- **Checking:** `--log-camera` prints each drawing's position between pixels, where the tick's came from (`dolly`,
  `glide`, `tracked`) and the refresh's time; the step from frame to frame over the refreshes' times should stay even.
  Real-time runs: the Trabant battle (`--level 01__port_trabant`) with the mouse held at each screen edge (edge
  scrolling, 23 pixels a tick), the new game's opening (the pontoon's arrival, party follow) and the arrival cutscene's
  DOLLYs (click through its dialogue); a stop: the first battle (`--level 01__port_bulldozer --widescreen-width 768`,
  the full-screen width of a 14-inch MacBook Pro) with the mouse a moment at the bottom edge (input `1200 move 384 479`,
  `1206 move 384 240`), after which `exact` must not change while `camera` stays, and the Trabant battle's opening pan,
  which ends at 549,0; a full-screen run (`--fullscreen --level 01__port_bulldozer`: the display link's fractions),
  where no drawing whose `exact` is a whole pixel may be `shown` at another and the tick's `camera` may not change
  within a tick; `--save-screens` with `--screens-every 1` frames move by the logged amounts
  (`Tools/Analysis/Scripts/ShiftBmp.py`: how far a region moved between two frames). Deterministic test runs don't
  exercise the blending.

## Characters between ticks
- **Original:** characters (battles included) and ground items move only on ticks (about 5 units a tick walking; units ≈
  map pixels); poses are blended, positions and facing are not.
- **A location has its own scale** (`WALK_SCALE`, `MODEL_SCALE` in step with it; read from its file): 0.24 in
  the museum guard's battle, 7.83 in `04__city_mfd`, where a hero walks 36 to 41 units a tick and nearly 80 onto a square.
  Any limit in world units has to go by it.
- **Port:** position and angle (shorter way round) are blended; a big move or turn in one tick is a placement (64 units,
  times the location's scale where that is over 1: `characters::jump`, for projectiles and effects too). After
  slow frames (2–8 ticks) the move is spread over the gap; this is covered by a unit test only, and camera and effects
  still restart their tracks after a gap.
- **A held character** (the Cutter Pill lifts its target on its claw, the Hornet on its sting): the holder's draw state
  3 (`f_00496d10` starts it: the held character by name at +0x3248, the attachment's index at +0x3128, a lift at +0x3210,
  from the step's text "hand,-400") raises a weight (+0x312c) by 0.1 a tick to 1, and draw state 4 lowers it to 0, then
  clears the state, the hold and the held one's draw offset (`f_00497150`, the draw states' tick). `character_draw` of
  the holder, after drawing its model, works out the attachment in the pose just drawn and sets the held one's draw
  offset (+0x31f4..+0x31fc, which `character_draw_model` adds to x, y, z) to (attachment − its place) × the weight, z
  lifted. The held one is drawn after the holder in the object list (its attack moves the holder to the front), so it
  follows the hand as drawn.
  - **The original's timing misses the animation:** the attack's steps are a wait, the grab, a wait, the hit, a wait,
    the release and a wait, in fixed ticks (`attack_cutterpill_short_delay1`-`3` 37, 15, 50, then 80;
    `attack_hornet_delay1`-`3` 40, 5, 30, then 30), and the weight's ramps take 10 ticks whatever the arm does. The
    Cutter Pill's claw passes the height it grips at in frame 503 of its attack (481-646), is up at 508 and comes down
    from 587 to 595, but its target rises over 508-518 and is down at 581. The Hornet's sting presses its target up to 8
    units into the ground (frames 299-318), then puts it down over 327-337 while the sting rises until 339 (down at
    346).
  - **Port, in step with the claw** (`claw_lift.rs`): the share of the way to the claw the held one is drawn at is the
    claw's height above the height it grips at, over 15 units (0 below it, 1 above), instead of the weight; so it leaves
    the ground and lands with the claw. The grab and the release step are moved within the attack when it is queued (the
    waits before and after each trade ticks: the Cutter Pill's grab 5 earlier and release 14 later, the Hornet's 4 and
    10 later), so the hit and the attack's end stay. Check: `--log-camera` prints a `claw lift` line per drawing with
    the animation's frame, the claw's height and the share; `ReplayBattle.sh` on a battle with a Cutter Pill (add
    `--fix-claw-lift` to a replay whose `Settings.ini` lacks it), or `--level 01__port_park` with the heroes' turns
    ended, where the Hornets attack.
  - **Port, between ticks** (`characters.rs`): with `--no-fix-claw-lift` the weight steps once a tick, so the lift and
    the release would move in 10 steps of about 3 units: it is blended like a position. On the tick the release ends,
    the last offset (kept per unit of weight) is drawn shrinking to nothing. Check: `--log-camera` prints `hold weight`
    lines.

## Walking
- **Original:** a walk is a queue of steps to points, each moving the character by the same length every tick. In a
  battle (action 0x11) each square is such a point: within √1.5 (1.22) steps of it the character is put onto it, and as
  the step is then done, `character_update` starts the next and runs its first move in the same tick. So a tick at each
  square moves up to 2.2 steps (measured: 3.2 units a tick, 5.9 at each square), and the walk ends from full speed to
  nothing. Out of battle (action 0) a point counts as reached at the same distance without being put onto it, so only
  the start and the end are abrupt.
- **The original's legs:** the walk's animation moves a frame a tick, but only after the 9 ticks that blend the pose
  before into its first frame, so the feet slide for the first square of every walk. At the end the standing animation
  should blend in as slowly; for the heroes and some enemies it is asked for twice in the arrival's tick, and
  `animation_player_set` given the animation it is still blending into starts it at once: the legs jump from mid-stride
  to standing.
- **Port** (`walk_ease.rs`): the drawing takes the mean of the places at the last 6 ticks, so the speed grows and falls
  evenly over 6 ticks, the longer step is spread over them, and the character ends exactly on its place. On the way it is drawn 2.5 ticks behind the game's place, which decides everything as before. Only a fighter's
  walk steps are eased: one carried (the boat), pushed or placed is drawn where it is.
- **Port, the legs** (`stride.rs`): each drawing's pose is worked out by the port and given to the animation player as
  its own. The walk's animation goes on by the share of a full step the body is drawn moving, so the feet step from the
  first tick to the last. The walk's share of the pose rises with that speed and falls over at least 9 ticks, the rest
  being the pose stood in before or the animation the game now plays, so what follows the walk (an attack too) takes
  over from the stride. The game's players run on untouched and make the footstep sounds; the stride starts some
  frames before the walk's first (7.5 at the original's speed), which keeps it in step with them. Animated attachments move with the body.
- **A walk changed on the way:** a path between two places can have a script (`01_port/deska.pth`) that sets another
  walk at its points (`ActorSetWalkAnimation`): on the port's plank `walk_footbridge`, the heroes' `kladka`, arms out and
  one foot before the other, at a fifth of the usual speed. The full speed the legs are measured by is therefore each
  walk's own, or the slow walk would hardly show in the pose, and the new walk blends in over 9 ticks. Its feet aren't
  planted. The ladders have such scripts too, but at the port's the location cuts to the other end before the climb.
- **The original's feet slide all the way:** the standing foot goes back only about two thirds as fast as the body goes
  on (a third to a half slower, by model; at a faster `--walk-speed` as much). Quicker steps alone would
  need four a second.
- **Port, the feet** (`feet.rs`; off: `--no-planted-feet`): each foot is held at its place in the world from its landing
  to its lifting. The legs are found in the model: the bones that have points near the ground for a fifth of the walk
  are the feet, and the bones between the two, by the points they share, the shins and thighs. What is held is the part
  of the foot that stays on the ground the longest (the Medusa and the Jet Elmer walk on their toes). The leg follows by
  a shear of its bones' matrices: all of the shift at the ankle, none at the hip, so nothing tears and a bent knee
  stays bent. A foot lands ahead of its place in the animation by half of what it will be held back, and lifts early
  when its leg can't reach farther (8% over its longest in the animation). A quarter power of the missing length is
  made up by quicker steps (about 1.3 times), which the game's player gets too, for the sounds.
- **The way ahead is known** (`walk_ease.rs`, `Places::ahead`): the character's queue holds the rest of its walk, a turn
  step (0x12) before each square in a battle. Stepping the game's own rule and the easing on gives where it will be
  drawn, to its end: exactly in a battle, about a tick early out of it. An enemy stands at a corner until its turn step
  is done (some 3 ticks), a hero turns within the tick, so the turns must be stepped as well. An order given on the way
  replaces the queue.
- **Arriving** (`Arrival`, `feet.rs`): only from the end on back can a foot come down where it stands afterwards: a foot
  in the air as the body stops is mostly far ahead of that place and would have to go back. So over the last three steps
  the landing is chosen that needs the least change of their pace (mostly under 15%, at most 30% quicker or 10% slower)
  for a foot to land ahead of the body in its place of the standing pose; the other foot closes up to it with the body's
  last ticks. The body's own places don't change. Where no landing fits (mostly walks of one square), one foot after
  the other steps into the standing pose as the body stops: the one in the air first, at the speed it has, and the
  other as that lands (at once when it has far to go and the first only glides the last bit). The body glides on for the easing's ticks after the game has stopped, so a longer wait leaves
  both feet behind it.
- **A stance wider than the walk** (people stand with their feet up to three times as far apart as they walk) waits for the
  end: the last landing keeps to the walk's own line. The foot that closes up goes out to its place in the second half of
  that step, when the body hardly moves any more, and the other one takes a small step out once the body has stopped. Put
  straight where they stand, the feet spread over the last two steps, and the character waddles in with its legs apart.
- **Turning on the way:** a walk starts before its turn is done, so the body turns over a held foot, by up to half a
  turn. A foot that gets too far to the side of its place lifts early and steps back in a few frames; in the air it
  turns with the body and stays on its own side of it, so the legs don't cross. Toward the outside it may be much
  farther off: characters stand up to three times as wide as they walk, and lifting such a foot as the walk starts
  leaves both in the air.
- **Corners:** the game turns a hero by an eighth of a turn within a tick or two, an enemy by its rotSpeed. The body is
  drawn turning evenly over some 9 ticks (`Behind`, `turn_speed.rs`), little more than the 6 ticks the eased way takes
  to bend, and the feet on the ground slide round with it: held there, they need twisted legs and extra steps that
  look worse. A turn while the walk sets off is not held back. Out of a battle the angle wobbles by a degree or two a
  tick on a straight way, which is no corner.
- **No leg is stretched:** orders given faster than the character can follow turn the walk back over a foot that stands
  ahead or to the side. So no foot is held farther from its place in the animation than half a leg's length (`PULLED`),
  nor much farther than the leg reaches (`DRAGS`): past that it slides. On a straight way a human's standing foot stays
  within 0.4. The Medusa takes steps as long as its short legs, so for it the limit follows from its walk.
- **The body comes down for the longer steps** (`feet.rs`, `lower`; `stride.rs`, `Dip`): the animations lower the hips only
  as their own short steps need, MacFadden's by a fortieth of her leg, most others' by more. Over feet held farther apart
  the legs would be drawn up to a tenth too long at each step, growing and shrinking as she walks. So once the feet are
  placed, the whole pose goes down until no leg is much longer than its longest in the animation (`GIVES`), by 3 to 5% of
  a person's height at most. The feet, the timing and all that is decided by the legs' reach go by the pose before that.
- **The legs come first:** nothing of them moves over the ground for it, they only get lower, from all of it at the hip to
  none at the ankle. The leg in the air, bent anyway, is squeezed a little by that. Bending the knees instead, so that thigh
  and shin keep their length exactly, looks much worse: a nearly straight leg has to put its knee far out for a little less
  height, so both knees go forward and apart. From a battle's low camera that shows at once, from above hardly.
- **How the body comes down evenly:** followed as it arises, the need comes within some 4 drawings, which jolts; eased, it
  comes too late. So each drawing walks the feet on over the next ticks of the known way (`Stride::needs_ahead`), as they
  will go, and the body comes down gently for what they will need. What can't be foreseen (an order on the way) is late by
  a tick or so. A dip worked out once for a steady walk doesn't do: in a walk of a step or two it comes for steps that are
  never taken, and the character squats at each short walk. Check: `WalkShort.txt`;
  the `sunk` of a hero shouldn't be more than what it is `of` some ticks before or after.
- **Turns on the spot** lower the body by the same rule, as a short walk mostly ends in one with the feet still apart.
- **The game takes over the lowered pose** when an animation starts in the middle of a blend (it blends on from the pose
  last drawn): the dip starts from nothing there, or the body would come down twice.
- **An order given while a foot is in the air** changes where that foot lands: clicks ahead in quick succession each make
  a short walk whose end is known at once, in the middle of a step. The foot goes on from where it is to the new place
  (`started`), at most twice as fast as it goes on average on a straight way (`FASTEST`), and stands where it gets to.
  Put straight onto the way to the new place it jumps ahead of the body and drags a bent leg out to half as long again,
  the most with McFadden: her steps are short and slow for her speed, so her feet may be the farthest from their place.
  Check: `WalkClicks.txt`.
- **The game's own values that jump** and must not lead the feet: the walk's speed (`walk_velocity`) is cut to what is
  left for the last step of each straight, and stays so while the character turns at a corner, so the longest step of
  the walk counts (`stride.rs`); and the angle, which the end of a unit's turn sets at once, so the feet step to where
  they stand by the angle drawn.
- **A walk can outlast its way:** a soldier that walks on after its shot keeps the walk's animation playing for some 12
  ticks after it has arrived, so the feet settle by the body's speed, not by the game's walking flag.
- **Turning on the spot, the original:** the model turns as one piece, its feet spinning on the ground. For a turn of
  more than 0.1 radians it plays the stepping animation (kind 3), whose steps don't fit the turn and which is still being
  blended in (9 ticks) when a hero's turn is over (3 to 5 ticks).
- **Turning on the spot, the port** (`feet/turning.rs`; off with the planted feet): each foot is held with the way it
  points, its leg twisted from the hip down, and one after the other steps round the body to where it stands after the
  turn, the one on the side of the turn first and at most 1.6 radians past the other. The drawing turns at most 0.25
  radians a tick, as fast as the feet can follow (`turn_speed.rs`, `Behind`), so a hero is drawn up to some 9 ticks
  behind the game, whose angle and timing stay (a hero's shot comes some 40 ticks after its turn). The stepping
  animation still moves the upper body; the feet land on the ground however high it lifts them. A character that hasn't
  walked yet has its legs found in its usual walk (`Character::usual_walk`).
- **Whose feet:** the heroes', the soldiers' and those monsters' whose model gives exactly two legs with a thigh and a
  shin; the log's `feet:` lines name each model met. All others keep the walk above, their feet sliding as in the
  original: those with more parts on the ground (the hound, the Sphinx, the Cutter Pill, the Squeaker) and some on two
  legs whose legs aren't found: Garcia (his blocks share no point with his legs, and by distance alone his legs come
  out wrong), the Needle, the Incubus and the Invisible.
- **A model's scale** in the world is `MODEL_SCALE` (the location's) times its own (`Model::size`, 22 to 45).
- **Port, the speed** (`walk_speed.rs`): the original's by default, as the longer strides of planted feet make a faster
  walk look hurried. With `--walk-speed` over 100 the walk's speed (character +0x30e0, set as the walking animation
  starts) is raised in a battle for each call of `character_update`, and the walk's animation gets as many frames more
  through `animation_player_tick`, so feet and footstep sounds keep to the ground. The easing's ticks stay. Out of
  battle the speed is the original's, as cutscenes are timed by it. A walk doesn't wait for its turn, so its turn goes
  as much faster (`EnemyTurns.md`, "Turning").
- **Limit:** there are no animations for setting off or stopping: the poses are mixed number by number, so the
  walk's end is a made-up step.
- **Checking:** `Tools/Analysis/Scripts/WalkSteps.py` on a log with `--log-camera` prints how far each walk moves per
  tick, by the game and as drawn; the log's `stride:` lines have the walk's frame, the game's own, the share and how the walk ends once that is known, and its
  `feet:` lines what was found of each model's legs and how far each foot moved over the ground (0 while it `stands`, but for
  the drawing it lands in); `apart` is the way between them to the side, 1 as in the walk, below 0 crossed; `ahead` is
  how far each is before its hip, in lengths of the leg (both under -0.25: the body has left them behind); `pulled` is how
  far each is from its place in the animation, and `long` how long its leg is, both in lengths of the leg (a person's mostly under 1.05);
  `sunk` is how far the body is lowered `of` what the legs need at that moment (model units; a person is 26 to 28 high). Those of a
  turn on the spot say what is left `to turn`, and for each foot whether it is `held` (moving 0), `steps` or `follows` the
  pose again, how far it is `away` from under the hip, the leg's `twist` and how high the sole is.

## The guard's crouch
`guard_stance.rs`; off with `--no-guard-transitions`.
- **The clips are there:** each hero's `.ani` has a way down, a crouched loop and a way up: "def_start", "def_loop",
  "def_end" (the Medusa's: "def_down", "def_up"; MacFadden's loop is "crouch_still", the last frame of his way down).
  Cutscenes play them by name.
- **The original never plays the ways in battle:** guarding and its end queue "defend_start" and "defend_end", which are
  looked up among the names the hero's script registers. No script registers them (only the loop and the hit, in
  animation set 4), so the step is over at once.
- **Why it snaps down but not up:** guarding picks the loop as the set changes, and again when the empty step ends a tick
  later. An animation asked for while it still blends in starts at once ("Walking"). The end of the guard picks the
  standing animation once, so that blends over 9 ticks. A hit is started with "at once" set, from the crouch to standing.
- **Port:** the ways are played where the game picks an idle animation (`character_pick_animation`), not registered as
  the missing names: the queue would then wait for them, 54 frames up at the start of each turn, before the hero obeys.
  So the battle's timing stays, and an order given on the way up takes over from the pose of the moment. A hit blends in
  over 5 ticks, its sound at once. It ends that much later, which changes no turn of a replay.
- **Death on guard** needs nothing: the game goes back to the usual animation set first.
- **Checking:** a replay with a `defend` line and `--guard-transitions --log-animations`: a line per change of a
  character's animation, with its set, its frames and whether it blends.

## Steps on the spot after a walk
`missing_idles.rs`; off with `--no-fix-missing-idles`. The original has two reasons for them.

**Idle animations a model lacks**
- **Original:** once a walk, an attack or a hit is over, and whenever an idle animation ends, `character_pick_animation`
  picks one of the idle animations the character's script registers (`RegisterIdleAnimation`: set, name, weight). A name
  that is no clip of the model starts nothing: the animation before goes on to its last frame and stays there, and each
  tick from then on picks again, until a name is found. After an arrival that is up to a whole round of steps on the
  spot (a second); after an attack or a hit, which have ended, a few ticks of standing frozen.
- **Whose:** three of Jet Elmer's five (its script says `look_L`, `look_R` and `look_L&R`, the model's clips are
  `idleL`, `idleR` and `idleRL`), so it happens at more than half of its arrivals; a smaller or larger share of some
  others', mostly in scripts of single locations. The list: `Tools/Analysis/Scripts/MissingIdles.py`.
- **Port:** after such a pick the first registered idle animation the model has starts. The battle doesn't wait for idle
  animations, and in a replay their random numbers are apart: its turns stay the same.
- **Left as it is:** a set without a single one of its names in the model. The Invisible has no clip of standing at all,
  so it ends its round of steps and stays in the last; the heroes' sets for kneeling and picking up hold a pose this way.
- **Checking:** a replay with a Jet Elmer and `--fix-missing-idles --log-animations`: no `chod` (its walk) goes on to its
  last frame, 763, after the arrival.

**A turn after a walk or an attack**
- **Original:** the end of a walk or an attack queues a step (0xf) that picks an idle animation and marks it to be left
  alone (`action_playing`), so that the end of the queue doesn't pick another. A turn behind it (back to a quarter turn
  after an attack) of more than 0.1 radians plays the stepping animation over it, but the mark goes only as an animation
  ends: no idle animation is picked after the turn, and the steps go on to their last frame, however short the turn was.
- **Whose:** everyone with a stepping animation. It shows the most where the script gives the walk for it: the Guard,
  who walks for 39 ticks after a turn of 2, the Squeaker and the Schizo. (The Guard's model has a turn, `obrA`, that no
  script names.)
- **Port:** the mark is taken off as a turn starts its steps, so the turn's end picks an idle animation, as it does for a
  turn alone. Nothing but that pick reads the mark, and the battle's timing stays.
- **Checking:** a replay of `03__museum_guard` with `--log-animations`, which also names the queued steps: no `chod` of the
  Guard's goes on to its last frame, 694, with no step left (`steps []`). The heroes' `stepping` and
  `g_stepping` still do now and then: their scripts register them as idle animations in a battle, too.

## The motion blur
`render/motion_blur.rs`, `render/renderer/motion_blur.rs`, `motion_blur.metal`; off with `--no-object-motion-blur`.

- **The motion comes from the mesh, not the frame before's picture:** `mesh_part_draw` gets each part's points already
  posed, so a point kept from the last drawing gives walk, turn and pose at once. `MESH_TRANSFORM` undone by
  `WORLD_TRANSFORM` gives its place in the world, with the walk's camera and the battle's: what stands still has a
  motion of 0.000 pixels while the camera scrolls. Both places then go through the camera of the frame drawn, so a
  moving camera blurs nothing that stands still.
- **Length:** the motion per tick times 0.625 ticks, a film camera's 1/48 s, so it does not depend on the frame rate,
  and times `--object-motion-blur-strength`, by default half as long again as a film's; at most 30 game pixels, as the
  fastest claws would be smeared too faint to be seen hitting.
- **A followed character:** in a walk the camera moves with the hero, who then stands still on the screen. Blurred by the
  walk he would be smeared while the eye rests on him, so as much of the camera's motion is added to each body's as
  brings it nearest to standing still on the screen: only his swinging limbs blur. That is not enough for the active hero:
  the camera sets off, turns and stops up to half a second after the hero, who moves on the screen meanwhile, by up to
  some 4 game pixels of blur, and a turn on the spot smears the head. So while the player walks with a hero, the hero's
  way and turn are taken off whole, and the pose's motion alone is left. The game's cursor tells that (`cursor::visible`):
  it draws none in a cutscene, where the active hero is one of the cast and blurs like the others. The panel's flag does
  not, as only Space clears it.
- **When:** after the bodies, the shadows and the mist, before the dust, the fire, the late pass's effects and the
  texts. Damage numbers over a moving body would be smeared with it otherwise. So flying rockets and grenades, which the
  late pass draws, and bodies fading out are not blurred, nor are shadows on the ground.
- **The blur** has two parts. A moving pixel first shows its body along its own motion, with what that uncovers taken
  from beside it. Over that goes what lies in front and crosses the pixel, looked for along the longest motion within
  reach (by tiles of 15 game pixels), for the share of the time it takes. Kept in one sum, the samples past the pixel's
  own shorter motion would leave its sharp self, a ghost of the outline inside the blur. Scenery in front of a moving
  body stays sharp.
- **Soft ends:** the shutter opens and closes softly, so a blur fades out.
- **Grain:** each pixel starts at its own part of a step, which hides the steps but shows as hatching once they are more
  than some 3 pixels apart. Samples lie closer than that up to about 80 pixels, and the mean over 3×3 blurred pixels
  evens out the rest as the blur is laid over the twin.
- **Edges:** a pixel at a body's edge has a blend of its samples' colours but the scenery's depth, or that of its nearest
  sample: it takes its neighbours' motion, or sharp lines and dots of the outline stay behind.
- **Checking:** `--object-motion-blur-debug 1` shows the motions as colours (grey: still), `2` logs each part's own and
  its camera's motion with the frame's number. The first enemy turn of `--level 01__port_trabant --input
  Source/Verify/Inputs/BattleEndTurns.txt --deterministic` has claw swings at frames 182 to 230.

## The brackets and the status over characters
- **Original:** a character's screen rectangle and nearest depth are worked out only on a tick (`character_screen_rect`,
  vtable +0x5c, called per object by the location's tick) from the tick's position and camera. Two draws place screen
  sprites by them: the four corner brackets around the active hero (interface pass) and the character's status
  (`character_status_draw`, late pass): the "Flame" sprite of a burning character, a quad as big as the rectangle raised
  by an eighth of its height, at the nearest depth, its frame by the tick count; then the state label over the top.
  Characters and camera moved on ticks too, so they matched.
- **Problem with blending:** with the characters and the camera drawn between ticks, these stand still between ticks and
  jump 30 times a second: up to a tick ahead of a walking hero, and while the camera pans by a whole tick's scroll (half
  of it, up to 12 pixels, at edge scrolling's 23 pixels a tick).
- **Port** (`screen_rects.rs`): both draws are hooked; inside a blended drawing they call the game's rectangle function
  again for the character, so it projects what this drawing shows, draw there, then put back the tick's rectangle and
  nearest depth (+0x325c, also written by the function). The function restores the attachments' offset points itself.
  The status is redone only while it shows something (a state set). The late pass is moved between whole pixels with the
  world, so the flame follows the camera exactly; the brackets stay on the whole pixel (camera above). Cost: one more
  projection of each such character a frame (`Performance.md`).
- **Checking:** `--log-camera` prints a `brackets:` and a `status:` line per drawing with the tick's rectangle and the
  one drawn. Walking in `Source/Verify/Inputs/Battle.txt` (frames 210–330) shows the brackets apart by up to about 10
  pixels. `Source/Verify/Inputs/BattleStatusScroll.txt` (its header has the command) edge-scrolls the Trabant battle
  with Sullivan burning: the drawn rectangle plus the drawn camera stays within a pixel (the idle animation) while the
  tick's wanders by 25. Not checked on screen in real time.

## The flame and the characters in front
The game's own flame: drawn with `--no-volumetric-fire`, in walks and past nine fires at once (`Fire.md`).

- **Original:** the "Flame" quad stands upright at one depth, the nearest of the burning model and its attachments, so
  that it covers the whole body. Where a limb reaches past another character, the quad cuts through that one: parts
  nearer than the limb's tip are clean, the rest burns.
- **Why not by the view's depth:** a quad farther back leaves the burning body's own limbs sticking out of the flame, and
  one faded near what it meets (plain soft particles) turns the cut into a gradient and thins the flame on the burning
  body. The camera looks down, so by the view's depth a head is also nearer than the feet under it.
- **Why not by the feet alone:** the place of a character that dies stays where it stood while its body falls up to a
  square past it, so one it fell past looked as if in front of the fire.
- **Port** (`render/flame.rs`): a soft depth, taken on the ground. The bodies' outlines the rim light uses (each pixel's
  nearest body and its depth) are drawn also without a rim light, and are kept from the pass that drew the bodies to the
  late pass, which the shadows separate. A pixel's depth and place on the screen give its distance along the ground
  whatever its height, by the way up in the view's transform. The burning body's vertices give the middle line of the
  body over the ground and how far its parts lie from it (standard deviation). On other fighters and obstacles the flame
  grows from none to all from 1.5 of these before the line to 1.5 behind it; the burning body has all of it; animated
  scenery, items and the scenery meet it by the quad's depth. A line and a deviation, not the nearest point: an arm
  reaching past counts little, a body lying across counts whole, at a slant too. The outlines have one sample a pixel,
  so the flame fades over the pixels around an edge.
- **A dying body** keeps burning while it fades out, drawn see-through in the late pass, just before its flame. A
  burning one is added to the outlines then, where it is nearer than the bodies there, so its flame keeps to the same
  rules as before the fade; no other flame does so with it, which would leave a hole as it vanishes. (A body that
  doesn't burn is added too, for its rim light, and the flames pass it over.)
- **Limits:** another's flame meets a body fading out as in the original, and so do bodies past the
  frame's first 64 and all with the walk's flattened camera. The late pass's other fire (the game's own explosions, flame thrower's stream, Molotov and burning ground) is drawn
  apart and unchanged.
- **Checking:** a replay turn with a hero beside a burning enemy, with `--deterministic --save-screens`, once with
  `--no-volumetric-fire --flame-behind-characters` and once with the `--no-` form of the second. Name the switches: a
  replay's own settings file turns off what its build didn't have. `--repair-items "FRAME;state Sullivan 1"` sets him burning too (a FRAME after the replay
  has restored its turn). The fade-out: a replay whose last turn kills an enemy with the flame thrower beside a hero,
  with `--then play --background --quit-after-frames N`, as the playback otherwise ends before the fade.

## Projectiles and effects between ticks
- **Original:** effects draw in a late pass, each class with its own draw and layout
  (`Tools/Analysis/Scripts/ObjectClasses.py`). All projectiles share one base class and move on ticks.
- **Two kinds of draws:** many effects pass a pointer to a persistent point to three shared draw functions; these are
  hooked and heap points blended by address (stack and globals aren't persistent). Others compute their point on the
  stack; these are blended per class in the object before drawing.
- **Tick-locked by design:** frames chosen by a counter or the tick count (explosions, fire), the burning-ground grid,
  lightning's random bolts, integer-counter growth, the enemies' growing beam (new jittered point each tick).
- **Battle messages** (damage numbers, `message_update`/`message_draw`): stage 1 fades in (+0x308 is the alpha), stage 2
  flashes opaque (+0x308 is a colour mix falling from 1 to 0, and the draw skips it at 0), stage 3 holds at alpha 1 and
  rises, stage 4 fades out. The value changes meaning with the stage, so it is blended only between ticks of one stage:
  across 2→3 the blend of the flash's last ~0 with the hold's 1 drew the text nearly transparent for a tick.
- **Repro setup:** ammo must be made as an item, not with `Weapon_New` (that ends the game). The first battle has no
  enemy projectiles (melee only).
- **Checking:** `TestRuntime.sh rocket`; `Source/Verify/Measure/SurveyWeapon.sh`.
- **Not checked** (`Todo.md`): enemy attack effects on screen; which enemy uses which attack kind is unread.

## Shots from the gun
- **Original:** heroes' and enemies' attack effects start in `attack_effect_start` by attack kind (0x19 the
  flamethrower, 0x1a the Ion Rifle, 0x1c the energy thrower, 0x23 the Guard's eye lasers "oko1"/"oko2"). Most start at
  the shooter's feet plus a fixed height, a tuning variable `attack_*_start_level` (flamethrower 360, Ion Rifle 465;
  `Tools/Analysis/Scripts/ReadAdjust.py` prints the shipped values) times the battle's world scale (0x51e24c, 0.82 to
  1.25 in the city battles). The flame's first particle also starts a reach ahead of the feet (scaled the same way),
  along the line toward the model's "two_hands" attachment turned by the stream's angle. The Ion Rifle's beam runs level
  through "two_hands" at the origin's height, along the attachment's direction, from behind the shooter far past the
  target. The energy thrower and the eye lasers use the attachment's own height, so they are not affected.
- **Why it misses:** a hero's gun is part of the animated model, with no attachment of its own; "two_hands" (bone 28,
  the grip) is the nearest. The model's width follows the world scale (the hands are 100 × scale from the feet across
  the ground in every battle), but its height also follows the level's camera `aspectRatio` (hotel entrance 1.5, the
  truck trap 0.97), which the start levels ignore. So the shot starts near the muzzle where the scale is about 1.25
  (back of the video shop) and well below it elsewhere (hotel entrance: 15 pixels at 640×480, 30 in Lucky's 2× zoom).
  The Software Renderer shows the same.
- **Port** (`gun_height.rs`): `character_attachment_point` gives the hands in the pose of the moment, following the
  drawing. The beam's height is the hands'. Each new flame particle and the stream's mouth go to 0.88 of the way from
  the feet up to the hands (the barrels hang below the grip) and 0.8 of the reach, fitted on a side view (hotel
  entrance, zoomed) and a front view (back of the video shop); the stream's origin and aim stay the game's. Enemies keep
  the original's.
- **Checking:** a replay of a battle where a hero fires the flamethrower or the Ion Rifle (`ReplayBattle.sh` from that
  turn, `--no-fix-weapon-effects` for the original), with `--save-screens` and `--screens-every 1` around the shot; the
  log's `gun height` line gives the height before and after. The fit was made on Sullivan's shots at the hotel entrance
  and behind the video shop; other heroes' models (Ovitz's shots seen only from behind) and other camera angles are not
  checked.

## The light around the active hero's square
- **Original:** 50 flat dots (`sel.3df`, added onto the picture in dark orange, tested against the depths) 0.08 of a
  side apart on the square's edge, in two trails two sides long whose dots grow toward the head. Each tick moves every
  dot by exactly that gap, so the dots seem to stand still while their sizes run around in steps. They are worked out on
  the tick (`square_marks_draw`) and drawn every frame (`selection_marks_draw`), a Direct3D draw per dot.
- **Port** (`square_marks.rs`): the game's draws are intercepted in ddraw.rs: the first dot's becomes one mesh along the
  four sides, in the dot's render states and colour, the others are left out. The trails keep the original's speed,
  blended between ticks. The line is as thick on the screen on all four sides; flat on the ground like the dots, the
  sides across the view would be a third as thick as the others.
- **The ground's projection** comes from the game drawing the square itself (`battle_square_draw`): x, y, z over w and 1
  over w grow evenly over the ground, so three corners give every point. The game clips to a thousandth of the picture's
  size inside its edge, and a square cut straight along one side still has four corners: one with a corner there is not
  used but a whole neighbour, whose projection is the same.
- **Checking:** `--level 04__city_hotelentrance --skip-videos --skip-dialogues`: the hero at the left, from about frame
  990 of a deterministic run. In `01__port_trabant` and `01__port_silos` the mouse in the screen's corners scrolls the
  square over its edge.

## The facing arrows
- **Original:** the arrows' pulse phase advances one radian per **drawn frame**, so it speeds up with the frame rate
  (about 4.8 pulses/s at 30 fps, 9.5 at 60). Arrows show in the facing mode, entered by clicking the hero's tile.
- **Port:** phase is driven by ticks plus fraction: the original speed at 30 fps, smooth at any rate. F1's original look
  takes it by whole ticks (the original at 30 fps); left to the game's step per drawn frame, it pulsed 2–4× as fast at
  the window's 60–120 Hz.
- **Game texture:** 32×32 ARGB4444, binary alpha, a symmetrical arrow with a dark brown drop shadow on the right and
  bottom only. The game samples with wrap addressing, so our replacement (`render/textures/arrow.rs`, generated) keeps
  its edge texels clear.
- **Smooth models:** an arrow's quad must never be taken for a pending character part; the general leak of a noted part
  is a bug in `Todo.md`.
- **Repros:** `Source/Verify/Inputs/TrabantFacing.txt` (frame 1330); `Source/Verify/Inputs/BattleFacing.txt` via
  `ReproBattle.sh` (frame 1170).

## The interaction markers
- **Original:** an active area (class 0x50e118: a place to examine or use, or an exit) shows its marker, `strzalki.3df`
  (four arrows pointing in), while a hero stands within 250 units of its point, looked at every 10 ticks
  (`active_area_update`). Its late draw (`active_area_draw`) takes the pulse from the clock (QueryPerformanceCounter) on
  every drawn frame, in 0.5..1, and draws the marker with `draw_sprite` in whole pixels of the 640×480 picture: the
  pulse × 35 truncated (17 to 35), its corner the point less half that, dimmer as it grows. Its brightness changes each
  frame, but its size about every 30 ms, so at 60 fps or more it grows in steps about 30 times a second, each several
  screen pixels at the window's size, and an odd size puts it half a pixel off its point.
- **Lost points (original bug):** an area takes its point from its region (a named polygon) only in its setup
  (`active_area_init`), and a save keeps only the area's flag, bounding rectangle, deletion mark, enabled state and
  name ID. A location that comes back from a save (`f_00411cd0`) runs only each object's refresh
  (`active_area_refresh`), which finds the region again but not the point, so the point is whatever the memory held and
  the marker mostly never shows. The location saved in can look right: loading enters it first, with the setup, and
  the areas made from the save may land in the memory of the ones just freed.
- **Port** (`marker_positions.rs`): the refresh also takes the point from the region, for any save; each point put right
  is logged (`marker positions:`). Check: load a save made beside an exit to a location already visited, and click the
  exit (`--headless --deterministic --load SLOT --input FILE`); `--no-fix-marker-positions` gives the original.
- **Smooth size** (`area_markers.rs`): the game's draw runs as it is; ddraw.rs stretches the quad of the marked `draw_sprite`
  call about the area's point to the pulse's exact size (Metal only). A quad clipped at the screen's edge is left as it
  is.
- **Checking:** `--level 01_port --skip-dialogues`: the marker by the first location's scaffolding, about 2300 frames in
  a real-time background run; `--save-screens` with `--screens-every 1` shows its size change every frame.
  `--no-smooth-markers` gives the original.

## The screen shake
- **Sources:** the scriptlet `EARTHQUAKE(n)` (tunnel blast, and probably Sullivan's rocket at the hotel doors) and the
  Squeaker's attack.
- **Original:** counts down once per **drawn frame** with a fresh `rand()` offset (right and down only) each frame,
  disabling map clamping while drawing. `EARTHQUAKE(50)` lasts 1.7 s at 30 fps but 0.42 s at 120; fades between
  locations also step it.
- **Port:** counts down per tick, offsets from a hash of the tick (no `rand()` call, so the game's random sequence
  doesn't depend on frame rate), blended between ticks.
- **Repro:** `Source/Verify/Inputs/BattleSqueaker.txt` with level `04__city_hotelentrance`: five attacks, each counting
  30 down one tick at a time.
- **Not checked:** the two `EARTHQUAKE` cutscenes (no save near them).

## The side popups and the level-up slide
- **Original:** the weapon skills and stats popups (the stats one is also the level-up screen) slide in x once per tick:
  each tick moves a sixth of the whole-pixel distance to the state's target (an int table per state) and snaps onto it
  under 4 pixels, after a long slowing tail. Reaching the target in the closing state (weapon skills 0, stats 9) closes
  the popup. The stats popup slides only with +0x18 set and not while its +0x50 counter runs. The draws read the float x
  every frame, so at 60–120 fps a place also repeats two to four times. The weapon skills update places its weapon list
  in whole pixels, 117 off the popup.
- **Openings** set x to the start (-150 for weapon skills, 700 for stats) and the open state (1, 10).
- **Port** (`popup_slide.rs`): every slide runs 22 updates (0.73 s of game time, the original weapon skills opening with
  its snap) on `cubic-bezier(0.2, 0, 0, 1)`: a gentle start over about two ticks, then most of the way in the first
  third and a long slowing tail like the original's, stopping on the target without a snap. A new target, or x moved by
  the game, starts a new slide from x. Each update the game's own slide is made to land on the curve's whole pixel (x
  there and the open state's target there for that update, so a closing popup doesn't close early; both put back
  afterwards), so the list and the mouse tests follow the curve. Drawings put x on the curve at the updates plus the
  fraction of a tick, the list with it. The widescreen level-up shift is computed from that x.
- **Known limit:** a state change made by the update itself (the level-up's Accept starts closing) is kept; any other
  state the game sets to the open one during an update would be put back.
- **Checking:** `--log-camera` prints a `popup:` line per drawing during a slide;
  `ReproWidescreen.sh 1 1000 854 --level-up 600` with `INPUT=Source/Verify/Inputs/WideLevelUp.txt` logs the level-up's
  drawn x (`level-up popup x … drawn at`). `--no-smooth-popups` gives the original.
- **Not checked on screen.**

## The zoom
- **Original:** one zoom factor (1.0–2.0) steps once per tick toward a target, set by the battle camera (e.g. Lucky's
  critical hits), the scriptlet `ZOOM` and debug keys. The `combat_zoom_*` and `zoom_disable` config names are
  registered but never read.
- **Two paths:** if the driver reports stretch-blit (and "Disable hardware zoom" is off), the game draws the background
  unscaled into an offscreen surface and stretch-`Blt`s the visible rectangle; otherwise it stretches on the CPU,
  nearest neighbour. Depths are always stretched on the CPU.
- **Even speed:** the zoom and a DOLLY's move go by the same step a tick, start and stop at once and take the same time
  (a cutscene's are often 15 ticks), so both ends show as a jerk however finely the ticks are blended.
- **Port, the picture:** the zoom is only a part of where a map point lies on the screen (zoom.rs, `View`: from the
  camera's whole pixel, around the frame's middle), and everything that needs it takes it from there: the background's
  plane with its depths and animated sprites, the scenery's depths for the shadows, the scenery's light. So there is one
  way to draw the background at every zoom, a narrow map's fit and the critical hits' included, with the same sharpness
  and the same crossfaded water. While zoomed the camera's clip rectangle is the visible part of the unzoomed picture,
  so the plane fills the frame instead; and the game puts the view on whole pixels, up to one past the map's edge, where
  the plane repeats the edge.
- **Where the plane isn't used** (`--no-upscale-whole-map`, other filters) the port takes the game's own way: it reports
  stretch-blit on the Direct3D path and draws the game's one `Blt` form on the GPU, from the exact rectangle the 3D
  projection uses instead of the game's truncated one, so the background sits under the characters. The animated scenery
  then changes only when the game's picture does.
- **Kept on the map tick by tick:** the camera's range grows with the zoom (by half the view less half the view / zoom
  at each edge), and the game clamps to it at every tick. A zoom out near the map's edge therefore runs into the edge on
  the way and is pushed along it, a DOLLY whose goal lies past the range too (in widescreen more do: the arrival
  cutscene's zoom out at 854 aims at x 1225, the unzoomed view reaches 1146).
- **Port, the motion** (camera.rs): the zoom is blended between ticks as the camera is. Eased (off: `--no-eased-zoom`),
  what is shown goes over the same ticks from where the picture was to the game's goal along a smoothstep of the game's
  own progress. The camera goes in step with the zoom shown, straight to where it will be at the end, worked out at the
  start: a DOLLY's goal in the range of the zoom at the DOLLY's end, or, with no DOLLY, the place it is at in the range
  of the zoom's goal. The range widens ever more slowly with the zoom, so a straight way between two places in range
  never meets an edge. A critical hit's DOLLY takes half its zoom's time (10 ticks of 20); shown, it takes the whole. If
  something else moves the camera meanwhile, the way leads to where that puts it. A DOLLY that only pans keeps its even
  speed; one with time 0 is a cut. The game's zoom and camera go as ever, so its decisions are unchanged; its clamp is
  off during the drawing, the position being kept in the range of the zoom shown without the game's truncations.
- **A critical hit near the map's edge:** its DOLLY ends at half the zoom, so the original cuts its goal to the range
  at that zoom and leaves the camera there while the range goes on opening: at zoom 2 the attack is up to 40 rows (53
  columns at 640) further off the middle than the map's edge demands. **Fix** (`critical_hit_camera.rs`,
  `--no-fix-critical-hit-camera`): in a battle a DOLLY stays at its goal until the zoom has ended. A point within 120
  rows (160 columns) of the edge still can't be in the middle: the picture would show what lies past the scenery.
- **The clamp's flag also shows a developers' aid:** while it is set, a level draws white lines between three reference
  points on its floor (`reference_triangle_draw`, `f_00421af0`), which would show as a triangle on the scenery while
  zoomed. The hook never lets it draw, with no switch. Check: `ReproSave.sh` with a save in a 640-wide room,
  `--widescreen-width 764 --trace`: the log's last lines count no `DrawPrimitive type 2` (line lists).
- **Checking:** `Source/Verify/Repro/ReproCutsceneZoom.sh` (the first cutscene's zoom in and out over the water, whose
  goal lies past the map's right edge at 854); with `--save-screens` of every frame, the water away from the characters
  changes on each. `--log-camera`'s `exact` goes straight to its end, its source `zoom`. A battle replay with a critical
  hit (`ReplayBattle.sh REPLAY --deterministic --log-camera --eased-zoom`: a replay recorded without the setting has it
  off) shows a zoom out with no DOLLY. A battle fitted at 854 shows the plane at a steady zoom. `ReproZoom.sh` runs a
  battle at 640.

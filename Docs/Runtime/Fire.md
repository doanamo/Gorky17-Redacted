# Fire

The fire on a burning character. Direct3D (Metal) only, not in F1's original looks, in battles only. Modules:
`render/fire.rs` (what burns, the fire's box, the camera), `render/renderer/fire.rs` (the passes), `render/fire.metal`
(the fluid and the picture); effect: `Features.md`; cost: `Performance.md`, "Cost of the options". The game's own
flame, which it replaces: `Motion.md`, "The flame and the characters in front".

## What burns
- **The body's faces are taken from the game's mesh routines,** not from its Direct3D draws: those hold only the faces
  turned to the camera, and a fire also stands on the far shoulder. A mesh's point in the world is `MESH_TRANSFORM` (p),
  y up; the camera (`VIEW_TRANSFORM`) comes after it, so the fire knows nothing of the camera until it is drawn.
- **A face's normal points into the body:** the game draws a face when its plane gives at most 0 at the eye.
- **The upper outline and the arms:** faces that have nothing of the body close over them (the body's top over each square
  of a grid a twentieth of its size), from the hips of an upright body on; a body as long as it is high burns along its
  back, from lower down. Arms mostly hang, so faces a little past upright burn too, on an upright body only away from
  its middle: its chest and back would burn as much as its arms otherwise. Steep faces may be further under the body's
  top than flat ones: a hanging arm is under its own shoulder, a flat face there is hidden inside the body.
- **Not a person's head,** nor right beside it: a head on fire reads as a death. The flames cool faster close around
  it, as those of the shoulders would go up its face. Creatures' heads burn.
- **The head is told by its bones,** right in every pose: each point of a model's part holds the bones that move it and
  how far (`ModelPart::weights`). Bones go by number and nothing marks a model as a person's, so `HEADS` lists the
  people's models, from a look at every fighter's in all locations. Most share one skeleton: neck 14, head 15 (caps go
  with it), Trantigne's helmet 16. Hutchens (24), MacFadden (26) and the girl (18, her hair 19 to 22) have their own.
- **Lengths go by the body's size,** its height or two thirds of its length, taken as 1.8 m: a battle's world has no
  scale of its own, and is zoomed differently from battle to battle.
- **The faces are a frame old:** the pass runs at `shadow_texture_upload`'s hook, before the status draw that asks for
  the flame, and a dying body fading out is drawn after it. In the world that is not noticed.

## The fluid
- **Two grids:** the air's flow and pressure on one, the hot gas (its heat, its soot) on another with twice as many cells
  each way. The flow is smooth, what it carries is not, so the fine cells go to the gas; whirls too small for the flow's
  grid are added to it where the gas is hot.
- **Quality** (`--fire-quality`; `Quality::grid`): high has 48 × 64 × 48 cells for the flow, 46 in a body's height; medium
  40 × 48 × 40 (36), low 32 × 40 × 32 (28.75), both with fewer rounds of pressure. The wisps finer than the grid go by the
  cells (`FIRE_DETAIL`) and the pictures' pixels are larger, so a lower level is the same fire in less detail, not
  another one. On the larger pixels a wisp seen once in each stride fell into dots: the lower levels look twice.
- **A step** (1/60 s of the game's clock at high, 1/30 at medium and low): the flow carries itself; heat lifts it, whirls are kept
  turning, noise that repeats in space stirs it; pressure makes it keep its volume (rounds of
  Jacobi, most of them on a grid half as fine each way, from the last step's there, and a few on the flow's to finish);
  it carries the gas (MacCormack, held within the values it came from: plain carrying smears the flames to fog).
- **Flames end by cooling:** heat falls by a constant and by its square, so a flame's length is its speed times how long
  it stays hot. This is what makes it small; less fuel only makes it sparser.
- **The box stands in the world** and follows the body in whole flow cells, taken up by the next step's look-up: nothing
  is resampled, a walking body leaves its flames behind, and the camera moves nothing.
- **Only where there is fire:** the gas is worked out in tiles of 8 × 8 × 4 fine cells that have fuel or are so near hot
  gas that a step can carry it in, about a fifth of them; the air in groups of as many of its own cells within some 8 of
  gas, and rests elsewhere (no difference to be seen). A tile or group left goes on for two steps, or what it held would
  stay in the other of the two grids and come back.
- **All fires go through each stage together** (one concurrent encoder, a barrier after each stage): one fire's stages are
  too small to fill the GPU, and one after the other they mostly waited.
- **Ticks:** a fire is drawn anew 60 times a second, at most three ticks made up for in a frame. Where a step lasts two,
  the picture of the first shows the gas halfway through it (`fire_halfway`: the states before and after, each looked up
  along the flow, so flames move on instead of fading into one another), the second the state after it. So the delay is
  one tick, and the halfway gas needs no memory of its own: it goes into the grid the gas was carried in. Mixing the two
  states along each of the picture's ways instead costs more than the steps saved.
- **Turns:** half the fires are half a tick behind, and of each half every other a tick, so they don't all step in the
  same frames (together they would cost the same). A tick is taken up to a quarter early, or frames as long as a tick
  would have none and then two. What burns is worked out on the CPU and the box moved only for a step.
- **Nothing feeds back into the game,** and none of it uses the game's `rand`.

## The picture
- **Against the depth twin,** in a command buffer of its own after the bodies: a way through the box ends at what is seen
  there. So limbs, other characters and scenery before the fire hide it, and it needs none of the flame's soft depth.
- **Small, then scaled up by depth:** at high a way for 2 × 2 of the twin's pixels at 3× and 3 × 3 at 4.5×, at medium 3 × 3
  and 4 × 4 (`Grid::pixel`). All depths behind the fire's box count as one when scaling: the scenery's painted depths come in steps, which
  otherwise showed as lines across the flames before them.
- **All fires in one pass,** into one texture: a way is hundreds of looks one after the other, so a pass for each fire
  takes about as long at any size.
- **A picture stands** until the next tick or until it is seen from elsewhere (a scrolling camera): at 120 frames a
  second that is half of the drawing, and bodies move too little in between to show at the edges.
- **Colour:** a black body's (Wien's law for three wavelengths) at 1150 to 1960 K by the heat, times the soot: gas that
  has just caught fire is almost clear, as at a real flame's root.
- **Strides must be a third of the finest detail.** The wisps finer than the grid are folded in from noise as the picture is
  made; with strides longer than that they showed as rings around the body, or as dots with the strides' start jittered.
  Cold air is skipped by a coarse map of where there is gas, widened by as far as the noise can move it, always by whole
  strides: ways that start anew at a block's side are all in step there, which shows as a line. Within the map's blocks
  one look at the gas saves the noise's looks where there is none; only the stride must stay short there, or thin fire
  on a surface is missed.
- **Its light:** the gas is summed into 12 lights on the GPU, so the light flickers with the very flames. They light the body by its
  surface's slope (from the depths) and the scenery evenly, as its painted depths come in steps.
- **Laid over** the twin where the game would draw its sprite, in linear light; the shader reads the picture under it
  (`[[color(0)]]`), which a blend cannot do with light and smoke at once.
- **The ground mist** gets a glow from it (`lights::glow`), as from the game's flame.

## When it comes and goes
- It catches in 0.4 s; one on a body that comes into view burning is stepped ahead in its first frame instead. Put out, it burns
  down; on a dead body it goes as the body fades.
- **The game's sprite is drawn instead** in walks (their world is flattened), past the ninth fire at once, and where the
  renderer has no pass.
- **Limit:** a body is no obstacle to the gas, only to the eye.

## Checking
- **What costs what:** `--log-frame-timing` has the fluid and the pictures as buffers of their own, but their times
  overlap with the other passes', and leaving a part out misleads: without the pictures nothing waits for the fluid. To
  time a stage, give it a command buffer of its own and wait for it.
- **What gained nothing:** the noise's curl from a texture made once (its looks are in the cache anyway), and ways that
  pass the resting air a group at a time. Volumes without Metal's own layout (`allowGPUOptimizedContents`) take the same
  memory; the pictures get cheaper by as much as the fluid gets dearer.
- **Memory:** Metal rounds a volume's width and height up (80 × 96 × 80 cells take the room of 128 × 128 × 80), so count
  with `allocatedSize`, not with cells.
- `--log-fire` prints a line per fire and frame: what feeds it, its box, its move, its strength and its place on screen.
- A burning hero: `Build/Game --background --deterministic --skip-videos --level 01__port_trabant --repair-items
  "1200;state Sullivan 1" --save-screens DIR --screens-from 1230 --screens-every 10 --quit-after-frames 1290` (with
  `--saves` and `--game-folder`; `Source/Verify/Inputs/BattleStatusScroll.txt` as `--input` scrolls the camera). Other names for
  `state`: Ovitz, 01tb_garcia, 01tb_garcia2, 01tb_sfinks, 01tb_sfinks2; the Cutter refuses it.
- Death: the console's `weaken` and the turn ended while they burn, with `--no-simultaneous-enemies --no-skip-death-wait`.

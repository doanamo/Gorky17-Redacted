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
- **Two grids:** the air's flow and pressure on 48 × 64 × 48 cells (46 in a body's height), the hot gas (its heat, its
  soot) on twice as many each way. The flow is smooth, what it carries is not, so the fine cells go to the gas; whirls
  too small for the flow's grid are added to it where the gas is hot.
- **A step** (1/60 s of the game's clock, at most three a frame): the flow carries itself; heat lifts it, whirls are kept
  turning, noise that repeats in space stirs it; 18 rounds of Jacobi from the last pressure make it keep its volume;
  it carries the gas (MacCormack, held within the values it came from: plain carrying smears the flames to fog).
- **Flames end by cooling:** heat falls by a constant and by its square, so a flame's length is its speed times how long
  it stays hot. This is what makes it small; less fuel only makes it sparser.
- **The box stands in the world** and follows the body in whole flow cells, taken up by the next step's look-up: nothing
  is resampled, a walking body leaves its flames behind, and the camera moves nothing.
- **Nothing feeds back into the game,** and none of it uses the game's `rand`.

## The picture
- **Against the depth twin,** in a command buffer of its own after the bodies: a way through the box for each twin pixel
  ends at what is seen there. So limbs, other characters and scenery before the fire hide it, and it needs none of the
  flame's soft depth.
- **Colour:** a black body's (Wien's law for three wavelengths) at 1150 to 1960 K by the heat, times the soot: gas that
  has just caught fire is almost clear, as at a real flame's root.
- **Strides must be a third of the finest detail.** The wisps finer than the grid are folded in from noise as the picture is
  made; with strides longer than that they showed as rings around the body, or as dots with the strides' start jittered.
  Cold air is skipped by a coarse map of where there is gas, widened by as far as the noise can move it; skipping by the
  gas found on the way itself missed thin fire on a surface.
- **Its light:** the gas is summed into 12 lights on the GPU, so the light flickers with the very flames. They light the body by its
  surface's slope (from the depths) and the scenery evenly, as its painted depths come in steps.
- **Laid over** the twin where the game would draw its sprite, in linear light; the shader reads the picture under it
  (`[[color(0)]]`), which a blend cannot do with light and smoke at once.
- **The ground mist** gets a glow from it (`lights::glow`), as from the game's flame.

## When it comes and goes
- It catches in 0.4 s; one on a body that comes into view burning is stepped ahead in its first frame instead. Put out, it burns
  down; on a dead body it goes as the body fades.
- **The game's sprite is drawn instead** in walks (their world is flattened), past the sixth fire at once, and where the
  renderer has no pass.
- **Limit:** a body is no obstacle to the gas, only to the eye.

## Checking
- `--log-fire` prints a line per fire and frame: what feeds it, its box, its move, its strength and its place on screen.
- A burning hero: `Build/Game --background --deterministic --skip-videos --level 01__port_trabant --repair-items
  "1200;state Sullivan 1" --save-screens DIR --screens-from 1230 --screens-every 10 --quit-after-frames 1290` (with
  `--saves` and `--game-folder`; `Source/Verify/Inputs/BattleStatusScroll.txt` as `--input` scrolls the camera). Other names for
  `state`: Ovitz, 01tb_garcia, 01tb_garcia2, 01tb_sfinks, 01tb_sfinks2; the Cutter refuses it.
- Death: the console's `weaken` and the turn ended while they burn, with `--no-simultaneous-enemies --no-skip-death-wait`.

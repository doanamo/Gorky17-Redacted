# Fire

The fire on a burning character, on ground set alight, from a flame thrower, behind a rocket, where a Molotov breaks and where something explodes, the smoke of grenades, shots and the guided missile, and the Medusa's jet of plasma. Direct3D (Metal) only, not in F1's original looks, in battles
only. Modules: `render/fire.rs` (what burns of a body, the fire's box, the camera), `render/ground_fire.rs` (the burning
ground), `render/flame_jet.rs` (the flame thrower), `render/fire_burst.rs` (the Molotov and explosions), `render/rocket_trail.rs` (rockets), `render/smoke_cloud.rs` (smoke without fire), `render/plasma_jet.rs` (the Medusa's plasma), `render/blast_fire.rs` and `render/embers.rs` (what explosions and flame throwers leave), `render/renderer/fire.rs` (the passes), `render/fire.metal` (the fluid and the picture); effect: `Features.md`;
cost: `Performance.md`, "Cost of the options". The game's own flame, which it replaces: `Motion.md`, "The flame and the
characters in front".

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

## The burning ground
- **Original:** the Napalm Launcher sets its 3 × 3 tiles burning for three rounds (`Attacks.md`). One object
  (`BurningGround`), made with the first tile lit and gone with the last, draws a "flame" sprite as tall as a man on each,
  which hides who stands there. It stands on the battle's grid alone: `GRID_ORIGIN` and its axes, then `WORLD_TRANSFORM`,
  give a tile's place in the world the bodies' fires are in.
- **One fluid for all of it:** a floor that burns all over, three tiles each way, in a box that goes on at its other side
  (looks and neighbours wrap around, and the noise that drives it repeats a whole number of times). It is laid over all
  the ground that burns, so its cost does not grow with the tiles; that it repeats every three tiles does not show,
  as the finer noise over it does not repeat with it.
- **Noise on a floor is cut at a slant.** The noise's texture repeats along its axes, more than once within a tile at the
  sizes needed, and on an even floor the eye finds the rows at once (among a body's flames it does not). A floor at a slant to the
  axes hardly meets the same place twice. In the fluid's box, which must repeat, the slant is of whole numbers without a
  common repeat within it.
- **The low fire must move slowly.** Gas at the floor hardly rises yet. Folds that move at the speed of the tall flames pass through the floor
  crosswise, and the low fire boils: they change slowly there and rise only above it.
- **The player must see which squares burn,** which comes before looking real: a low fire covers the burning squares evenly and
  fades out softly just inside the area's sides, which stay free, or the line of the grid's cursor is lost in the fire
  on the outer squares; only further inside may flames stand tall, as they would hide the side. Real tongues with bare ground between them did not show the area. The mist beside takes little of the glow for the same reason.
- **A map cuts that out of the fluid** (`fire_map`): for each place how much of the low fire burns there, and whether flames may be tall.
  So a tile catches and goes out by itself without the fluid knowing. Heat must be taken to nothing at the map's end, or
  the flames are cut off along it. How far from the side the fade begins differs along it, by noise (standing still, like the edge of a puddle of
  fuel), and the noise in the flames frays it as they move: at the same distance everywhere it shows as a line, however soft it is. Only inward,
  and by less than a quarter of a tile, or the squares are no longer clear. The ground glows by itself under the flames, so no square has a gap.
- **Tall flames in a low fire:** ground that burns evenly boils like a cloud. In patches the fuel burns hotter than in the low fire around them,
  where the air comes down and in and draws each patch up into a tongue. A floor differs from a body's box in this
  too: nothing flows through it, and the pressure under it is that over it.
- **The same kernels** as a body's, made a second time with the ground's grid worked in (function constants: `Kind`).
- **Its light** is added up once a step on a coarse grid over the ground (`fire_spill`, a light for each tile of the
  fluid): a pixel takes one look, however many tiles burn.
- **The painted ground is up to 0.7 m off the floor** by its depths, in steps of about a tile. What is that near the floor is taken to lie on
  it, or the steps show in the light and as lines across the low fire.
- **Laid over the scene after the last hit's blood and the last rocket's smoke trail,** which the late pass draws first (`Blood.md`), or right after the pass
  without any, and not where the game drew its sprites: that object is gone while the last flames burn down. So are the flame
  thrower's, the Molotov's and explosions'. As in the original, blood lies under the flames, numbers and texts over them.

## The flame thrower
- **Original:** two classes alike, the heroes' Flame Thrower (`HandStream`) and the Reverend Insect's breath (`HandSpray`). Each
  tick starts a particle at the muzzle that flies straight on (16 ticks from the weapon), while the shooter swings from one side of the
  row of three squares it hits to the other. A sprite on each, blue, then white, then yellow. No attack in the game starts the
  other two kinds of stream.
- **The game's particles are the puffs** of fuel that drive the fluid (`FireJet`): the flame has the game's aim, swing and
  reach, which show the squares hit, and `gun_height.rs` keeps it at the muzzle. A cell belongs to the nearest place on the line through them:
  there the air is pulled to the puff's speed, hard at the muzzle, ever less further on, and fuel burns, in ever fewer places.
  Without the pull all along, a stream this thin loses itself within a few cells of such a grid.
- **What tears the flame must fly with it.** At some 4 m/s, noise that stands in the world is passed too fast: it
  averages out in the fluid, and in the picture the flame boils in place. In the fluid the noise is taken by when the fuel there
  left the muzzle; in the picture two sets of wisps are each carried by the flow for 0.16 s, one coming as the other goes.
- **Wisps are drawn out along the way.** Even ones look like a cloud's, or a blast's. They are stretched in the frame of the muzzle, from
  which all of it flies; by places in the world the stretching would slide as the flame swings.
- **One heat all through looks flat:** the fuel's heat falls from the middle to the sides.
- **Its box** is as wide each way as the flame is long, as it swings, and follows it and where the muzzle sends it.
- **Its light** must reach further than the box, and ends at 2.3 m within the room its picture is given: at the box's sides
  it stopped along a line. The slopes of bodies come from the small picture's coarse pixels, which showed as steps in so
  strong a light: they count for less.

## The Molotov
- **Original:** the bottle flies as other thrown things do; its impact makes one standing sprite of "molotov" (`sprite_effect_init`), 18
  pictures of a blast some four men high, over 36 ticks. Whoever it hits burns from then on; the ground does not.
- **Told by the sprite's name** as it is made, as explosions are.
- **Gobs of fuel drive the fluid** (`gobs`), as puffs do the flame thrower's: a few large ones sent up make the ball, others splash over the
  three tiles each way that the blast hits, small drops fly further. They fall and slow down on the CPU and take the air along while they fly.
- **What lies on the ground is one pool,** ragged at its side, that dries up in patches from there inward. Gobs that burn on where
  they land stand there as separate balls.
- **The ball swells** because all hot gas in the box does at first (`FIRE_SWELL`), as fuel that burns at once. Then only heat
  lifts it, and it rolls up and darkens by itself.
- **Its box stands on the ground** (`FIRE_FLOOR`: nothing flows through) and does not move, some 4.5 m each way: large cells, so its
  wisps are finer next to them than the other fires', or it looks like wool.
- **Hot and bright in the middle:** the ball is so thick that only its outside is seen. With one brightness for all heats it is a flat yellow.

## Explosions
- **Original:** rockets, missiles, grenades, time bombs and barrels all call one routine, which makes the Molotov's kind of sprite with
  "explosion1": 11 pictures of flat fire some four men high, no smoke. The Incubus's mine has a picture of its own ("KulaExpl", pale and
  electric), which is no fire and stays.
- **A burst like the Molotov's** with no pool: more fuel sent faster and to all sides, from where the sprite stands, and sparks. Up to four
  bursts are simulated at once; any more get the game's sprite.
- **Smoke is a third value of the gas** beside heat and soot, only in this kind (`FIRE_SMOKE`). Soot goes with the heat, as it makes flames glow; smoke is what
  gas leaves as it cools, and it stays, so tiles, air and the picture's map follow it too. It must not come in the first tenth of a second, or the
  ball is wrapped in it before it has burned. Smoke that is cold hardly rises, so it is given a lift of its own.
- **Black smoke needs light on one side.** Dark all over it is a hole in the picture, and lit from right above it is one grey, as the camera looks
  down on it: it is lit from the side and above. How much of that light the smoke hides is worked out with the gas and kept as its
  fourth value; looked for on each way of the picture it made most of the cost.
- **The fire's light on it** reaches only what no smoke hides, or the whole ball turns brown.
- **Its wisps are coarser** than flames' and drift slower, so ways take longer strides through smoke alone, and step back where they meet a flame.
- **The player must see the squares again:** it thins out from 0.9 s on and is gone after 2.9 s.

## Rockets
- **Original:** one class (`Rocket`) for Jet Elmer's, the SmokeRider's and the rocket launcher's: a flat animated flame on its tail, and a trail, an
  object of its own that outlives it: a ring of 32 white puffs that jitter in place. The guided missile and the Fang's shot (a blob of poison, no
  rocket) have trails of the same class: the missile's is a cloud of smoke here (below), the Fang's stays.
- **A burst with smoke fed along its way** (`FIRE_TRAIL`): each step the nozzle shoots a few puffs of hot gas backwards, spread over the way it came since
  the last. They burn for less than half a metre, and what cools is smoke, all at once.
- **Its box does not follow it.** A rocket flies straight, from a known start to a known end, so a long box turned along that way stands on the ground from the
  first frame, and the smoke stays where it was left. Its cells are larger for a way too long for it; only the tiles with gas cost anything.
- **The flame must start sooty.** Fresh gas is clear, as at a flame's root, and at a rocket's speed it begins to glow only far behind the nozzle.
- **Noise by places in the world,** not by places in a puff: each step's puffs are new ones, and every stretch of the trail would look the same.
- **Pale smoke fades by getting clearer.** Eaten away by noise, as the black smoke, it breaks into crumbs. It widens by a slow swelling: the whirls that mix
  air into a stream this thin are smaller than the cells.
- **Its light is known, not summed up:** the flame is a few cells in a long box, which the lights' coarse looks miss or hit by chance.
- **Drawn before the explosion,** which covers its end. The game's flat flame is drawn with no size (`ROCKET_EXHAUST_SIZE`), as one routine draws it and the rocket.

## Smoke without fire
- **Original:** the stun and the gas grenade make one standing sprite of "smoke1" where they burst (`sprite_effect_init`), over twice as high as a man and gone within a second, the gas grenade's
  tinted green; the pistol, the rifle, the shotgun and the dart gun a small "smoke2" before the muzzle for a few ticks. Told by the sprite's name as it is made, in the
  colour it is given, which must be turned into linear light or the green goes yellow. The stun grenade's flash ("stun") and the nitrogen thrower's jet are no smoke and stay.
- **An explosion's fluid without heat** (`FIRE_COLD`): puffs give off smoke instead of burning, take the air along as gobs do and are slowed by it.
- **Cold smoke needs something to keep it rolling.** Heat turns an explosion's over; without it the cloud stands still, like cauliflower, as soon as its puffs are
  spent. So it is stirred by whirls as large as its billows and given a lift of its own. Its finer wisps are coarser and weaker than black smoke's, which made it look like foliage in green.
- **A shot's is the same in a box a few times smaller** (`SHOT_SCALE`), lengths and speeds alike. The sprite knows no direction: the puff is blown from the attack's
  tile to its target's (`attack_effect_start`, which comes before any of these sprites).
- **The guided missile's** is a cloud too, not a rocket's trail: it falls straight down from far above, and a trail's box lies along the ground. It is fed as it passes through a box over its target.
- **The squares again:** a grenade's thins out from 0.45 s on, as the next turn's grid comes up soon after.

## The Medusa's jet of plasma
- **Original:** her stun attack (her Short Attack) hangs a gun's flash model on her mouth (the attachment `paszcza`) with the pictures "gas" for some 1.7 s: a jet with a white core, streaked along its way, in a
  wide lemon sheath, that swings with her head, mostly past whom she hits. It is a step of her action queue (`ACTION_EFFECT`), not an effect object, and no other attack has these pictures, so they tell it (`Character::hung_gas`).
- **It stands where the flash would be:** `object_draw` is asked to draw the model with its place already in `MESH_TRANSFORM`. The model is two crossed pictures along its x axis, with the tip at 0 and her mouth at
  the far end; its mesh has a scale of 8 of its own, which is not in the matrix yet.
- **It must not look like smoke.** As a cloud that glows it read as poison. So it is a flame thrower's jet (`FIRE_JET`) with `FIRE_PLASMA`: it hides nothing and only adds light, has no weight, and is out within a few hundredths of a second
  of leaving the stream. Its colour goes by its heat: lemon at its sides, a white core, and knots of light that stand near her mouth as in a rocket's exhaust.
- **Stiff, not a hose:** at its real speed a jet lags behind her swinging head and bends. What flies is drawn back in line with her mouth, and only the fluid around it trails. The streaks go by the
  jet's own axis: by the torn gas's flow they turned to wool.
- **Its light** is given to `lights.rs` as a gun's is (`Light.md`, "Light from attacks and fire"); the fire's own, which is orange, is off for it.

## What an explosion or a flame thrower leaves burning
- **Original:** nothing. The port's fire does no damage, so it must not be taken for the napalm's: flames that stand apart on bare
  ground, no low fire that fills the squares.
- **The squares are the hit's own** (`weapon_hit`, `Item::hit_tiles`), fewer than nine where the shape is cut off. A barrel's hit comes half a second after its
  explosion, and the shot that sets it off is a hit on the same square: so the squares are looked up as the patches catch, under
  the explosion's ball, and hits on fewer than four do not count.
- **A burst whose gobs lie still** (`FIRE_REMAINS`), in a low box with finer cells: a gob that does not fly leaves the air alone, and only burns. One lies on each
  square, the others against these, so that the patches are uneven. They shrink as they burn down.
- **Small flames need calm air.** Stirred and folded as a blast is, they roll up into lumps that look like clouds; with
  less of each they stand up as tongues.
- **A patch must keep burning at its root:** where the noise may put a small one out altogether, its flames float over the ground.
- **A flame thrower's squares** are asked for as its effect starts (`attack_effect_start`), as its hit comes only halfway through the
  swing. Each patch catches as the stream's particles pass over it, so the fire follows the flame across the squares. Fewer patches than an
  explosion's, for fewer squares: all of them on one to three squares would be a single blaze.
- `--log-fire` prints the squares it found.

## Embers
- **Original:** none, from explosions, flames or napalm.
- **No part of the fluid:** a burst's box is too small for how far they fly and gone after three seconds, so they are squares
  added to the picture. They come with the game's flat explosion too, and have their own switches (`--no-explosion-embers`, and `--no-fire-embers` for a flame thrower's and napalm's).
- **Even sizes, evenly spread, look like confetti.** Most are tiny and soon out, a few large and long-lived; most fly in a few narrow sprays, and
  the chunks break where they land, so pieces lie in groups.
- **An ember's way is worked out once,** as it is thrown: a throw slowed by the air has a formula, and a bounce starts another. So the frame
  rate changes nothing, and nothing is stepped. They know the battle's flat floor only, not what stands on it: one that lands inside
  scenery is hidden by its depth.
- **A flame thrower's flame sheds them** from the game's own particles, each on along its particle's way, as many a second as the flame is full, by the
  clock and not by the frame. Napalm throws a smaller, slower lot than an explosion as its hit lands (`weapon_hit`).
- **The painted floor's depths come in steps,** so an ember at the floor's own depth would be cut in places: they are drawn a little nearer to the camera.
- **They are drawn before the bursts' fire is laid over the scene,** so the smoke hides those behind it, and also those in front of it.
- **Checking:** the grenade below ("Checking"), with `--quit-after-frames 2100`: they fly from frame 1480 on.

## Scorch marks
Module: `render/scorch.rs`, `scorch.metal`; the original leaves none. They need no volumetric fire.

- **Drawn over the painted scenery before the bodies,** right after the background's plane and its animated sprites, by the map's own depths. So
  nothing has to tell characters from scenery, and the game's squares, shadows and blood, the clouds' shadows and the mist lie over a mark as over
  the ground. Where the plane isn't used (the original's looks, another filter) there are none.
- **Only at its own height:** the depth of a pixel says how high it lies over the mark's ground (`Light.md`, "Cloud shadows"); past about a
  quarter of a man's height over or under it there is no mark, so crates, walls and lower floors stay clean while kerbs and rubble take it. The mark's height
  is the middle one of what is painted around its place, or the location's ground where something tall hides the place.
- **Its shape goes by the even ground,** not by each pixel's own depth, whose steps would cut it into bands.
- **Its place** comes from the battle's grid as the game's picking sees it (`grid_on_map`), which also holds in the battle without perspective.
- **Check:** `--repair-items "360;scorch 7 9"` leaves a mark on that tile without an explosion (`--level 03__museum_stairs` has a statue, a console and stairs to
  test the height); `--log-fire` prints each mark's place and height. A real one: the grenade under "Checking".

## The fluid
- **Two grids:** the air's flow and pressure on one, the hot gas (its heat, its soot) on another with twice as many cells
  each way. The flow is smooth, what it carries is not, so the fine cells go to the gas; whirls too small for the flow's
  grid are added to it where the gas is hot.
- **Quality** (`--fire-quality`; `Quality::grid`): high has 48 × 64 × 48 cells for the flow, 46 in a body's height; medium
  40 × 48 × 40 (36), low 32 × 40 × 32 (28.75), both with fewer rounds of pressure. The wisps finer than the grid go by the
  cells (`FIRE_DETAIL`) and the pictures' pixels are larger, so a lower level is the same fire in less detail, not
  another one. On the larger pixels a wisp seen once in each stride fell into dots: the lower levels look twice, in longer
  strides. The ground's box is 64 × 32 × 64, 48 × 24 × 48 and 40 × 16 × 40, a flame
  thrower's 72 × 48 × 72, 56 × 40 × 56 and 48 × 32 × 48 in slightly larger cells than a body's, a Molotov's and an explosion's
  64 × 72 × 64, 56 × 64 × 56 and 40 × 48 × 40 in nearly twice as large ones, an explosion's the largest, a rocket's trail's 160 × 40 × 32,
  128 × 32 × 24 and 96 × 24 × 24 in cells about as large as a Molotov's, a cloud of smoke's 64 × 64 × 64, 48 × 48 × 48 and 32 × 32 × 32 in cells about as large as an explosion's.
- **The gas takes a byte each** for heat and soot (and an explosion's smoke and its shade), which all lie between 0 and 1: fetching it is most of a picture's work,
  and half floats took over a third longer with nothing to be seen for it.
- **A step** (1/60 s of the game's clock, at most three a frame): the flow carries itself; heat lifts it, whirls are kept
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
- **Turns:** every other fire is half a step behind, so at 120 frames a second they don't all step in the same frames.
  What burns is worked out on the CPU and the box moved only for a step. A step is taken up to a quarter early, or
  frames as long as a step would have none and then two.
- **Off the screen** a fluid rests: a body's starts anew, already burning, as it comes into view, the ground's goes on.
- **In the original's look in the window** (F1) the fluids go on without pictures (`fire::go_on`, before each such frame), so
  the fires are at their full strength as F1 goes back, and one that starts, moves or ends meanwhile is as far on as the game.
  What burns is noted from the original's drawing too (`followed`), and the game's own flames are drawn. What the
  port's wide frame shows beside the 640 one counts as on the screen. The game's Direct3D draws reach the pass's hook in that
  look, the Software Renderer's never do, so the pass itself can't do it. The original's picture drawn over the port's
  frame in a fade, or for a screenshot, is no frame of a fire's: counted as one, the bodies' flames seem not asked
  for and die down. The embers go on the same way.
- **Nothing feeds back into the game,** and none of it uses the game's `rand`.

## The picture
- **Against the depth twin,** in a command buffer of its own after the bodies: a way through the box ends at what is seen
  there. So limbs, other characters and scenery before the fire hide it, and it needs none of the flame's soft depth.
- **Small, then scaled up by depth:** at high a way for 2 × 2 of the twin's pixels at 3× and 3 × 3 at 4.5×, at medium 3 × 3
  and 4 × 4 (`Grid::pixel`). All depths behind the fire's box count as one when scaling: the scenery's painted depths come in steps, which
  otherwise showed as lines across the flames before them.
- **All fires in one pass,** into one texture: a way is hundreds of looks one after the other, so a pass for each fire
  takes about as long at any size.
- **Only the outline of the box** (with room for its light) is drawn on screen, about two thirds of the rectangle around it, so
  the light must be nothing there, or its end shows as a hard line. By the place that is lit it can't be faded, as the painted
  ground lies too far off the floor. The other fires' lights have a reach of their own. A body's fades by how near the way passes to
  the middle of that room, measured by the ball (stretched to the room) that fills it: its outline is round and lies within the box's from everywhere.
  The length of the way through the room won't do, whatever body burns: along a side seen edge-on, as in the middle of the screen, it goes from nothing to
  all at once. The fade comes after the light is held back from white, which would undo it where a fire flares up.
- **A picture stands** until its fluid takes a step or it is seen from elsewhere (a scrolling camera): at 120 frames a
  second that is half of the drawing, and bodies move too little in between to show at the edges.
- **Colour:** a black body's (Wien's law for three wavelengths) at 1150 to 1960 K by the heat, times the soot: gas that
  has just caught fire is almost clear, as at a real flame's root.
- **Strides must be a third of the finest detail.** The wisps finer than the grid are folded in from noise as the picture is
  made; with strides longer than that they showed as rings around the body, or as dots with the strides' start jittered.
  Cold air is skipped by a coarse map of where there is gas, widened by as far as the noise can move it, always by whole
  strides: ways that start anew at a block's side are all in step there, which shows as a line. Within the map's blocks
  one look at the gas saves the noise's looks where there is none; only the stride must stay short there, or thin fire
  on a surface is missed. What folds the wisps and what frays them are fields of one texture, the second twice as fine: one look for both.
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
- **A picture alone does not fill the GPU:** it takes as long as its longest ways, whatever else is saved. To compare
  variants, draw it several times over side by side in one pass and divide.
- **What gained nothing:** larger pixels than now once the gas is in bytes; the noise's curl from a texture made once (its looks are in the cache anyway), and ways that
  pass the resting air a group at a time. Volumes without Metal's own layout (`allowGPUOptimizedContents`) take the same
  memory; the pictures get cheaper by as much as the fluid gets dearer.
- **30 steps a second** with a state worked out in between look the same but save little: the fluid takes a quarter less,
  the whole fire some 4 to 7 % less, as two thirds of its time are the pictures.
- **Memory:** Metal rounds a volume's width and height up (80 × 96 × 80 cells take the room of 128 × 128 × 80), so count
  with `allocatedSize`, not with cells.
- `--log-fire` prints a line per fire and frame (0 is the ground, numbers from 4294967296 on are flame throwers, from 8589934592 on Molotovs and explosions, from 12884901888 on what these leave burning, from 17179869184 on rockets' trails, from 21474836480 on smoke without fire, from 25769803776 on the Medusa's plasma): what feeds it, its box, its move, its strength and its place on screen, and `unseen` in the original's look.
- F1 with a fire: an `--input` file with two `<frame> key f1` lines and a run without them; from the way back on, the log's points and strengths are the same frame for frame.
- A burning hero: `Build/Game --background --deterministic --skip-videos --level 01__port_trabant --repair-items
  "1200;state Sullivan 1" --save-screens DIR --screens-from 1230 --screens-every 10 --quit-after-frames 1290` (with
  `--saves` and `--game-folder`; `Source/Verify/Inputs/BattleStatusScroll.txt` as `--input` scrolls the camera). Other names for
  `state`: Ovitz, 01tb_garcia, 01tb_garcia2, 01tb_sfinks, 01tb_sfinks2; the Cutter refuses it.
- Burning ground: `--repair-items "300;burn 10 14"` in `--level 01__port_park` sets the tiles around 10, 14 alight as the
  launcher does (more `burn`s for more); with `Source/Verify/Inputs/BattleEndTurns.txt` as `--input` it burns out in the third round.
- A flame thrower: `Source/Verify/Repro/ReproBattle.sh --repair-items "1000;equip cw_flame_thrower.s Sullivan;ammo ca_napalm.s Sullivan 9"`
  with `Source/Verify/Inputs/BattleFlameThrower.txt` as `INPUT` burns the spider from frame 1395 to 1580. With `cw_napalm_launcher.s` and the same ammo it is napalm, which hits shortly before frame 1480. With `1000;equip cw_molotov.s Sullivan` it is a Molotov, from frame 1450, with `cw_grenade.s` an explosion, with `cw_bomb_stun.s` or `cw_gas_grenade.s` a cloud of smoke, from frame 1455, with `cw_missile.s` the guided missile, from 1408, and with
  `cw_shotgun.s` and `ca_shotgun_ammo.s` a shot's smoke, from 1427. The Reverend Insect's
  breath: `--level 04__city_hotelroof` with `BattleSqueaker.txt`, from frame 1190.
- Rockets: `--level 01__port_courtyard --skip-dialogues` with `Source/Verify/Inputs/BattleEndTurns.txt` as `--input`: the SmokeRider fires at frame 830, and Jet Elmer
  at 880 and twice from 1074 on in `--level 04__city_factoryentrance`; `ReproRocket.sh --skip-dialogues` has the launcher's at 780.
- The Medusa's plasma: a replay in which she stuns (`attack medusa medusa_s` in its `replay.txt`), with `ReplayBattle.sh REPLAY --from "N heroes" --to "N enemies" --deterministic --effect-lights`. As an enemy
  (`--level "03__museum_medusa'sdeath"`) she prefers her other attack.
- Death: the console's `weaken` and the turn ended while they burn, with `--no-simultaneous-enemies --no-skip-death-wait`.

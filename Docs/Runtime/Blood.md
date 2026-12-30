# Blood

Modules: `game/motion/blood.rs` (the game's side), `render/blood.rs`, `render/blood/spray.rs`, `render/blood/film.rs`, `render/blood/bodies.rs`,
`render/renderer/blood.rs`, `render/blood.metal`. Setting `fluid-blood`; only with the background's plane, so not in the original's looks or with another filter, where the
game's own blood is drawn.

## The original
- **A hit makes a ParticleHit** of some 15 particles at the wound, all of one size, in a fan of 216° toward the attacker's side. They fall, shrink
  2% a tick, turn into a splat on the ground and are gone in about a second.
- **Every character bleeds the same:** the count, size and speeds are the game's tuning variables, not the character's or the hit's.
- **The wound's height is one tuning variable, scaled by the location's character scale** (`CHARACTER_SCALE`), which differs between locations. Taken
  as fixed, blood began far over the smaller characters of the museum's stairs.
- **The game's rand() sequence also decides hits,** so the original's init must still run. Its particles live out their time unseen; the port's
  blood uses a generator of its own.
- **A drop in flight** has "RedCircle"'s frame 1 or 2 (solid blobs), a landed one frame 3, a splat whose alpha thins halfway out and thickens
  again at the edge. `--dump-textures` shows them (64×64 ARGB 4444).

## How much
- **It all stays** until the next location is loaded, so the usual hit spills only about an eighth of a litre (`spray.rs`, `PARTICLES`): with much
  more, a dozen hits cover the floor.
- **People spill half of that:** the heroes and the human enemies, whom the fire knows by their models too (`fire.rs`, `HEADS`).
- **A creature spills by the root of its body's volume** against a man's, from a quarter (a Judge's child) over a half (a hound) to one and three
  quarters (a Garcia and all that are larger). By the volume itself the largest would spill over ten times as much, by its height a hound more
  than a man.
- **The volume within the model's faces** is measured once per model in a location, as the game first draws it: it is the same in every pose, where a
  box around the body grows with an outstretched arm. The models are broader than life (Sullivan 0.135 m³). A creature not drawn yet spills
  the usual, and so does every creature with the scenery's light, the rim light, the light on the models, the flames behind characters and the volumetric fire all off.
- **Characters are drawn larger in some city battles** (`Motion.md`), and there the same creature measures and spills more.

## In flight
- **A liquid of particles** (double density relaxation: Clavet, Beaudoin and Poulin, 2005) in steps of 1/120 s: neighbours too near push each
  other away, those a little further off draw each other in. So what leaves the wound together flies as threads and sheets that tear into
  drops. Fine specks beside them feel only gravity and the air; a few drips follow from the wound.
- **Jets, each with its own nozzle:** particles packed together at the wound burst like a firework, and jets the opposite way from one point
  cancelled each other, so each starts a little out from the middle on its own side.
- **All motion between neighbours is damped,** also where they part: damped only where they meet, a drop at rest shook itself to pieces.
- **Most of it flies away from the attacker,** a good third back, unlike the original's, which all goes toward the attacker.
- **Its simulation costs next to nothing** (a hit has a few hundred particles for half a second); drawing it costs a fixed bit, for a pass of
  its own.
- **Drawn as one surface:** the particles are summed up in a picture, tested against the scene's depth one by one, and where the sum passes a
  threshold there is liquid. It is laid over the scene after the bodies and before the volumetric fires.
- **Drawn larger and brighter than life:** true to size a drop is a pixel or two wide, less from afar, and one lit as the ground is lost in the
  dark and in the lens's blur. So each has a least size in the game's pixels (specks less, by the root of their size), and its red a floor
  under its light; only its shine follows the place's light, as with a floor it looked like glass beads. Each is drawn out along its way
  and narrows toward its tail, without which single ones were rods. What lands is the true amount.

## On the ground
- **A thin film** on a sheet of cells of 9.4 mm over the battle's grid (32 tiles each way, 96 cells a tile), in patches of 64 × 64 made where blood
  falls. Nothing flows on it: a drop leaves its mark as it lands, and only patches in which blood landed go to the GPU again.
- **A drop spreads once, as it lands:** its mark has room up to a depth that is greatest in the middle. What finds none, as wet blood already stands
  there, goes over a wider and slightly deeper mark, until all of it fits. So drops on each other join into a puddle that grows at its rim,
  and no blood is lost.
- **Why no flow:** simulated as shallow water, the film took most of the blood's time on the game thread, for over a second after each hit, as its
  patches were stepped, turned into pictures and uploaded in every frame. A drop's mark hardly changes after it lands, so
  settled blood looks almost the same without it. What is missing is the last creep outward after landing, and blood drawn into the painted joints.
- **Ragged rims:** a drop's mark runs out further some ways than others, the more the harder it fell, and is longer the flatter it came in; and
  the ground lets blood run out further in some places. Particles that land hard throw up specks.
- **It dries in the shader,** from the time each cell was last wetted: the thin first, a puddle in about half a minute, from wet and red to dull and brown.
  Fresh blood lies over blood that has set, and wets it again.
- **A battle has room for 700 patches;** past them ground without blood takes none.

## Drawing the film
- **Over the painted scenery before the bodies,** as the scorch marks (`Fire.md`), so the squares, shadows, characters, clouds' shadows and mist lie over it.
- **Only where the scenery lies at the ground's height:** the painted ground is up to 0.7 m off the grid's floor, so its height is found at each
  tile's corner, and blood is left out where a pixel's depth says it is a crate or a wall. Blood that would hit a wall is lost behind it.
- **The view is worked back from the pixel** to the grid through the game's own camera. One battle (`01__port_heavy`) has no perspective: its world is
  flattened, the floor upright in it and height only nearness, so "up" comes from how much shorter a tile is down the picture than across.
- **A floor under its light:** lit as the ground alone, a puddle in the dark was a black hole.

## The late pass's order
- **The late pass draws in list order, newest first:** `location_frame` walks the object list from its head, and every
  new object goes there (`world_object_add`, and copies of its linking inlined elsewhere, such as the attack code and
  f_004dc490). So a hit's blood drew over everything made after it: a later hit's damage number, the turn text, an
  explosion. The port moves the ParticleHits to the head before each frame's draw, from `draw_screen`: the main loop calls it outside
  every walk of the list (`location_frame` itself also runs inside location changes). The other objects keep their
  order.
- **World sprites are drawn one behind:** `sprite_draw_world` first draws the sprite queued before it
  (`sprite_batch_flush`), then queues its own; `location_frame` draws the last one after the late pass. Texts
  (`draw_menu_text`) are drawn at once, so the sprite queued just before a text is drawn over it. With the blood moved
  first, an explosion's sprite came right before the rocket's damage number and covered it. The port draws the queued
  sprite before each text and after each hit's drops, and lays the volumetric fires that are no body's over the last of them. From
  a simulated explosion on, a smoke trail of the game's (one that no simulated smoke stands for) is drawn first too, as the ball covers its end; not before, as the objects are
  ticked in the same order and a trail ahead of its rocket lives a tick longer.

## Checking
- **A real hit:** `ReproBlood.sh` (a shotgun on the spider, at frame ~1125); `--no-fluid-blood` for the original's.
- **Anywhere:** `--repair-items "400;bleed 7 9"` spills a usual hit's blood over a tile, `bleed sullivan` a hit's from
  the level's fighter of that name, as much as it would spill. `--level 03__museum_stairs` with `--no-ground-mist` shows a tiled
  floor, the stairs and a statue; `--level 01__port_heavy` is the battle without perspective.
- `--log-fire` prints each hit's place, way, amount and ground height, and a creature's volume.
- **The order:** `ReproRocket.sh` with `--save-screens` from frame 1488 shows the number "38" over the explosion; `--log-objects` lists the
  order (`--no-fluid-blood`: the original's).
- **The `rocket` group** counts the game's own particles, which still tick.

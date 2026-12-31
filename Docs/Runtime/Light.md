# Shadows and light

## Shadows
Direct3D (Metal) only; the Software Renderer draws the game's shadows unchanged. Entry points: `render/shadows/map.rs`
(default), `render/shadows/resolution.rs` and `render/shadows/penumbra.rs` (the game's shadows, sharper and soft-edged).
Effect: `Features.md`; costs: `Performance.md`, "The shadow pass".

### How the game draws its shadows
- **Real silhouettes:** per caster the game projects the bounding box from the light onto the ground to claim cells of
  an 8 × 8 screen grid, then rasterises the caster's mesh triangles from the light into a byte buffer (0/1 per point)
  covering the whole screen.
- **Texture:** once a frame, after the 3D scene, each used cell's 2 × 2 buffer blocks become one texel of five grey
  levels; the cells are drawn as textured squares (depth test on, no depth writes) after the characters. The buffer side
  is twice the texture side; at 256² a texel is about 2.5 × 1.9 screen pixels, and the only softening is the 2 × 2
  shrink and texture filtering. The texture is recreated at half size on a display-mode change.
- **Culling:** Direct3D culls nothing; the game drops back faces itself before submitting, so only camera-facing
  triangles reach Direct3D. Shadow maps therefore hook the game's face loops to see every face.
- The per-frame double object draw is read from the decompile only, not run-tested.

### The game's shadows sharper and soft-edged (`--no-real-shadows`)
- **Resolution:** raising the texture size argument is enough; everything downstream (buffer, fill scale, shrink
  routine, cell coordinates) follows it.
- **Rewrites:** the game relocks the shadow texture every frame, so a stale texture must never be refilled while an
  earlier draw of the open pass still reads it.
- **Soft edge:** grows with distance from the caster's feet; levels 0x40..0xff reproduce the game's texels exactly, and
  under half a texel of radius the texel is the game's.
- **Known gap:** a soft edge reaching a cell the game did not mark used is cut at the cell border (cells cover the
  projected box, not the blur).
- **Check:** a penumbra just above 0 must give the same pictures as 0.

### Shadow maps
- **Depends on the penumbra hook** (`penumbra.rs`, `caster`) for the casters' feet, as do the depth of field, the mist
  and the dust, so it notes them whatever `soft-shadows` and `shadow-penumbra` say. `soft-shadows` is the game's own
  shadows' alone; `shadow-penumbra` is the light's size too, 0 a hard edge. With `--no-real-shadows --no-soft-shadows`
  nobody notes the feet. Check: a deterministic battle replay with `--soft-shadows` and with `--no-soft-shadows` gives
  the same pictures.
- **The feet are the model's origin** (the character's place) on the ground, not the middle of the box the game
  projects: the box is the pose's, so it follows what the pose reaches out with. In Garcia's roar (arms thrown forward)
  its middle moves by up to 9 of the model's 12 units of width, over 20 pixels on screen, which would slide the shadow's
  depth anchor and soft edge while the feet stand still. Some poses leave the origin outside the box: Garcia's lunge by
  half a unit, an animation of two units in `01__port_silos` by up to 11. The feet are then the footprint's nearest
  point to the origin, so they never jump; at the box's middle, 57 pixels away for Garcia, the light from the scenery
  changed too and the whole body flashed with each blow. Check: `--log-shadow` `feet` lines (Garcia's x stays within a
  few pixels of its place, in the Trabant battle's roar and through its attack in a replay).
- **Character depth** is linear: screen z = 0.998 × camera depth, so screen points map back to camera space exactly.
  Battles use a perspective camera, walks an orthographic one.
- **The walk is a flattened world:** characters stand on a plane at depth ≈ 0.50 facing the camera (height toward the
  camera); painted ground behind that plane lies ≈ 0.02 deeper, so a shadow there can land up to ~30 px from where the
  game's flat world would put it. The walk light is effectively a direction (sun); the battle light a single point.
- **Scenery depth has no known encoding:** the game writes each location's depth picture as A · value / 65536 + B with
  A, B from the location settings, but the first battle (no settings) encodes it differently and nothing in the data
  gives the line. It is therefore measured at run time from the Z-buffer under each caster's feet before it draws, and
  restarts per location load. Slopes differ by location (the first battle 0.90, the lab's generator entrance 1.32), so a
  refit from slope 1 alone can settle on the feet of two heroes at near depths and drop back to slope 1, moving every
  shadow off the ground once one of them walks; each refit therefore also refines the previous line and keeps whichever
  holds more samples. Three samples are enough for a slope, so the first frame of a battle (three heroes' feet) has it;
  waiting for a fourth moved the shadows once, a fraction of a second in. Check: `ReplayBattle.sh` of a
  `05__lab_generatorentrance` battle with `--log-shadow` (`scenery line` stays near 1.3).
- **Feet behind scenery measure what hides them, not the ground**, so they are left out: the scenery's Z there lies 0.016
  or more before the feet's own, while the ground under feet in view is never more than 0.013 before them. That the hidden
  ones scatter and lose to the ground's samples does not hold where a location's first feet all pass behind one thing:
  the line jumped between the silos' tops and the water while the boat of the arrival sailed behind them (their shadow
  went out at once), and in the observatory the telescope took the heroes' shadows off the floor. A refitted line is
  also eased in over about half a second, never jumped to. Check: `--log-shadow` with `OpeningClicks.txt` (`scenery line`
  goes from 0 to an offset near 0.020 once and stays) and `--level 03_museum_observator` with clicks behind the
  telescope.
- **Each character stands at its own depth against the painted ground:** the scenery's Z under a character's feet lies
  off the location's line by an amount of its own, the same wherever it walks (museum guard battle: from −0.0052 to +0.0062
  in Z, the Z-buffer's steps being 0.0023; the Trabant battle's far left Garcia +0.0101; a barrel on the raised plate in
  `01__port_silos` −0.0144). The drawn model agrees with its box (its
  lowest vertex is off by the same amount), so the game places characters in depth only well enough for the Z test. With
  one line for all, the ground rebuilt around such a character lay above or below its feet and its shadow started up to
  a dozen pixels off them, in some battles and not others. So each caster's feet depth and the ground's depth under them
  are kept (eased, only from feet on visible ground), its offset taken against the current line so a refit changes
  nothing at the feet, and the shadow pass bends the line toward it, weighted by 1 / distance² from the feet. The offset
  is measured against the ground as the shadow pass smooths it, not the raw Z-buffer: an idle character's feet sway
  across the picture's steps, which flipped a raw offset by a whole step and slid its shadow back and forth every few
  seconds. Offsets count up to 0.015 (feet behind scenery lie 0.02 off or more). A caster left without its offset also
  loses most of its shadow in a battle: the ground at its feet passes for a lower floor ("Not through floors"), and as
  the line is refitted while others walk, the shadow can come and go. Check: `--level 03__museum_guard` or
  `01__port_trabant` with `--shadow-strength 2`, the feet at frame 600; `--log-shadow` `ground` lines (each caster's
  `off the line`).
- **Depth pictures have ~8 bits**, so the ground rebuilt from them is a staircase, and a shadow on it gets its steps, however
  fine the shadow map is: broad ones where the depth changes slowly (20 pixels tall in the port chief's room), and in the
  small rooms, where a low camera looks along the floor, one or two whole steps with every row. A limit on how far
  neighbours may differ therefore can't tell a slope from an edge: it switched the smoothing off just there. So each
  depth is the line through those around it, at any slope, up to a jump unlike the steps on both its sides, and is carried
  on between the pixels along that line. The same goes for the half-resolution light's upscale: it goes by whether a
  pixel is a character's or the scenery's, and only then by depth. Check: `--level 01_port_castle` (and `04_city_shop`,
  `01_port_chief`) with `--shadow-strength 2`, the shadow's edges at the feet.
- **Beside an edge, the depth of the surface seen** (`seen_scenery`): this ground is worked out from the game's depths, whose
  hulls stick out over the floor beside what they belong to. Where the upscaled depths say a pixel is floor and the
  game's there are the thing before it, the ground is carried on from the nearest game pixels on the surface seen; else the
  shadow stops short in steps of a game pixel. Attacks' light takes the same ground. Check: a hero's shadow beside the panel of the
  observatory's telescope, or behind its bracket (`--level 03_museum_observator`, where the heroes come in).
- **On the ground, the characters' own:** the painted depths agree with the ground the characters stand on only to within
  a step or so. Where they lie within 1 unit of it (fading out to 2.5), the shadow falls on the characters' ground itself;
  walls, crates and lower floors keep their painted depth.
- **On animated scenery** the shadows need its depths right: "Animated scenery" below.
- **Scenery or character?** The twin's depth against the scenery's says it (`before_scenery`): so the
  twin must have the very depths the shader looks up, the upscaled ones also under animated scenery, or the steps in a
  floor get a body's lighter shadow, as rows of light dots.
- **Second-depth mapping:** only faces turned away from the light go into the map, so bodies don't shade themselves from
  their own far side while heads, shoulders and other characters still cast.
- **Casters out of the view:** the game draws a model only while its pose's box is in the view (`box_in_view`), but
  the map takes the casters' faces as they are drawn, so the shadow of who stands just past the frame's edge went out
  whenever a pose's box left the view and came back with the next: a flicker, most of all in the ground mist, and
  worst for a flying enemy, whose shadow falls far from its body. So where the shadow falls decides alone (the game's test
  in `shadow_project_caster`), and such a caster is drawn as if across the edge: the map gets its faces, the picture
  none. Check: with `--log-shadow`, each object of a `camera obj` line has a `mesh obj … caster true` line in that frame.
- **Map cracks:** a model's animated pieces leave gaps up to 4 texels; the map is morphologically closed. The
  map holds every caster, so points outside it are lit.
- **Soft edge:** that of a light with a size (percentage-closer soft shadows): a first search finds how
  far above the point the casters before the light are, and the light is averaged over an area 0.06 of that distance in
  radius. The areas lie on the ground, in lengths that don't depend on the model: a circle in the map or on the screen
  would be wrong wherever the ground is seen, or lit, nearly edge-on (low cameras; the walk's flattened world). They are never
  smaller than a pixel's footprint there. On bodies and crates the area lies in the map instead (`BODY_EDGE`), each point
  held to the surface's own slope there, or over a wide edge a flat side shades itself. Each pixel turns its sample points differently: a fixed pattern shows as bands.
- **The light is worked out at half resolution** and scaled up: only the low-resolution samples of the same surface are
  blended (on characters within 0.0005 of the pixel's depth, on scenery within 0.014, over one pixel's change along a
  low camera's floor), else the nearest in depth. A plain bilinear upscale leaves halos along the
  characters' outlines and streaks along shadow edges by the feet.
- **Scenery bias stays tiny** (the map holds only casters); a larger bias opens a gap between feet and shadow.
- **Not through floors:** the map holds only casters, so a caster's shadow also reached through the floor it stands on
  onto any lower level seen beside it (the game's own shadows lie only around the feet): in a walk, a hero on a walkway
  over water shadowed the water beside the walkway (the user's quick save, `ReproSave.sh 31` [unverified: a local
  save]). Each caster's ground is kept as a plane in camera space giving height in model units (planes survive the
  walk's squashed space); a scenery point more than 1.5 units below the ground of the caster whose shadow it is is lit
  in a walk, unless the ground goes down to it from the caster's feet in a slope, without a ledge, up the screen (the
  observatory's bridge; down the screen it may be a wall's front: a pipe under the laboratory's walkway); in a battle,
  when its way to the light runs under the scenery (some step of it lies below the scenery seen there by over 3 units,
  or where it crosses the ground the scenery seen lies on it or higher: the floor, a railing or pipe on it). Beyond a
  ledge, the way in the open, the shadow stays. The walk's world is flattened and its light a made-up direction, so its
  way to the light says nothing: there it crossed the floor's height out over the water. Its depths put a walkway's
  floor within 1.5 units of its characters' ground and the water beside it 2 to 4 lower, so between 1.5 and 2 the shadow
  fades instead of switching: a floor one or two of the depth picture's steps down (the observatory's disc and floor)
  lies at the limit. For the same reason the point's height there also counts by the caster's own offset alone: next to
  another caster the ground is bent to that one's feet. Who walks on open stairs or a bridge does shadow the floors
  below ("Stairs and bridges"). In a walk what is no caster (a chest) follows the rule like the scenery
  (`past_ledge`), and the mist does. `--shadow-debug 11` shows the height against the nearest caster's ground (within 1.5
  green, below red, above blue).
- **Under a cloud's shadow they fade** (`clouds_and_shadow`): both stop the same moonlight, so the ground is to be no
  darker than the darker of the two leaves it. Multiplied, a hero's shadow under a cloud was a black streak (the city
  highway). Half of the product stays (`SHADOW_KEPT`): without it characters under a thick cloud have no shadow at the
  feet and float. Bodies keep the product, as their shading gives them their shape.
- **Characters' own lighting:** the original lights bodies evenly. The walk's matrices share no space with true angles
  (a plain scale times an isometric projection), so n · L is computed in model space, with each corner's normal summed
  over the faces at its position. The light is the previous frame's. With the light at each pixel (below) the shadow
  pass leaves this out (`lit_apart`): it would shade the bodies twice. For the same reason a shadow then fades where a
  side turns from the light: along such a side it drew stair steps and speckles. A crate's sides count as flat there
  (`is_box`): with its corners' normals rounded over the edges, a shadow faded out halfway down a side.
- **Positions move, their numbers don't:** the game writes each pose into a mesh's positions before drawing it, so they
  differ every frame, but the corners at one position share a position number that stays. The corners are grouped by
  number once per mesh; each frame only the numbers' positions are checked (two numbers at one point are merged, one
  number's corners apart fall back to grouping by position), so the groups are exactly those of the positions.
- **Depth twin shrink** must take exactly the twin pixels whose centres lie in the game pixel, or stale character depth
  shows as lit specks.
- **Checks:** the `direct3d` group of `TestRuntime.sh`; `StudyShadowMap.sh` (battle with shadow logging),
  `CompareShadowFrames.sh`, `ProfileShadows.sh`; street battle/walk via `ReproSave.sh 31` [unverified: slot 31 is a
  local save].
- **Boots over their shadow:** a hero running through `01_port_castle` is drawn a little above the ground height the game
  projects shadows onto; the original's own shadow has the same gap.
- **Known gap:** silhouette pixels with no match in the facing buffer (1–2 px) miss the characters' own lighting.

### Stairs and bridges
Module: `render/shadows/ramps.rs`.

- **Open stairs** (the observatory's; no other location has any at a walk link) show the floor through the gaps between
  their steps, 0.03 to 0.05 (Z) behind them. The characters walk them in a straight line of depth along the link. In the
  painted depths a shadow on them broke into pieces, on the steps and on "a lower floor", which came and went as the walker
  moved, and the feet measured step and floor in turn, which shifted the location's line and with it every shadow.
- **So for the shadows they are the ramp that is walked on:** the plane through the steps, meeting the ground at the link's
  ends, takes the place of steps and holes before the depths are smoothed (`lay_stairs`), and where the feet are
  measured, for the mist, too. The game's Z-buffer keeps the painted depths, or legs behind the stairs would no longer show through them.
- **How they are told:** at least three holes between steps along most rows of the link. The other links lie on solid stairs
  (the museum), driveways (the city) and ladders (the port), whose own depths do. They end at the side where a row has a
  longer hole than those by the link: it is partly the floor beside them, on which a shadow's edge would jump.
- **A bridge casts a shadow** (with `scenery-animation-depths`, which finds it): its pictures have hardly any, and the
  mist hides that. The walkers' shadows fell into the mist below, but not on the floor ("Not through floors"), and hung
  in the air. Its plate goes into the shadow map as two faces 0.006 (Z) below the ground walked on, so it doesn't shade
  itself; the ground, the mist and who passes under it take it as any caster's, with the same light, softness and
  strength. While it slides out or in each half casts up to the gap, and folded away the ends that stick out do, or the
  shadow would come all at once. It casts with nobody in view, too, by the last light.
- **It stands still while people walk.** The lamp has one place on the map, but the light is the mean of the ways to it
  from everyone's feet, which turns as they walk, and the measured line's slope drifts: together they slid the shadow by
  some 9 pixels during a crossing. With a bridge in the location the light is the way from the bridge's middle, its depth
  by the scenery's Z (`bridge_light`). And the ground takes a caster's own offset only near that caster's height
  (`bends`), on the ground and in the mist: who stood on the landing moved the shadow on the disc.
- **Where a walker's shadow and the bridge's meet** the map knows only the nearest, the walker: a point under the bridge
  (`under_bridge`) keeps its shadow whoever cast it, or the walkers cut holes into the bridge's shadow.
- **Who walks on either shadows the floors below,** fading out toward the ends that meet an upper floor: who stands there
  doesn't, and the shadow would go out at one step.
- **Check:** a save in the observatory with the bridge out, `--log-shadow` (`link` lines: the stairs found; the walkers'
  `ground` lines keep `off the line` under 0.004 on the stairs; `bridge light` lines: `falls` stays the same all along a
  crossing, `map at` is the scroll to line pictures up by), and the picture divided by the same with `--shadow-debug
  3`: the shadows alone.
  `--ground-mist-debug 5` shows the shadow in the mist; its edge down the bridge wanders with the mist's swell, also with
  nobody walking.

## Animated scenery
Depths of background sprites, which the shadows, the mist and the light fall on. Module: `render/sprite_depths.rs`
(`scenery-animation-depths`; not in F1's original look); how the game draws them: `Direct3D.md`, "The location's
background".

- **The original's depths don't follow the picture:** it draws depth frame `picture % depth frames`. The observatory's
  bridge (`18`, 30 pictures) and the laboratory's train (`ciuch`, 68) have two depth frames, the first and the last
  picture's, so while they move the depths alternate between all of it and nothing of it. The original only cuts characters
  by them; here the bridge's whole outline flashed in the mist before it came. (`01_port`'s gate, `furtka`, has enough.)
- **While it moves** a pixel has the nearer of the two depths where its colour isn't that of the end picture without the
  moving thing, by the majority of the 5 × 5 pixels around. What moves where neither end picture has it (the train
  farther along its track) has no depths of its own.
- **The bridge has a painted shadow** in its pictures, soft, on the disc and the floor to its lower left. It runs ahead
  of the halves as they slide out, and its darkest part passed for a piece of bridge, while the plate is in places like
  the disc behind it. But the halves end in straight lines across the bridge, at one slant: so the gap between them is
  the band across it, at any slant, with the most pixels like the bare floor against the others. What looks the same in
  the first and the last picture counts as bridge: the ends of the halves always stick out from the platforms, and passed
  for the gap when it was small or the halves had hardly moved.
- **The bridge is a ramp:** its ends lie at different heights, and a walk link joins them, along which the characters go in a
  straight line of depth from one end to the other. Its painted plate lies 0.008 to 0.026 (Z) deeper than their feet, as
  much as a lower floor, and through its grating's holes the depths are the floor's far below: the shadows on it came and
  went with every step, and the feet measured there bent the location's scenery line, which moved the shadows on the
  platform too.
- **So a bridge is made the ground they walk on:** what comes and goes in a sprite, lies on a plane and along a link is
  moved in depth so that its ends meet the map's depths at the link's, and its holes are closed. Past the ends it stays level,
  and all of it 0.002 deeper than the ground, not to cut into the soles.
- **The port's boards that break under Ovitz** (`deski1`; `sprite_depths/boards.rs`) have no depths of their own. The map's picture shows them
  whole, its depth picture broken: a hole as deep as the water, so the mist covered them and the legs of who stood there,
  and a post behind them showed as a bright strip.
  - **`01_port`'s depths tell height:** all of the walkway has one depth, the water another, and an upright post gets deeper
    by the same amount with every pixel down.
  - **Whole**, the boards have the walkway's depth in the map itself (the game draws the sprite only once they break): what
    is wood in the first picture and differs from the last. Colour alone isn't enough: their shadow on the concrete goes with them.
  - **Falling**, a piece is as deep as something hanging from the walkway's edge, or as Ovitz has fallen by then, else it
    hides his feet. The depth eases from the pieces to what is around them: the pictures fade into each other, and with
    hard edges the next one's pieces stood in the mist as dark shapes before they were seen. Loaded with the boards broken, the map keeps its own depths.
- **Check:** a save at the bridge with `--log-shadow`: the walkers' `ground` lines keep `off the line` under 0.006 and `scenery
  line` stays near slope 1. The extending bridge and the train: `--level 03_museum_observator --repair-items
  "400;scriptlet 03m_kladka"` and `--level 05_laboratory --repair-items "400;scriptlet 05l_ciuchcia"`; `sprite depths`
  lines tell each picture made, whether it is a bridge, and its gap, which gets narrower with every picture. With the
  bridge out the scriptlet draws it in. The boards: `--level 01_port --repair-items "300;run end_of_bridge UseItem decha Sullivan"`
  (with `--deterministic --skip-dialogues` they break at about frame 840; the scriptlet alone leaves Ovitz beside them).

## Light from the scenery
Direct3D (Metal) only, not in F1's original look. Module: `render/scenery_light.rs`; effect: `Features.md`.

- **The original lights bodies evenly:** a character's colours come from the model and the game's own lighting, never
  from the painted scenery, so a hero looks the same in a dark corner and in a pool of light.
- **The source is the location's whole map as the game holds it** (its 565 colours and its depth picture, by
  `background_plane.rs`'s key), which stays in memory while the location lasts: only the cells are kept, and the pixels
  under a character's feet are read from it when needed. It is shrunk into 8-pixel cells: mean colour in linear light
  and mean Z over the pixels with a depth (`u16::MAX` marks none). Every location has both pictures, so this works with
  any filter and without the GPU background plane.
- **The background sprites are drawn over it** (.ba, .aba), as they are not only fire and lamps but also scenery that
  changes state: a hut's open door is an opaque 90×126 frame with the shadow the door throws painted in, over a map that
  shows lit gravel there. Many have no depth frames (`depth_sprites` none): they lie on the map's depths. When a
  sprite's frame changes, only its rectangle and the cells over it are made anew, and only for sprites within 96 pixels
  of the view: a 477×194 animation far away doubled the slowest frames.
- **The body's light, per draw on the CPU:** the cells around where the object stands (9 across, 8 rows from 5 above to
  2 below the feet, Gaussian weight of 2.5 cells around a point one cell above them), each weighted by how near its Z is
  to the Z of the ground under the feet (`--scenery-light-depth`, default 0.05). A vertex's own depth is the wrong
  reference: seen from above, the ground just below a character's head on screen lies 0.1–0.2 deeper than the head, so
  an upper body gated on its own depth ignored the ground it stands on. Where little scenery is near in depth, the
  picture's mean fills in.
- **The legs' light:** a shadow painted on the ground says nothing about the height of what throws it, so how far it
  climbs a body is a chosen fall-off. A grid of 3 × 4 samples, 6 game pixels apart on screen, from the feet up, each
  from the map's own pixels there (cells blur a hard shadow's edge into the ground beside it); a row's own light counts
  in full at the feet and a quarter in the fourth row, the body's the rest, and the 3D shader blends between them by the
  pixel's place from the feet. The columns darken one side of a character standing half in a shadow. The samples follow
  the ground twice as strongly as the body (`LEG_CONTRAST`), down to 0.1.
- **Wide objects** (over 60 game pixels: the dinghy, 165, and large monsters) have the body's light gathered over an
  area as many times wider and higher, and the legs' light fades out, gone at twice that width: its few pixels stand for
  the ground under a person, and stretched over the dinghy each painted glint on the water flashed over half the hull.
  The wider area also steadies the depth gate: where the dinghy passes behind the scrap in front of the camera, the
  ground's Z under it is the scrap's (0.42–0.45, the water's 0.525), so for a moment the scrap lit it. The width is the
  widest draw so far, so a pose does not change the light.
- **In the dinghy** (the actor `ponton`; the party arrives in it) the characters take its light: the ground under their
  feet is the water beneath it. It gives way to their own light toward the edge of its drawn size, as they step out.
- **The tint** is the ground's colour against grey or against the mean's, whichever is less, and none where the two
  disagree; half of it is kept, limited to 0.75–1.3. Against the mean alone, bright cyan water in view turned every
  character on a grey floor pink.
- **Against the running mean of the cells in view** (inside the camera's clip, so not the panel's rows), eased in log
  space over 3 s and restarted per location and when F1 goes back to the port's look. A plain mean: a log mean sank with a picture's dark and black parts and lit
  almost every character brighter than the original (park, hotel entrance and four more locations: on average brighter
  by 8–22% with it, 0.83–1.12 with the plain mean). The ratio to the mean is raised to `scenery-light-strength` (0.5),
  its middling darkness held back first (`KNEE`): a few lamps pull the mean far above ordinary ground, and by the plain
  root a hero on a mid-grey lab floor or in most of the port lost up to half the light. It is limited to 0.2–1.6 (a higher floor left a character deep inside a black shadow standing out of it), and applied in
  gamma 2.2 terms to the draw's colours in the 3D shader.
- **What brightens a body counts for less** (`LIT`), lit ground and mist alike: in full, characters stood out of the dark
  pictures. What darkens them is not touched.
- **The ground mist lights who stands in it:** the mist is far paler than the ground it lies on (`Mist.md`, "Light"),
  so a body with the bare ground's light is too dark beside it. That shows on middling ground: there the scenery's
  light changes nothing, while in the dark the mist is dark too and on lit ground the body is bright already. So the
  factor is raised most where the ground is as bright as the mean, by 1.5 times the location's amount of mist (0.6
  inland, 0.75 by the shore), and less the further the ratio is from 1 (a bell 0.7 wide in its logarithm, taken
  where the limits hold the ratio, so that brighter ground never gives a darker body). The legs' samples take it too.
  None without mist (`--no-ground-mist`, a location that has none).
- **Where an object stands:** a shadow caster's feet from the soft shadows' caster hook (`penumbra.rs`), else the draw's
  lowest vertex (items, crates). Every part of an object uses its feet, so body and weapon agree. A body's object is its
  character (`body_owner`), anything else the location's drawing object.
- **Which draws:** `object_draw` called from the body draw (characters, actors such as the dinghy, a dying enemy's
  fade-out), the held weapon's draw and `item_draw` (both calls), on the location screen only. Its other callers are the
  effects' models (glowing), the battle's tile marker (`kwadrat`), the main menu. The inventory screen keeps the
  location's screen number, and its hero's parts are drawn without `object_draw` (no call of it while the inventory is
  up), so a lit model ends when `object_draw` returns.
- **The rim light is stylised**, a back-light as a film would set it: brighter than the backdrop. The light the scenery
  would really give an edge hardly showed: it is as dim as the backdrop, so dark clothes' edges melted into it. One
  light per character, from one side only: where the scenery around it is brightest (gathered on screen around the body,
  its height as drawn in the frame before, up to 470 game pixels out, the farther the less; not gated by depth). What is
  dimmer than the picture's mean counts little: beside a character far from the lamp a slightly paler patch of earth
  outweighed the lamp and lit the wrong side. For a character standing in strongly coloured light, only scenery of that
  colour counts: in the red glow by the Trabant the white ground and orange leaves beyond it are brighter than the red
  wall, and lit the far side. At rest it stands a little above that side, never straight above or behind. Lit on both
  sides, the figure looks cut out. It has the colour of the light the character stands in: of all the scenery close
  around it, its own side counting a little more. That side alone can be a nearly black strip at the edge of a red glow
  (by the Trabant), whose last red then lit a character on the grey ground beside it. How much of that gathered light
  reaches the character, against the picture's mean, sets three levels, eased over half a second: none in the dark, the
  same faint one across half-dark places, and bright and a little wider close to a strong light. The mean here is the
  view's own at that moment, not the running one of the body's light: when the enemies' turn moved the camera from a
  bright deck to the Singing Mutant in its dark corner, against the running mean it had no rim for seconds. About as
  bright everywhere, the rim stood out of dark places. The scenery close around the character dims it further where that is dark on
  average: beside the harbour's forklift, a few bright orange bars among black, the hue alone drew a bright orange line.
  The bright level needs scenery that is bright in itself, not only for its picture: in a dark sewer a dim yellow floor
  is far above the mean, and gave the brightest rim of all. It keeps its side until the other is clearly brighter, then
  swings there over the top, past the head and shoulders, as bright all the way, as a critically damped spring over half
  a second: as if the character passed under the light. Going over must not show: a swap in a third of a second gave the
  trick away, and fading out on one side and in on the other left a moment without any. On a short walk that alone ended
  after the character had arrived, so its side is looked for up to 0.7 s further along the walk, never past its end: the
  walk's queued steps (`ACTION_WALK`, with a turn before each) give the way left, and the pace the time. With the end in
  sight nothing is gained by waiting until the other side is clearly brighter, so there it goes over at once. Looking
  ahead by the speed alone overshot the end and brought a late swap of its own. A lunge has no queued way and only
  follows. The nearer its colour is to that scenery's, the better it looks, so it is neither deepened nor weakened, and
  no white is mixed in (a pale line in coloured light). Deepening it for coloured light did harm: brown earth (58, 48,
  40 by the truck battle's barrel) drew an orange rim, and nearly black rust (43, 15, 0 by the harbour's forklift),
  which has hardly any green or blue and so looks as pure as a red glow, a strong red one.
- **The scenery's shadow takes it away**, by two measures: how dark the place is (`rim_shade`; without the body's light's
  mercy on middling darkness, which lit the rim nearly everywhere), so a character deep in a shadow has
  hardly any but one in a merely dim place most of it, and at each pixel how much darker the legs are than the body, so
  a leg standing in a hard shadow has none.
- **With the light at each pixel it stands on the side the body is lit from** (`toward_shading`), which the shadows' light
  decides, not the scenery: in the Messiah battle that light comes from the right, but the scenery is brighter left of most heroes.
  An edge that shines on the dark side of a body looks like a glow of the body's own. The scenery still gives the colour
  and strength, and the side where the shadows' light comes from the front.
- **On bodies there are two** (`body_rim`), to set simple shapes off a detailed background. The first, in the scenery's colour made
  purer, is on the lit side and always there but in the dark. The second, a cool one opposite it, is softer, comes only
  with a strong light and is always the weaker: as strong as the first, it is a glow of the body's own again. The outline says
  where they lie, the way the surface turns how strong they are: by the surface alone they showed on folds inside the body,
  by the outline alone they were lines of one width.
- **They are an accent on the upper body:** with light around the legs and boots too, a body seemed to hover over the ground.
  What a leg is goes by the true height above the feet (`body_rim_high`; the feet's place and depth are the shadow caster's), against the mean height
  of the body's points. On the screen, a battle seen from above draws much of a crawling body below its feet, and against
  its top the Stinger's raised arms made all its trunk a leg: it had no rim. A body lying down has none.
- **The first is alike on everyone in a battle.** Its width goes by a person's height on the screen there, not by game pixels: how near
  the camera is differs by more than half from battle to battle, and on Messiah a hero's width hardly showed, so it is wider on
  large monsters, and narrower on small ones, whose thin limbs it covered. The strength from the scenery differs five times between
  characters side by side, which looked like different styles, so it is evened out. Black cloth gets not much less than skin,
  and bright paint more and paler: on the Pain God's yellow skin a yellow light as strong as elsewhere can't be seen. It has the
  cloth's own colour, as a grey sheen is a veil, with a limit to how pure (`body_rim_colour`): a yellow light on yellow skin was
  neon. The depth of field still blurs it on whoever stands out of focus.
- **On crates, weapons and other flat things** (`back_light`) it is a light beside and a little behind them, in the material's colour with a
  little sheen at the very edge: one lit side. All over that side a sheen would be a grey veil, and following the
  outline it looked cut out. The next points are about the light without the one at each pixel (`--no-model-light`).
- **It follows the outline of the whole figure**, brightest right at the outline and fading softly inward: a light, not
  a drawn line. Taken from the angle of the original's flat faces instead, it broke into short lines of different widths on a detailed
  body (Trantigne's gear), and lit folds and the arm's edge against the chest; only a smooth, large one (Garcia) had it
  even. How far a pixel is from the outline is asked toward the light: the share of a small cone there (3 game pixels,
  3.6 close to a strong light) that lies outside the figure, to a high power, so it falls off steeply from the first
  pixel and thins where the outline turns away. A plateau at the outline reads as a line, and about 5 pixels as a bevel.
- **The outline is known before the figure is drawn:** the bodies drawn in a render pass are kept, and when the pass
  ends they are drawn once more into a texture of object numbers and depths, submitted before the pass that reads it. So
  it is of the same frame, though the pass's draws came first; taken from the frame before, it would lag behind a walk.
  One pass holds the whole 3D scene (the game rarely reads the picture back in between). Everything an object draws is
  one shape to the body's rim, the held weapon too, so a gun beside the body cuts no line into it. But where the weapon
  passes behind the body (`RIM_BEHIND`) it is background like anything else: as part of the figure it took the rim off the
  body's edge there, and its shape seemed to show through as a dark band (a rifle aimed away from the viewer, across the
  head). The weapon's own rim
  follows the weapon alone: as part of the figure's shape, a gun held before the body had almost no outline. It is half
  as wide as the body's: in full a thin rifle became a white stick, and at three quarters its whole barrel paled. A
  chest has one like a body's, also while it pulses see-through near a hero (blended by the same alpha, so it pulses
  with it), and so have the items whose models are smoothed by name (the oxygen cylinders, a barrel). Other items have
  none, being as small as guns. A dying body keeps its own as it fades (with `--no-whole-fades` it has none). Another body in front is no outline. Nor is an edge
  that faces the ground, the light standing above. For the same reason it weakens down the body, to half at the feet: as
  strong all the way, it drew a line around the figure. It fades out over the last 12 game pixels above the character's
  root, with none below it: the boots had their soles outlined on the ground.
- **What it falls on:** partly the material's own brightness with a third of its colour, partly a sheen (with all its
  colour, a rusty barrel's rim was orange in any light), dimmed only by half as much as the cloth is darker than a
  middling one (on a log scale): dimmed in full, dark camouflage had half the rim of a monster's skin, and not dimmed at
  all, it looked painted on black. It nears white softly instead of being cut off there: a plain sum was, on bright
  textures. The game's specular colour takes no part (a shot's flash is in every character's).
- **Zoomed** (critical hits, narrow battles fitted), an object's feet and size on screen are taken back onto the map
  through the zoom ("The zoom" in `Runtime/Motion.md`).
- **A GPU version was slower:** gathering from the twin and the depth twin at the frame's first lit draw split the
  frame's multisampled render pass, +0.5 ms a frame at 3.5× and +0.7 at 4.5× in the Trabant battle with the samples
  stored and loaded in between. The CPU gather costs nothing measurable.
- **Check:** `--scenery-light-debug 1` shows each lit draw's factor as grey (mid grey 1), `2` the share of the weight
  the depth gate let through, `3` the rim light alone. Weapons in hand: the Trabant battle (`--level 01__port_trabant`)
  with `--repair-items "1250;equip cw_riffle.s Sullivan"`, by the headlights. Chests: `--level 01_port_castle` and
  `04_city_shop` (bright), `01_port_store` with `StoreChest.txt` (dim; pulsing from frame 2600, open at 2900). A
  location's effect: pictures with and without `--no-scenery-light` and the mean brightness of the pixels that differ.

## Light at each pixel
Direct3D (Metal) only, not in F1's original look. Module: `render/model_light.rs`, `model_light.metal`; effect:
`Features.md`; what the surfaces are: `Models.md`, "Materials".

- **The original lights corners, nearly evenly,** so bodies look flat beside the scenery's painted light. The light here
  is the shadows' (`shadows::map::last_light`), with a soft one from the sky.
- **Angles are only right in the world's space** (`View`): a battle's camera stretches its space unlike along its axes,
  a walk's flattens it. The world's up is its second axis. With perspective "toward the viewer" is the ray through the
  object, not the camera's axis: the middle of a battle's projection can lie far from what is seen, and normals of
  visible faces pointed away from the viewer.
- **Normals** (`models/normals.rs`) are worked out for the control points and summed like the surface, which makes them as
  smooth as it; where a position has a sharp edge its smooth groups' own take over. Crates, weapons and items have
  their flat faces', from the pixels beside. Bodies with `--no-smooth-models` are left to the shadow pass's shading.
- **As bright as before on the whole:** divided by what a ball would get on the side the viewer sees. Without that,
  bodies lit from the front were a third brighter and those lit from the side the same.
- **Held between an ambient light and a limit** (`held`): light, limbs' shade, relief and toned-down paint multiplied
  took nearly half the light from up to an eighth of a body, whose folds went black and lost their colour, while ridges
  glared. The mean over a body doesn't show it: look at the share of its pixels under half their light, and at its
  darkest tenth and brightest twentieth. Dark paint may get less dark than bright paint, being a fold's shadow already. The
  limits differ little from dark to bright, or dark-skinned monsters get brighter and pale ones darker.
- **Relief fades where the surface is seen from the side** (`plain.z`): there it would turn the surface away from the
  viewer, as dark and pale specks along the outline.
- **Limbs and gear darken each other** by the bodies' outlines and their depths, which hold only bodies. The reach is in
  the models' own lengths (a person is about 27 tall): the world's differ from location to location. Every pixel looks at the same
  places around it; turned from pixel to pixel they left a checker pattern on the cloth.
- **Glows are no surface:** a draw added to the picture gets none of it. With the light and the wet shine a nearly invisible
  enemy's ghost was easier to spot. A body fading by its alpha keeps them.
- **The place's colour** (`scenery_light.rs`, `place_colour`): half the ground a body stands on, half the scenery around,
  as bright as white, so it changes no brightness: yellow cloth in cyan light glowed otherwise.
- **Check:** `--model-light-debug 1` to `4` (normals, limbs' shade, the light on grey, materials), best with
  `--no-real-shadows`, whose shadows are laid over it. Brightness: the pixels that differ with and without
  `--no-model-light --no-model-materials --no-place-colour`. Monsters: `01__port_trabant`, `04__elevator_messiah`,
  `03__museum_child`, `02__sewers_shogoth`; flat crates `01__port_park`; colour `05__lab_generatorentrance`; a walk
  `01_port_castle`.

## Light from attacks and fire
Direct3D (Metal) only, in battles, with the shadow maps. Modules: `render/lights.rs` (which lights there are), `render/effect_lights.rs`,
`effect_lights.metal`, `render/renderer/effect_lights.rs`; effect: `Features.md`; cost: `Performance.md`, "Cost of the options".
- **One set of lights** for the ground mist and for the scenery and bodies: whatever glows (`Mist.md`, "Lights of attacks and fire"),
  worked out once a frame before both.
- **Guns need one of their own:** the game draws a shot's flash as a small picture that is not added to the frame, and
  smoke, so nothing there glows. The light starts with `attack_effect_start`, for the classes that fire with powder (`attacks::flash`), again for each
  shot of a burst, the stronger the wider the gun's blast in the mist is, though the pistol's
  is no more than a fifth weaker than the rifle's, or its shadows are hardly seen. It stands before the shooter's "two_hands", clear of
  the shooter and the target, so both throw their shadows away from it. It eases out over half a second, far longer than a real
  flash, or its shadows are hardly seen; it stays where the shot was, as the gun moves on. Between a burst's shots it goes quickly, so the burst flickers.
- **So does the Medusa's jet of plasma** (`Fire.md`), which the port draws itself: it lights as long as she shoots it, from a little along the jet and over it, clear of her
  head. On a nearly black floor it shows little, as all these lights add to what is painted.
- **And a stun gun's current** (`render/shock_light.rs`): the game draws it with the body (`Models.md`, "Effect passes over a
  model"), before the glowing draws are gathered, so it makes no light by itself. Each shocked character has one small blue light
  in the middle of its triangles, which reaches who stands beside it, not the battle, flickers a little and goes with the
  current's fade. It is no shot: it lasts for seconds and would take a fire's cube. The shocked body takes none of it, or its limbs
  are lit from within, over a current that is bright already: it is left out by its shape, a ball stretched to the spread of its
  triangles (`Body`), as a plain distance would leave out the one on the next square too. Check: `ReproShock.sh`, with and without
  `--no-effect-lights` (the mist keeps its part of the light).
- **Counted in metres:** a battle's camera space is stretched unlike along its three axes (some six times in depth), so
  places are divided by what a metre is along each (`Ways::sides`); undivided, a light's reach is a flat disc.
- **Two cubes of depths,** for the two strongest lights; a shot has one as long as it lasts, however strong
  the fires around it are (two burning enemies left the pistol without shadows), and a blast takes one from a fire at once. Any other light keeps its cube
  until another is clearly stronger, and one that gets a cube while it burns has its shadows eased in: two fires that
  flicker past each other would swap shadows with every frame.
- **Second-depth, as the shadow maps:** only faces turned from the light go into a cube, so nothing lit shades itself.
- **Shared with the shadow maps** ("Shadow maps"; the shader's `lit_ground`, `on_disc`, `turned`, `apart`): the ground the light falls on,
  free of the depth pictures' steps and held to the characters' own; the search for how far off what stands before the light is,
  and the soft edge from it, here around a light with a radius in metres (`Placed::size`: a shot's small, a fire's the larger the
  stronger it is); and what counts as one surface when the half-resolution light is scaled up. Only the maps differ: a cube
  around a light amid the casters, one picture for a light outside. A new light that casts shadows takes the same ones.
- **A fire's wide edge needs many points** (16 to search, 32 to look up): with half of them its shadow is all grain.
- **Who holds the light throws no shadow from it:** a burning body's light lies within it, and it would put all around it in the dark.
- **The painted scenery is lit as level ground,** as its depths come in steps; the bodies by which way they face.
- **A smoothed body faces as its own normals say** (`fragment_effect_normals`): the depths know only the flat triangles it is made of, whose edges
  cut the light on a beret or a hood in straight lines, with teeth where slopes come from blocks of pixels. So while something glows the
  frame's smooth models are drawn once more, at the light's half resolution, normals and depths only; a pixel at an outline takes the
  neighbour's whose depth fits. What has no normals (a weapon, a crate, any body with `--no-model-light`) is lit by the slopes of its depths.
- **A light close by is around a body, not on one side of it** (`EFFECT_AROUND`): a burning body's stands within it, and the way there turns
  about within a few pixels of its skin, which drew a line across the neck. The nearer, the less the facing counts. Check:
  `--level 01__port_trabant --repair-items "1200;state Sullivan 1"`, frame 1280.
- **The painted scenery blocks the two strongest lights** by its depths: from each pixel steps go toward the light, and where
  the way runs behind what is seen there, it is in shadow. Only the fronts of things are known, so all count as about a
  metre thick (`EFFECT_THICK`): unlimited, a pillar would shade all that lies behind it on screen, however far. The first and last quarter metre
  don't count, or a surface shades itself by its depths' steps and what burns hides its own light. What stands out of the picture blocks nothing.
- **It adds to what is painted** in linear light with a soft shoulder, before the mist, which is lit for itself.
- **A strong light close by rules the body** (`shone_on`, `shone_dark`, `shone_rim`; `model_light::shines`), as eyes and cameras adapt to the
  brightest: light only added left the side turned away as bright as before, so a flame beside a body looked pasted on. The light's share of
  all that falls on the body, larger in a dark place, says how much the surfaces turned from it darken, how far the place's own two rims give
  way, and how strong its own is, in its colour on its side. This happens where the bodies are drawn, before the pass adds the light.
  - Up to three lights count at each pixel by their true way there, so the Stinger's two arms are lit from the ball between them. Lights
    on opposite sides cancel out and leave no side dark.
  - A weak light has no share however dark the place is (`SHONE_NEAR`), or a rifle's flash outlined everyone in the battle.
  - A light within the body (its own fire, `WITHIN`) or of it (a stun gun's current) is on no side of it and is left out.
  - One straight before or behind the body on screen gives little rim, as it has no side there.
- **Limits:** the lights past the two strongest go through everything. None in walks, whose world is
  flattened. A light is a frame late, as in the mist, but for the muzzles'.
- **Check:** a replay with shots and fire, with `--effect-lights` (a replay's own settings may leave it off) and
  `--ground-mist-debug 9`, which prints each light (a muzzle's with area 0).

## Cloud shadows
Direct3D (Metal) only, not in F1's original look. Module: `render/clouds.rs`, the shader's `cloud_light`; a pixel's place in the
location: `render/ground.rs` (every background's kind and numbers), the shader's `location_place`; effect:
`Features.md`; cost: `Performance.md`, "Cost of the options".

- **Which locations are outdoors** nothing in the data says: a table lists them by their background's name. The
  observatory's map and its four battles are a roof under the open sky, with the dome's room shown cut open in the map's
  corner: an ellipse keeps the clouds out of it.
- **A battle's depths are linear in the distance** from its camera. The flat ground, 29 to 89% of a picture's points,
  gives the line and the focal length, but not the pitch: with a shorter lens a steeper camera fits as well (a truck yard
  seen at 35° fitted at 61°), and walls then lean. The pitch comes from the background's `.cfg`, where the artists'
  camera stands with its place and target; three outdoor battles have none and take the others' mean.
- **A walking map's depths are heights**, not distances: all level ground has one value, whatever its place on screen,
  and a wall rises evenly. How many pixels a wall rises for a step of the depth picture differs by map. Its `.cfg` is of
  another kind (`rotxy` −30°, the pitch of them all). `01__port_heavy` is a battle with such a picture.
  `BackgroundDepths.py` prints every pitch and rise, checked against `ground.rs`'s table in `RunReports.sh`.
- **The place of a pixel** needs no difference between scenery and characters outdoors: the game compares the two depths
  as they are. Only the sky's share of a character is looked up at the ground below it, not at what it stands before.
  What is a character is told from the upscaled depths, as in the shadow pass: against the game's own, each step of the
  depth picture on a car's bonnet passed for a character's edge and drew a dashed line.
  What stands over the ground is under the cloud of the ground its height further from the moon, where the light it
  stops would have landed (its own shadow's side; a character less, below): a character before a shadow that lies
  behind it stays lit, and a shadow's edge leans toward the moon as it climbs a wall. Taken the other way a character went dark as soon as a
  shadow lay behind it.
- **The depth picture's steps are taken out first** (`cloud_depth`, `level_depth`): on a battle's ground one step is some
  7 rows of the picture in the city crossing, and moves the place found aside, so a cloud's edge was cut into
  horizontal bands. The scenery's depth is the shadow pass's smoothed one, where that is of the same surface; it doesn't
  reach over steps so wide, so in a battle what lies within a step of the fitted ground also counts as exactly on it,
  going over to its own depth by three steps. (The mist needs none of this: its light is found by height, not from the picture's depths.) Check: `--level 04__city_crossing`
  with `--cloud-shadow-debug 2 --no-ground-mist --metal-scale 4`.
- **The sky's share of the light:** the painting has all light mixed in. A cloud takes a part of the moon's light only,
  about the same everywhere, so the share is the map's middle brightness (black left out) over the brightness of the
  place, less in warm colours. Taken strictly it left lit ground a few percent of shadow, which nobody sees, and
  the shadows are wanted across lit scenery too: a place several times as bright as the middle still counts as lit by
  the sky alone, past that the share falls slowly, and the brightest keep half. So dimly lit scenery goes nearly as dark
  as unlit ground and only a lamp's bright pool stands out of a shadow. **Known gap:** a pool of bright white moonlight passes for a lamp's.
- **A cloud takes less from who stands there than from the ground** (`BODY`), a second share in the same texture. The
  characters' clothes are darker than most ground: with the ground's share they stood black on ground that could still be seen. It is only a little less, as
  a cloud must be seen to darken who it passes over: at 0.6 the characters looked lit all the time. Where the painting
  is dark it takes less again (`BODY_DARK`): the scenery's light has darkened the body for that darkness already, and
  there is no moonlight for a cloud to stop. The shadow's edge is narrower on a body: the ground's is about as wide as
  a body, which then changed as a whole with no shadow to be seen on it.
- **A body goes dark and light with the ground at its feet:** only a quarter of the moon's slant counts for its height
  (`CLOUD_LEAN_BODY`). In full, true for a wall, a head was under the cloud of ground half a body's height aside, so a
  character stayed dark for seconds on ground that had come out of a shadow, or lit in one. Check: the clouds alone
  (`--cloud-shadow-debug 2`) over the same frames without clouds, a body's factor against that of the ground beside its feet.
- **To be seen at all** in such dark pictures, and to shape them as dark patches do, the clouds must be strong (a full
  one leaves dark and dimly lit ground under a third of its brightness, a lamp's bright pool about two thirds), and none much wider than the view: a battle's still camera then stands in a
  gap, or under one cloud, for minutes.
- **What makes them pass for clouds** (`clouds.rs`, `pattern`; the shader's `cloud_thickness`, `cloud_cover`); without any
  one of these they were stains or moving noise:
  - **Billows:** their pattern is part round lumps, not noise alone, which has no shape to know a cloud by.
  - **Large masses:** one lookup gives the cloud, the finer second only its outline; more of it breaks clouds into islands.
  - **Depth:** a thin rim lets some light through and the core is darkest. One even darkness looks painted on.
  - **They change on the way:** the second lookup goes faster and slides across, and both are bent aside by the pattern
    at a pace of its own. Bent much further, the edges curl like ink in water.
  - **They keep apart from the ground mist:** they go its way (`Mist.md`, "Wisps and drift") at a little over half its pace
    in the port; the calmer mist of the city and the museum's grounds comes nearer to theirs. As fast as the mist, the
    two blend into one.
- **Their pattern's values are ranks**, spread evenly over 0 to 1, so the thicknesses in `CLOUD_EDGE` set how much of the
  sky is cloud. Plain noise lies mostly near its middle, and a small change of it left the sky clear or full.
- **The clouds cover about half of the ground** (a mean `cloud_cover` of 0.52 over the ground, the thin rims counted
  as what they stop): that keeps the outdoor nights gloomy, and at 0.4 the port and the city looked plainly lit. For more or
  less cloud of the same look move `CLOUD_EDGE`, `CLOUD_EDGE_BODY` and `CLOUD_CORE` together, as their distances make the
  rim and the core. A thinner rim or a softer edge lowers the cover too, and needs such a move to make up for it.
- **The gaps' width sets the rays' strength:** after any change to the clouds compare the mean brightness of
  `--cloud-shadow-debug 3 --no-ground-mist` over two minutes.
- **Check:** the city crossing over two minutes with `--cloud-shadow-debug 2 --no-ground-mist --no-god-rays`.
- **The ground mist takes them too**, in its own pass, with the share of the ground below (`Mist.md`, "Light").
- **With the shadow pass:** the clouds multiply the light it works out, at its half resolution. Without a caster in view,
  or with `--no-real-shadows`, the same pass runs for the clouds alone, or they would vanish with the last character.
- **God rays** (`--no-god-rays`, the shader's `cloud_rays`): the moonlight that the air shows in the gaps, worked out
  in the same pass and added to the twin with the light (the light is the blend's alpha). For each pixel the way from the
  camera down to the ground there is walked in steps of height, and each step asks the clouds' pattern whether the
  moon reaches it, so the light leans toward the moon and is strongest over the lit ground between the shadows. What
  makes that read as rays:
  - **Thin shafts in uneven bundles** (`ray_shafts`). A gap is as wide as a cloud, so its light alone is a broad patch.
    Under which cloud a point lies moves evenly with its height, so a shaft runs along one line on the screen: the
    pattern, stretched along that line at the ground behind the pixel, splits the light. Three widths together,
    from a bundle to a thin ray, each bright in the middle and soft to both sides; one width with a flat top reads as a stripe.
    Each lookup goes aslant through the pattern, which repeats: straight across, the same shafts come back at even distances.
    The shafts have a drift of their own, which must go the clouds' way: the eye follows them, not the gap.
  - **Faint and soft, as moonlight** (`RAYS`): bright, or with much of the thinnest width in them, they pass for sunbeams.
  - **Smooth along their length.** Only the clouds' large shapes count, without the second lookup and the bending: torn
    edges and curls stand in the shafts as blotches. What stands before the air dims them a little only, by its
    height: in full, fences and walls are cut into them as outlines.
  - **The lower air counts most,** as it lies under the same gap as the ground the shaft comes down on. All heights
    alike, the shafts stand over shadows as often as over lit ground; a strict threshold on top leaves the maps bare.
  - **They end at heights of their own and fade down the screen**, to nothing a little below the middle at most: the play is in the
    lower part, and the dark pictures keep their blacks there.
  The ground mist is laid over the picture after them and would hide them, though they stand in the air above it: it
  adds again what it hides of them (`fragment_apply_mist`).
  Steps started at another height in each pixel show as a hatch after the light's upscale.
- **Check:** `--cloud-shadow-debug 1` dims the picture by the sky's share (black in the dome's room), `2` by the clouds as
  if the sky were the only light, which shows whether they lie on the ground, both with the mist dimmed alike; `3` shows
  the rays alone, at full strength on black (with `--no-ground-mist`), and `4` the clouds as `2` with the rays bright
  on them, which shows where they stand among the gaps;
  `--log-shadow` prints the ground found and the share of points on it. An indoor location gives the same pictures with and without `--no-cloud-shadows`.

## Bloom
Direct3D (Metal) only, not in F1's original look. Modules: `render/bloom.rs`, `bloom.metal`, `render/renderer/bloom.rs`;
effect: `Features.md`; cost: `Performance.md`, "Cost of the options".
- **What glows is far brighter than what surrounds it,** not merely bright: the paintings are dark, with next to nothing
  near white, so a plain threshold low enough for the lamps also takes pale ground and mist, and the whole street glows.
  The mean of some 20 game pixels around is what a light has to outshine. What is nearly white glows too.
- **The brighter the place, the less it glows:** the mean of some 60 game pixels around decides how much is left: all
  of it in the dark, about half in a half-lit street, next to nothing in the lab's lit halls, whose pale walls and
  turquoise floor would burn out. It is each place's own, not the whole picture's: a small lamp in the dark keeps its glow with a bright hall in view, and
  nothing brightens or dims all over as the view scrolls. The museum's lights lie at 0.06 to 0.09 (linear), the lab's at
  0.2 and over.
- **3D bodies are lit, not lights:** the game lights them far brighter than the painted floors, so by contrast alone pale
  jeans or the Medusa's skin pass for lamps. In the dark they keep most of their glow, elsewhere hardly any. The flames
  drawn over a body do glow: what is brighter than the picture from before the fires (`Pictures::before`) is not the body's.
- **The surroundings are looked at before the fires are drawn** (`look_around`): by its own light a wide fire stands in
  as bright a place as the lab's walkway, and would hardly glow.
- **At the game's own size:** lights are found in the scene shrunk to one pixel for each of the game's, so the glow is
  as wide at any resolution and costs the same.
- **When:** after the scene, its fires and the depth of field, before the texts, the brackets and the interface, which
  must not glow. **Known gap:** the effects the game draws after the shadows (its muzzle flashes and sprites) come later
  too and have no glow.
- **Check:** with `--bloom` and with `--no-bloom`, the monitors in the museum's hall glow and so does burning ground
  (`Fire.md`); the party and the enemies in `03__museum_monitor`, `04_city`'s ground and the walkway in `05_laboratory` do not.

## Colour grade, vignette and film grain
Direct3D (Metal) only, not in F1's original look; the last step over the scene (`render/colour_grade.rs`).
- **Its aim is the original's saturation,** which the mist, the clouds' shadows and the light take some of. Dull colours
  gain the most and vivid ones hardly, so uniforms and paint do not turn garish.
- **Contrast:** the darker parts get deeper, and what is lit in a dark place brighter. In a bright place
  (`used_to_light`) what is lit gets a little dimmer instead: brightened too, the lab's turquoise
  floor, the brightest of the game, glared.
- **The dark parts go only some of the way back to black:** the mist and the haze lay a thin grey over what the paintings
  leave black, and the dark look goes with it though the mean brightness does not rise (the port at the start: a quarter
  of the original's picture is under 3 of 256 levels, of the ungraded one's under 14). Pulling the darkest down most, to
  match it, clips: they have few levels, which become one flat black, and scenery the clouds shade turns to mud
  (`01_port`'s tower). So the darkening fades out toward black, and a grain of under one level hides the bands.
- **The 3D bodies are hardly darkened,** by this or the vignette, or characters in shadow vanish. The step that looks at
  the surroundings keeps where they are in its small picture's alpha: the grade can't read the depths itself, as they
  belong to the pass it draws in. At the game's size the edge is soft, so no outline shows.
- **The vignette** is weak and round the middle of what the panel leaves to be seen: the depth of field blurs the
  picture's edges already.
- **The film grain** is for the dark parts only, as eyes see in little light: the darker, the more, but hardly ever more than
  the pixel's own light, as on black it could only add, and would lift it to grey. By the pixel alone it also showed on
  half-lit ground, in its cracks and dark texture, so it gives way where the place around is lit too, already well below
  what counts as a bright place (`used_to_light`). It changes 24 times a second, whatever the frame rate, or at 120 it blurs to nothing; the
  bodies have less of it, and a grain keeps its size on the screen at any resolution.
- **How dark a strong red or blue is, its brightest channel tells the grain,** not its luminance: the weights are for linear light,
  and on the picture's gamma-encoded values they make pure red a fifth as bright as a grey of the same level, where about half is
  right. So lit red cloth counted as deep shadow, and as the grain is a share of the colour, it was also several times too
  strong there. Only colours whose luminance is under 0.45 of their brightest channel are treated so: wood, skin and
  stone lie above. Check: the red cloth on the wall in the museum's hall is as clean as with `--no-film-grain`.
- **Nothing gets bluer:** the light has a trace of warmth. Cool shadows made the mist look blue.
- **Check:** `--full-picture --save-screens` with `--start-look hardware`, with and without `--no-colour-grade`: the darkest quarter
  lies between the ungraded picture's and the original's, and the chroma over the brightness lies between the ungraded
  picture's and about the original's. With `--deterministic`, two runs with and without `--no-film-grain` differ in the
  grain alone: the mean stays, and pixels above about 60 of 256 levels are nearly the same.

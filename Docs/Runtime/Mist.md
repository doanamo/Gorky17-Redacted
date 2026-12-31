# The ground mist

Direct3D (Metal) only, not in F1's original look. Modules: `render/mist.rs` (the locations, the painted light, the
drift, the scenery in the mist), `render/mist/flow.rs` (the fluid, the drift around the scenery), `render/mist/girth.rs` (how wide a path each unit treads), `render/mist/falls.rs` (falling bodies), `render/lights.rs`
(attacks and fire), `render/mist.metal` (`mist_light`, `mist_at`),
`render/renderer/mist.rs` (the passes), `render/ground.rs` (a pixel's place in the location); effect: `Features.md`; cost: `Performance.md`, "Cost of the options".

## Where it lies
- **Which locations have mist** nothing in the data says: `mist.rs` lists them with how much each has: the silos' walking map the most
  (its floor is dark and lies in the middle of a black picture, where less hardly shows), then the damp, steamy
  sewers (as dark: twice what the city has only just veils their floor), then the open air, by the shore (the port)
  more than inland (the museum's grounds, the city), the museum's halls as much as inland, a room half of that, the
  hotel's roof none. A fight has a quarter more than its kind of place has on a walking map (but in the city, whose
  pale, open streets show the mist most, and in the silos, whose fight has half of what their map has), one in the
  museum's halls half more (with twice as much the floor's tiles fade), and one in a room twice as much: a room's
  trace hardly shows on a battle's floor.
  `ground-mist-strength` multiplies them all.
- **It is a volume, marched through:** from half again over the highest crest (where piled-up and churned mist
  rises) down to what a pixel shows, ten steps go along the way to the camera, each with the mist of the place that way passes over at that height (a walking map is seen from one
  side everywhere, a battle's picture from its camera's place). Front to back, so a bank stands in front of what is
  behind it and over the shins of who stands in it; a crate or a car rises out of it, with no line where anything
  meets it. The place and height come from the pixel's depth as for the clouds' shadows (`Light.md`, "Cloud
  shadows").
- **Its shape:** a body 4 game pixels high where it is thinnest and 30 on a wisp's crest (of an upright thing in a
  walking map's middle, where a character is some 80 tall), dense at its foot and thinning evenly to its top; a pattern of
  lumps in space (noise of three sizes, 64 × 64 × 32, repeating) adds to it and takes from it, the more the higher up,
  so the top is ragged and there are lumps and hollows inside. The lumps go with the drift and rise slowly, which
  makes it billow. Taking hollows only (never adding) left mist in the lowest third alone, flat again.
- **Banks and gaps, not a sheet:** between the wisps the ground shows, on their crests it is nearly hidden. A sheet a
  third as high as its crests everywhere read as a haze over the picture, and a path trodden into it hardly showed on
  pale ground: mist is told from the ground by where it ends.
- **What was tried before, and why it was not enough:** one layer on the ground looked painted there, with the
  characters drawn on top, and was taken for the clouds' shadows; a sheet whose height came from the flat pattern
  alone had relief but no inside, and nothing in it told where a character stood. Height seen from the side, lumps,
  and above all shadows tell mist.
- **Dense enough to cover the ground:** on lit ground a crest must hide most of what is under it to be seen as mist
  (the Trabant battle), while dark ground shows it at once (the port's map): so it is thinner by up to 0.45
  where the painting is dark. And pale ground shows mist of the ground's own brightness only as a blur (the citadel):
  the mist must be well brighter than it ("Light").
- **The steps must not show as layers:** started at the same height in every pixel they did, most of all in the
  casters' shadows, which are either on a step or not. Each low pixel starts its steps at one of 16 offsets, in an
  ordered pattern over 4 × 4 pixels, and a pass evens the low mist out over those (weights 1, 2, 2, 2, 1 each way,
  which counts every offset alike, only among pixels on one surface) before it is scaled up. A different
  offset by pixel alone, not evened out, showed as a woven grain.
- **One surface is depths within a little over a step of the scenery's, eased out to twice that** (`mist_joined`),
  for the evening out and the scaling up alike. A hard limit under a step cut the mist along every step of sloping
  ground: each step was evened out and scaled up by itself, and the mist lay in terraces with ragged rims.
- **A character's depths are a little off the scenery's under it**, each by its own amount (`Light.md`, "Shadow maps":
  up to 0.014 in Z, where the mist's whole height is about 0.012 in a battle), so some stood, to the mist, above it or
  under the ground. Each caster's feet give how much deeper the ground under them is than the character there, and a
  character's pixels (nearer than the scenery) are moved by that of the feet nearest on screen. The ground's depth there
  is the fitted ground's where the scenery under the feet is within a step and a half of it (the picture's depths come
  in steps, and idle feet sway across them), going over to the scenery's own (a platform) from there to three steps, and
  is eased over 0.15 s: a switch between the two, or a step crossed while walking, moved the mist on the legs at once,
  which flickered. With neither real nor soft shadows there are no feet, and characters keep their own depths. Scenery
  more than eight depth steps before the feet hides them (a wall the character stands behind) and is not what it stands
  on: its ground is then the fitted one. The game also tells the feet of who stands just beyond the frame's edge, where
  there is no scenery to read: such a character keeps the ground it had (the fitted one if it was never inside). Read as
  the far depth it stood a third of the depths' range under its feet, and whatever stood near it inside the frame,
  taking a share of that, sank into the mist for as long as the camera stayed there (the big crate's lower corners in
  `01__port_park`, in the opening pan and when the camera goes to another hero). On a walking map the fitted ground is
  the floor there, which may be another one than the character stands on: more than 0.025 (Z) from the ground the
  shadows' line has at its depth, that line's is taken (`ground_under`). By the observatory's bridge the floors have the
  room far below where the last of the party walks outside the frame; stood there, it bent the ground of all the mist,
  and the bridge's shadow in it jumped whenever that place went from one floor to the other. Check: `--log-shadow`, the
  `mist: stands` lines (`fitted` + `kept` stays within 0.03 of `depth`, `seen None` outside the frame). Only pixels within 40 game
  pixels of some feet are moved in full, none beyond 70 (1.8 times that in a battle). Only a caster's own pixels are,
  and stand on its feet's floor, told by the shadow pass's facing buffer (`of_caster`): a chest or a battle's tile
  marker is nearer than the scenery too, and moved by the feet nearest on screen its mist jumped as the characters
  walked past (the observatory's chest beside the stairs, whose floor depth under a climber changes in steps). A
  character's pixel is nearer than the scenery in its own row and in those above and below: where the ground goes from
  one depth step to the next, the upscaled depths' edge lies a little off the game's, and those rows, a whole step
  nearer than the game's depth there, were moved as a character's, which striped the mist around everyone.
- **The scenery's depths come in steps** (8 bits): in a battle a step is about a fourteenth of a character's height,
  a third of the mist's, and ground that is not quite level (a raised slab) showed bands 3 to 4 game pixels wide. The
  pass evens each depth out over the surface around it, up to 5 game pixels up and down the picture (the steps run
  across it), only among depths within a step or two; and heights under three quarters of a step count as the ground.
- **None where nothing is painted:** the black around a map's scenery has depths like any ground (the sewers' map), and
  mist greyed it. The share of each 8-pixel cell that is not pure black, blurred a little, gates the mist. None either
  more than six measures of height under the ground (openings in a wall, whose depths lie behind it).
- **But over water:** the port's sea and the sewers' canals are painted as nothing too, pure black. In the locations
  that have such water (`WATER` in `mist.rs`) black more than a measure under the ground counts as painted, the mist
  reaches down to it, and it takes a faint light there, as the water gives it none: the night's on the sea, the lamps'
  in the sewers. The mist lies at the quay's or the floor's height over it, not on the water. What tells water:
  - **From shadows and dark scenery, its depth:** those lie on the ground or over it, the sea some five of the mist's
    measures under the quay, the canals three to four under the floor.
  - **From a void as deep** (the sewers' walking map, two to three measures under its floors), **what is around it:** the
    void goes on to the picture's edge, a basin has scenery on all sides.
  - **From the gaps between the sewers' pipes,** which run over the canals and show black at their very depth, **its
    width:** mist in the gaps showed as pale, hard-edged strips where the painting is dark.
- **A walking map's ground is the floor under each pixel** (`ground.rs`, `Floors`). Its level ground lies at several
  depths: most maps' main floor is near 0.5, the museum hall's a storey deeper, a quay has a walkway over it, a terrace a
  room cut open in it. A wall's depth says how high it is only over its own floor. Nothing in the data gives a floor's
  height (a walk grid's squares hold flags only), so the floors are the depths the map shows at the grids' open squares.
  Many squares show something else: a third of the hall's lie behind its arches and under its gallery, a street's behind
  its houses, and counting every square made floors of roofs. So the squares are gone through from the commonest depth,
  square to neighbour: one that shows its neighbour's floor or deeper shows its own floor (ground slopes, and steps down
  at a door), one that shows something nearer is hidden. A pixel lies on the floor nearest in depth, up to 4.5 depth
  steps over it and 2.5 under it: a yard a few steps higher than the street has too few squares at its own depths to
  be a floor (the port's, by the pipes, 3 and 4 of 8,603 where a floor needs a hundredth), and standing on none it
  took the map's lowest, far under it, and reached only the mist's top; ground that far under a floor lies between
  two and stands on the lower. Else it stands on the
  first floor below it that the picture has at its foot and still has a few pixels further down: a pillar passes every
  height on its way down, a floor stays. A character's pixels stand on the floor under its feet, whatever they are seen
  before. **Limits:** a floor reached only by a step up from the commonest passes for a roof; where nobody can walk
  there is no floor (the hall's gallery); a floor's last pixels before its rim stand on the one below; a battle on such a
  picture (`01__port_heavy`) has one depth, 0.5, as no walk grid is its own.

## Wisps and drift
- **Two layers of the pattern's plain noise (`clouds.rs`, `wisps`: a small picture of its own, see "The passes")**, stretched along the drift into streaks, each going at its own pace and sliding
  slowly across it, both bent by a third that goes slower still: the wisps change shape as they go. Finer than the
  clouds' shadows, which are wide dark patches.
- **From a battle's low camera they are stretched away from it** (`stretch`): seen under less than 34 degrees (the
  park 26, the passage 23.5) the same wisps are foreshortened into thin level streaks, and each line of sight, which
  goes over more ground for its height, passes through several and evens them out: a flat haze with no banks or gaps.
  Scaled by the square of the pitch's sine over that of 34 degrees, wisps, lumps and swell look as deep as from a
  steeper camera; the drift's way is scaled with them. Not on walking maps, whose pitch is always 30. Check:
  `--ground-mist-debug 2` in `01__port_park` against `01__port_trabant`.
- **The swell:** waves of height run through the mist along its drift, 3.2 times as fast as it, their fronts across
  it and some 180 pixels apart: in a trough the mist stands 0.62 as high as at rest, on a crest 1.42, and the lumps
  inside ride up and down with it. Each step through the volume takes the swell between that on the ground and that
  where the way to the camera leaves the mist's top, so a wave is seen from the side as it passes. With the wisps
  alone the mist moved in its plane only, and looked flat.
- **Who stands in it blocks the swell a little:** behind each shadow caster's feet, down the drift, for some 70 pixels
  and widening, a quarter of the swell is left and the mist lies a fifth lower; before them it piles up by 0.3. From
  the feet's places alone, in the shader: nothing is stepped for it.
- **Every pattern's offset is turned over on its own count:** the shader gets each as a share of that pattern's
  period, from the whole way gone. An offset made from another pattern's turned-over share (the lumps' from the wide
  wisps', the second look-up of what bends them) jumped whenever that one turned over, every 48 s for the lumps: the
  mist changed shape at once. `no_pattern_jumps_as_another_turns_over` checks all of them.
- **The drift** goes from right to left on screen, a little toward the camera, unless the location's entry gives
  another way; its pace swells and ebbs (two slow sines summed into the way gone, so it never turns back). All from the
  frame's time (`State::frame_time`: the refresh the frame waited for; in a deterministic run the game's clock, so it
  draws the same mist). By the clock as it is drawn, 2 to 25 ms after that refresh when the GPU is busy, the banks
  jittered back and forth against an even drift.
- **Its pace is the location's** (`mist.rs`, `IN_PORT` and the others): the port's is the fastest, the city's and the
  museum's grounds' a little calmer, that of the large interiors (the scrolling ones with their fights, the silos, the
  reactor) slow, and that of the small rooms slower still. It scales the clock of all the patterns, so swell,
  billowing and change of shape slow down with the drift; what walkers, attacks and falls do to the mist keeps its speed.

## Light
- **The painted light:** the map's colours in linear light, in 8-pixel cells blurred over about 20 pixels each way,
  times a gain: mist is far paler than the ground it lies on, and with the ground's own colour it could not be seen on
  lit ground at all. A faint cool light of its own keeps it from vanishing in the dark; where the painting is dark the
  mist is dark, so it does not lift the blacks.
- **Lit in space, in a grid fitted to the camera's view** (`mist_light`): columns of 4 × 4 game pixels, 16 levels each by
  height over the ground up to where the steps through the mist start. By height, not by depth: the mist is a thin
  layer, and levels of depth would mostly lie outside it. The mist's shape stays each pixel's own; its steps only take
  their light from the grid. One light for a pixel's whole depth of mist gave it the ground's colour and one cloud's
  shadow all through: it passed for a stain on the ground, and its gaps and the clouds' shadows were the same soft
  dark patches. The columns lie fixed on the map, as the low mist's pixels do ("The passes").
- **The banks throw shadows on each other:** each cell goes toward the light through the mist, so every lump and every
  bank the fluid leaves has a lit side and shades what lies behind it. How much mist there is is worked out once for each
  cell first (`mist_fill`), and the ways to the light look it up there; past the grid's edge, which is the screen's,
  they take the mist itself. Each cell needs its own bend of the wisps: eased between a column's foot and its top, the
  banks' shadows fell elsewhere. The light stands to the upper right, as the clouds' moon, in every
  location (the painting tells no direction), but lower (`MIST_LEAN`): on the moon's own steep way the mist is too thin a layer for its shadows to show.
- **The casters' shadows fall into it:** where the shadow pass ran, each cell is looked up in its shadow map and loses
  light in shadow, most of the moon's and the lamps' and less of the sky's, so who stands in the mist throws a soft shadow
  through it. How much goes by the shadows' strength (`MIST_SHADE`): the mist lies over the ground's shadow, so with only
  the ground darkened a stronger shadow stays washed out. Under a cloud it keeps more of them than the ground does
  (`MIST_SHADE_KEPT`; `Light.md`, "Shadow maps"), or who stands in thick mist there has none (the city crossing).
  Without shadows in it the mist hid the shadows on the ground and the characters floated: the game's own flat shadows, drawn after the mist with
  `--no-real-shadows`, anchored them better than no shadow at all. A cell's place in the shadows' camera space comes
  from the scenery depth the ground's fit gives it, through the location's line bent to each caster's feet as the
  shadow pass bends it (`Light.md`, "Shadow maps"), or the shadows start a dozen pixels off. In a walk its "Not
  through floors" holds for the mist, too, by the ground the mist lies on (`mist_past_ledge`): or who stood on a
  platform left dark blobs in the mist below that the ground didn't show.
- **The moon's light gives the mist its form, a cloud takes it:** by the sky's share of the light on the ground below
  (`Light.md`, "Cloud shadows"), each level asking for the cloud at its own height, the mist goes over to the colour of
  the shaded ground under it (`MIST_MUTED`). Its waves are seen by how much paler than the ground it is: with the sky's
  light left to it they stood out more under a cloud than in the moonlight, and darkened only as much as the ground they
  stay as clear against it. Pale mist also hides the cloud's shadow, as it covers most of the ground, and the
  characters stand nearly black in it (`01_port`, by the helicopter, as the old man leaves). Check: the city crossing with
  `--ground-mist-debug 3 --no-god-rays`, the mist's light flat under the clouds.
- **Colour:** the sky's and the moon's light are only as strong as the painted light there, and take most of their hue
  from it (`MIST_TINT`), never bluer than the moon's own. In fixed cool colours the mist lay over warm ground as a grey
  film and took a third of the picture's saturation in `04_city`. Where nearly nothing is painted (the sea) they stay
  cool. Lamps keep most of their colour. Indoors all of it is the lamps', a little paler than on the floor, or the banks can't be told from it.
- **How bright it is on the whole** (`MIST_LEVEL`): the night pictures are to stay gloomy, and light added to make the
  banks stand out lifts all of them. So what makes the mist more pronounced goes only where neither a cloud's nor a
  caster's shadow falls on it (`MIST_CLEAR`): the shadows keep their dark, and the banks stand out against them. After a change to the light compare the scene's mean brightness in several places,
  over some moments, with the build before and with `--no-ground-mist`: outdoors, indoors and under heavy clouds (the city crossing), as each has
  another mix of the lights.
- **It lights who stands in it:** the characters' light from the scenery is raised by the location's amount of mist
  (`Light.md`, "Light from the scenery").
- **It hides what it covers** by 0.85 of its own opacity: scattering alone, with little hidden, left the ground and
  the boots as clear as without it, and the mist looked laid under them.

## Lights of attacks and fire
- **The game has no lights, only what it draws.** Every effect that glows (a shot's flash, an explosion, the Ion Rifle's
  beam, lightning, the flamethrower's stream, the game's burning ground and flame over a burning character) is drawn by adding its
  colours to the picture (Direct3D's destination factor ONE, the source ONE or SRCALPHA), and smoke, blood and a dying
  body's fade are blended over it instead. The effects are drawn in `location_frame`'s late pass (each object's vtable
  +0x54) and the mode's draw after it, which come after the bodies and `shadow_texture_upload`. So the triangles the
  renderer is given with an adding blend, from that hook to the frame's end, are the lights, whatever class drew them:
  no effect class needs to be known.
- **The port's own fire** (`Fire.md`) is not blended so: it gives its glow itself (`lights::glow`).
- **Gun muzzles** glow too little to be found so, and a stun gun's current is drawn with the body, before the hook: both get a light
  of their own (`Light.md`, "Light from attacks and fire"). The current's reaches the mist close to the body only, or it
  turns blue all around.
- **What adds but is no light:** the 3D fonts' letters (damage numbers, "Enemy Turn"), and a character's status marks
  other than its flame; both are told apart by their hooks. The battle's tile marks and the selection's brackets are drawn
  before the hook or blended over. A glow under about a twentieth of full strength is as good as none (the faint green
  left by a pulsing mark).
- **Place, colour, life:** a triangle's middle on screen and its depth give its place and height as for any pixel
  (`ground.rs`); its size times its colour (the vertices', times the texture's mean under it, from 8 × 8 of its texels)
  how much it adds. A frame's triangles are summed in squares of 64 game pixels, each a light: as strong as all it
  adds, in its glow's own colour deepened (a flame's texture is mostly dark around a bright core), reaching 34 game
  pixels and as far again as it is wide. The Medusa's current (`electric_current_draw`) is told by its hook and is one
  light that reaches 80 pixels: its pictures are large, mostly dark and lie over each other, and it blazes for more than
  a second, so by its size it lit the mist of the whole battle. A light takes over one fading out near it and fades to a third in 0.11 s once
  its effect is gone, so a flash of one tick shows at any frame rate; fire flickers with its own animation. The eight
  strongest are given out.
- **A frame late:** the mist's pass runs before the effects are drawn, so it takes the lights of the frame before.
- **Known gap:** fire painted into the scenery (a background sprite) lights the mist only as far as the map's painted
  light around it does, without flickering: those are not drawn through Direct3D.
- **Check:** `--ground-mist-debug 9` prints each glow gathered (place on screen, depth, size, colour); a replay with
  shots and fire: `ReplayBattle.sh` of a `01__port_citadel` battle with napalm, `--ground-mist --ground-mist-debug 3`
  for the light alone.

## The fluid
- **A grid fixed to the ground** (`flow.rs`): 176 × 112 cells of 6 map pixels around the view's middle, moved with it
  by whole cells. A battle's picture shows its characters 1.8 times as large as a walking map does, so there a cell,
  and every length below, is that much larger. Per cell: the flow over the ground, how far the mist there has been
  carried, how much mist the flow has brought there (banks, puffs), how much it is churned up, and how much of it is
  trodden away. The grid's outermost cells are never stepped, so what a move of the grid brings onto them is dropped:
  a flow or a pressure left there pushes on the cells beside it for good, and the fluid never comes to rest.
- **Over the ground, not the picture:** a cell is 1 / sin(pitch) longer away from the camera than across, so a whirl
  is round on the ground and flat on the picture.
- **A flow that keeps its volume:** each step what flows into a cell is made to flow out of it (ten rounds of Jacobi,
  starting from the last step's pressure), so mist pushed aside goes around and curls in behind; the flow then carries
  itself and all the rest along (each cell takes the values from where its mist was a step ago). The grid smears whirls
  out as it carries them, so each is pushed around its own middle a little, but only those turning faster than 0.6 a
  second: with all of them the faintest kept each other going and the fluid never came to rest.
- **Nothing in the step makes the flow faster.** The push that keeps a whirl turning grows with how fast it turns,
  while the smearing it makes up for is none where the flow is the same all along its way: a jet along a wall or
  through a gap one cell wide. There the push outran the calming, the jet fed itself, and among scattered scenery (a
  yard's rubble, a fence's posts) a walk past was enough to set the whole grid whirling at thousands of pixels a
  second, never to rest. So the push turns a cell's flow but makes it no faster than the fastest of the flows it was
  mixed from a step ago (what the smearing took), and after the step no cell flows faster than the fastest did before
  it: the volume is kept only roughly (few rounds, an old pressure, cells the scenery cuts apart), which among such
  scenery can feed a jet too. Over open ground neither changes anything to speak of.
  `it_comes_to_rest_among_scattered_scenery` walks four through rubble.
- **The wisps go with the flow:** the shader looks the mist's pattern up as far back as the mist was carried (to 48
  pixels; it returns in 5 s), so the wisps curl with the whirls.
- **What is trodden away is apart from what flows.** A flow that keeps its volume closes in behind whatever moves
  through it: with the mist's amount carried by the flow alone, the return flow brought the banks back and the grid's
  smearing did the rest, and a path was gone within a second. So what a walker or a blast takes away is held in a field
  the flow does not move, and what it shoved aside in the one the flow carries: a path stays where it was trodden while
  its banks roll off in curls. The path's edge goes with 0.6 of how far the flow passing over it has carried the mist,
  and comes back as that calms.
- **Each step through the volume takes the fluid of the place it is over**, not the pixel's: a path is a cut through
  the mist, seen from the side, with its near bank standing before it. The amount is the mist's density and, squared,
  the height of its top; churning raises the top by 0.4 for each unit and makes it lumpier.
- **Who moves it:** each shadow caster's feet (so only with real or soft shadows on), by where they stood a frame
  before, the more the nearer walking pace. A character put elsewhere (over 500 map pixels a second) moves nothing. The
  mist within 8 pixels of the feet takes 0.55 of their speed (legs are no wall) and is churned up.
- **How much an enemy moves goes by its body, not its squares** (`girth.rs`): the Stinger on 3 × 3 squares is no
  wider than a Garcia on 2 × 2, the Cripple on as many twice as wide, and a Hound fills its one square far less than
  a man. So the lower half of the body, which goes through the mist, is measured from the shadow map's triangles, on
  average over its first seconds in view, as steps change it. Its path, the mist it takes along, its stride and its
  footfalls' puffs go by that; heroes, and all outside a battle, move as much as a man.
  - **Larger, on 2 × 2 and 3 × 3: by how far it spreads around the upright.** A man's path and a share of what its body
    has more, as most of a man's path is room around him that a larger body has no more of: 1.2 times as wide for a
    Garcia and the Stinger, 1.5 for the Cripple.
  - **Smaller than a man: by the surface of its lower half,** the root of its share of a man's: 0.65 for a Hound, 0.8 for
    the Little Girl, 0.4 for the Judge's and Grandma's children. The spread does not tell a small body: a Hound's, along
    its way, is larger than a man's.
  - **Measured over the ground, not in camera space,** whose depths are squashed: there an Incubus seen from the side
    was three times as wide as another in the same pose. `VIEW_TRANSFORM` and `WORLD_TRANSFORM` undone give true lengths.
  - **Check:** `--ground-mist-debug 9` prints each enemy's spread, surface and path (`treads a path`).
- **A walk sets in over a moment:** a walker moves the mist by the square of how far into its walk it is, which
  takes 0.7 s for a man or a smaller unit and so much longer for a wider one. At once in full, a unit on 3 × 3
  squares blew a hole as wide as itself the moment it set off. A spot of thin mist under whoever stands was tried
  instead and looked wrong: the mist lies around the legs of who stands in it.
- **A trodden path:** a walker shoves the mist from under its feet, all of it within some 12 pixels and less out to
  50, into a ring around them: beside its way, less ahead, hardly behind (where it would fill the path at once), so
  none is lost. It shoves what the flow has brought under its feet too, first of all: the bank it shoved up ahead a
  moment ago lies in its way at the next step, and left there (with only the mist at rest taken) it stayed in the
  path behind the walker, which was then more than half full as soon as it was trodden.
- **Footfalls:** every half stride (13 pixels) a foot comes down 6 pixels beside the walker's way, left and right by
  turns, and throws a puff aside and a little back. Keeping its volume, the flow turns each puff into a pair of whirls
  that goes on outward: a row of curls rolls off either side of a path.
- **The boat of the arrival** (the actor `ponton`) is no walker: the mist dissolves in a circle at its bow, a little
  wider than the boat (`flow::Bow`), with no push, bank or whirl, and the lane that leaves behind it closes as a
  trodden path does. A gust off the bow with banks and curls was tried in several strengths and looked unnatural. Who
  sits in it treads no mist. It is under way when the scene opens, so the lane behind it is laid at the first frame,
  back along its course, the more closed the longer ago the boat was there. What tells that it is under way, and where
  to, is the walk the game has given it (`Character::walk_goal`): that is there from the first frame, while the boat
  itself first moves up to a second later, as the frames after loading are slow, and only bobs once moored. Over the
  black sea the mist could not be told from the water, as the clouds' shadows leave next to no moonlight there and
  brighter water (`WATER`) changes nothing: a still, wide, faint light lies on the mist at the landing place
  (`LANDING`). Check in real time too, not only in a deterministic run, whose first frames come evenly: `--background
  --no-background-limit --input Source/Verify/Inputs/NewGame.txt --skip-videos --save-screens`, with
  `--ground-mist-debug 2` for the mist alone; 9 prints the boat's place and course.
- **It creeps back:** mist goes between two cells by their difference times how much of it the two have, as a heavy gas
  spreads over the ground: an edge that moves in from the banks, not a blur. With that a path is half filled after two
  to three seconds; it also fills evenly, to a third in 10 s. The banks spread the same way and thin in 7 s.
- **The scenery stands in it:** the cells under what rises well over the mist's crests are solid (found once per map
  from its depth picture: every point of a wall lies over its foot, every point of a crate's top over the ground it
  stands on, and a cell is solid with a sixth of its points). Nothing flows into them, and nothing is shoved or thrown
  across them: a cell takes part only if the straight way to it from the feet or the blast is open.
- **Gusts** (`Gust`): what moves the mist at once empties its middle into a ring around it, throws the wisps outward,
  churns the mist up, leaves whirls around it that turn one way and the other by turns (three and five around, placed
  by where it is: each pair throws a curl outward) and may blow along a way, which the flow rolls up into a pair of
  whirls going that way; or it adds mist. A push straight outward leaves nothing behind, as a flow that keeps its
  volume has none. What a gust takes away is held in two fields: what stays away as long as a trodden path, and what
  is back in some three seconds; a gust says how much of each.
- **Only what moves is stepped:** the cells where the mist flows faster than 1.5 pixels a second or is churned up take
  the fluid's step; the others that are not at rest (paths, banks, wisps on their way back) only creep and ease back,
  every fourth step. The picture for the GPU is rewritten the same way. A grid at rest is not stepped, uploaded or
  sampled.
- **Steady and the same in every run:** steps of 1/60 s of the frame's time, at most eight a frame, whatever the frame
  rate; the mist never feeds back into the game.
- **Shown between its last two steps**, by the time not stepped yet, so up to a step late: a frame is rarely a whole
  number of steps long, and with the last step shown as it is the wisps around a walker went on by one step in one
  frame and by none or two in the next (`the_picture_goes_on_evenly_in_uneven_frames`).
- **A picture of it is written only once no frame reads it:** several frames may draw with the same one (none was
  stepped in between), so it is kept until the last of them is done. Given back after the first, it was overwritten
  while a slow GPU still read it, for a grid that had moved on.
- **Check:** `--ground-mist-debug 4` shows the fluid alone (carried to the right redder, down the picture greener, less
  mist darker, churned up paler). A change that only makes the step faster keeps every picture's bytes: run the old and
  the new `flow.rs` side by side through walks, blasts and scattered scenery. The unit test `preview` writes pictures of a walk past a crate and of a blast, seen
  from above, and prints what the fluid costs a frame:
  `MIST_PREVIEW=<folder> cargo test --release --offline --manifest-path Source/Runtime/Cargo.toml mist::flow -- --ignored --nocapture`.

## Attacks
- **Every attack's effect starts in `attack_effect_start`**, the heroes' weapons and the enemies' attacks alike: the
  attacker's object and a block with the effect's kind, the attacker's and the target's tiles and the weapon. It is
  the moment of the shot, the launch, the blow or the blast going off. `weapon_hit` is not enough: it tells when
  something thrown or launched lands, but several classes have a hit method of their own that never goes through it
  (the flame thrower, Jet Elmer's rockets), and a gun's comes at the shot anyway. So the mist is moved from the
  effect's start, and `weapon_hit` only brings a strike that waits for a flight forward to the moment it lands.
- **The weapon's class** (`Item::attack_kind`, the template's `classType`; `Tools/Analysis/Scripts/AttackKinds.py`
  lists the 70 with their templates) picks its row of `EFFECTS` in `mist/attacks.rs`: what happens at the attacker (a
  muzzle's blast, blown toward the target), along the way (a beam, a flame's stream) and at the target, each with its
  reach, how much it clears, how long that lasts and how much it stirs; how many times the shot comes and how far
  apart; and how long what is thrown or launched is on its way (the rocket 0.65 s, the napalm 0.87 s and the guided
  missile 1.17 s, measured in the first battle, the SmokeRider's rocket 0.5 s in its own; the others by guess). The guided missile shares class 8 with the Energy Generator and the
  Thunderbolt and is told from them by its kind number (13, theirs 11). A tile's place on the map comes from the
  battle's own picking run backwards (`unit_cards::grid_on_map`).
- **A strike waits for its landing:** a rocket is on its way for as long as the way is far (some 220 pixels a
  second), so a time by its row came early for a far target and late for a near one. Its trail goes by that pace; its
  strike comes when `weapon_hit` says so, and by itself only after 1.6 times the flight, for a class whose hit the
  game never tells of.
- **One attack, once:** an effect of several parts calls `attack_effect_start` again for each part, and the impact
  comes after: an attack of the same class on the same tile within two seconds is the same attack. An impact with no
  effect before it (a time bomb or a mine going off, a blast set off by something else) moves the mist as a whole attack.
- **A time bomb and the Incubus's mine move nothing when laid or thrown:** their effects (kinds 0x25 and 0x2a,
  `DELAYED_EFFECTS`) carry the weapon's class like any attack's but only leave the object. It goes off at the start of
  a later enemies' turn with a `weapon_hit` and no effect before it.
- **A barrel goes off with the hit that breaks it:** the game shows its explosion then, but deals its damage (the
  barrel's own `weapon_hit`, with no effect before it) half a second later, and tells nothing of it sooner. So an
  attack that hits a tile where an explosive barrel stands (the one obstacle with a single health point: `obs_barrel.ss`,
  the crates have 10,000) brings the barrel's blast with its own strike, and the barrel's impact after it is that
  same blast. A barrel caught in another blast's area, not on its target tile, still comes at its impact.
- **The rows:** guns stir the mist at the muzzle (11 to 30 pixels around, the dart gun's and the pistol's the
  smallest, the shotgun's the widest) and take a quarter of it or so away there, back within seconds, with a smaller
  patch where the bullet lands: a shot is a plain disturbance, not a hole. The Uzi's comes twelve times through its
  burst, from its muzzle's flash on (the game queues that flash and the effect's start together), the flame thrower's stream ten times while it blazes. A launcher leaves a small puff at its barrel, the
  rocket's blown back. A rocket (the launcher's, the SmokeRider's, Jet Elmer's; not the guided missile, which falls from the sky) leaves a trail
  along its way, a narrow lane stirred and blown after it, each part as it passes and the rest when it lands. Blasts (grenades, rockets, the time bomb, a barrel, the Incubus's) empty some 50 to 66 pixels
  around them for long, the guided missile's 165 (it stirs no more than a grenade's: over that width more wound the whole battle's mist up for
  half a minute), with a wave around it twice as far that stirs the mist and takes none. Fire (the flame thrower's stream and where it ends, the Molotov,
  napalm, matches) keeps the mist away longest. The Ion Rifle and the Energy Thrower cut a lane. Liquid nitrogen and
  gas make mist instead of taking it. A blow of a blade, a claw or a bat stirs a small patch where it lands; an attack
  with no row of its own counts as such a blow.
- **A light that comes up strong where none or a faint one was** (`lights::bursts`; a rocket's flame goes before its
  explosion) is a blast too: what the game draws going off without an attack. An attack's own flash can add to its row's gust.
- **Check:** `--ground-mist-debug 9` prints each attack (the class, the two places on the map, the time);
  `ReproBattle.sh` with `INPUT=Source/Verify/Inputs/BattleRocket.txt` and `--repair-items "turn;equip cw_missile.s
  Sullivan"` (or another weapon, with its ammo) fires it in the first battle, `--ground-mist-debug 2` shows the
  patches. Not fired there: the flame thrower and the grenade (the target is out of their reach), a barrel, and the
  enemies' attacks.

## Falling bodies
- **The death animation's sound tells when the body lands:** most play "upadek.wav" (Polish: a fall), "ha_fall.wav",
  "gufall.wav" or "st_fall.wav" on that frame (`Tools/Analysis/Scripts/DeathSounds.py` lists them), just as the body's
  mean height stops dropping. The game itself marks no such moment. A tick plays the sounds of the frame it starts
  at, so the hook before `character_update` sees the frame as its sound is due.
- **Ten have no such sound.** Lucy, the Needle and the Sister of Mercy land all the same, and the Incubus drops onto its
  knees: their frames are in `falls.rs`, measured from the height of their triangles. The Messiah hangs on at the wall,
  the Cripple sags on its legs and the Judge's children crawl on the ground alive: they move nothing. Nor do the Singing Mutant
  and the SmokeRider's two men, whose falls are not measured.
- **Where the body lies, not where it stood:** it falls up to a square past its feet. The triangles gathered for the
  shadow map give its middle, length and width over the ground, measured from its feet, as a character's depths are a
  little off the ground's. So a body off the screen, or with neither real nor soft shadows, moves nothing, as with
  walkers.
- **Three gusts along it,** the outer two blown on outward. They reach past the body's own width: the body hides what is
  cleared under it, and with a few pixels more nothing of it was seen.
- **By the unit's size:** how far they reach and how hard they push goes by its squares, not by its body as a
  walker's path (1 on one square, 1.7 on 2 × 2, 2.4 on 3 × 3), but a body smaller than a man counts for as much less as
  on its path. The body's own length only says where along it they lie.
- **A push, not a blast:** it swells and dies down over 0.4 s, with few whirls. All at once and with a grenade's whirls it
  drew rings in the mist around the body and looked too strong.
- **Check:** `--ground-mist-debug 9` prints each fall and its size (`falls to the ground`): `--level 01__port_castlegate --deterministic --input
  Source/Verify/Inputs/BattlePoisonDeaths.txt` brings down two Garcias in view (2 × 2);
  `02__sewers_shogoth` has units on one square, `03__museum_stinger` one on 3 × 3.

## The drift around the scenery
- **The drift goes around what stands in the mist** (`Scenery::drift`): once per map, a drift that keeps its volume and
  goes into no solid cell is worked out over the whole map (the cells of the fluid; 90 rounds, each overstepping by
  0.7), as how much further along the mist is in each cell than it would be over open ground. The shader looks the
  wisps up that much further along: they slow before a wall, run along it and hurry past its corners, with nothing to
  step each frame.
- **0.6 of it:** with all of it the wisps stand still in the lee of a wall and are stretched out of shape there.
- **Check:** `--ground-mist-debug 6` (held up bluer, sped on redder); `--log-shadow` prints how many cells are solid
  and how long both took.

## The squares through the mist
- **The battle's squares are drawn before the mist** (the move range, the overlays, the modes' squares: all through
  `battle_square_draw`), and the player plans by them. Their draws are kept (`Layer::Through`) and drawn once more
  right after the mist is laid over the twin, 0.8 of as much as the mist hid there: under thin mist they are as
  drawn, under thick mist four fifths as strong, with the mist's shape faintly on them. Drawn again, they are tested
  against the bodies drawn since, so they stay behind the characters' legs.

## The passes
- After the 3D scene's bodies and the shadow pass (`shadow_texture_upload`'s hook): the mist at a third of the twin's
  resolution each way (half where the twin is under 1200 rows), then scaled up by depth, with
  a grain of under one of the picture's 256 levels against bands, then blended over the twin as the first draw of its
  next pass, after the light. The game's effects, flames and status texts are drawn after it, over it. A dying body fading
  out comes after it too and gets a mist of its own (`Models.md`, "See-through models drawn whole").
- **The wisps have a small picture of their own** (`clouds.rs`, `wisps`: 128 × 128, one value a texel). Look-ups of the
  fine layer lie several texels apart from one low pixel to the next, so the picture has to fit the GPU's texture cache:
  from the clouds' pattern (256 × 256, two values), a single one of them a step made up a quarter of the march. Its texels are
  fitted to what the linear filter makes of them; plain means of the pattern's put some eight times as many of the
  mist's pixels off by more than 4 of 256 levels.
- **Where the scenery's depths end, the mist meets them in a ramp:** the mist would end with the depths from one twin
  pixel to the next (a pipe before the misty ground behind it). Near an edge a pixel of the scenery takes the mist of
  both sides' surfaces, as it is at that pixel, by the edge's soft form the depths' upscaling keeps beside them
  (`Direct3D.md`, "The edges' soft form"): a smooth ramp along the painted edge, a game pixel to either side.
- **Without upscaled depths** (the depth twin holds the game's own, one per game pixel) the pixel takes the mist of
  each of the 3 × 3 game pixels' surfaces around it, by how near each lies (a quadratic B-spline). That softens the
  game's pixels but keeps their stairs, so it is only the fallback.
- **A character's pixels keep their own depth,** so its edge in the mist is as fine as the twin: nearer than the
  scenery's depth there (the upscaled one where the plane drew it, as the shadow pass tells them).
- **Only near an edge:** the pass that evens the low mist out also marks where there is mist and not all of it on one
  surface; elsewhere the scaling up is one bilinear look-up. Done for every pixel, the edges' work cost 2.6 ms a
  frame.
- **The low mist's pixels lie fixed on the map, not on the screen:** the twin's first pixel's place on the map (the
  camera, less the world's shift, in twin pixels) gives how far the low pixels are moved back and which of the 16
  offsets each starts at, so a place keeps both as the camera goes. On the screen's own grid the mist at every edge of
  the scenery, where a low pixel is taken or left by its depth, changed with each pixel the camera went and flickered
  while walking. Where a game pixel is not a whole number of twin pixels, up to half a twin pixel of that is left.
- **The fluid's picture is painted anew whenever the settling cells were stepped,** not at every fourth step by its
  count: frames of two steps each (a tick's length) starting on an odd step never end on a fourth one, and the picture
  then stood still from the moment the flow had calmed, a blast's whirls frozen over the battle while the fluid itself
  had long come to rest. `the_picture_shows_the_fluid_as_it_is_at_any_frame_rate` checks it.
- **The fluid's picture follows the view at once:** when the grid moves on by a cell in a frame too short for a step,
  the picture is painted anew; else that frame had none, and the paths were gone for it.
- **Check:** `--ground-mist-debug 1` shows heights (under the ground blue, in the mist's reach green to yellow, above
  red), `2` the mist's amount as grey, `3` the light it is in, `4` the fluid, `5` the casters' shadows in it, `6` the drift
  around the scenery, `9` logs the glows. A location not in the list gives the same pictures with
  and without `--no-ground-mist`.

# The ground mist

Direct3D (Metal) only, not in F1's original look. Modules: `render/mist.rs` (the locations, the painted light, the
drift), `render/mist/flow.rs` (the wake), `render/lights.rs` (attacks and fire), `render/mist.metal` (`mist_at`),
`render/renderer/mist.rs` (the passes), `render/ground.rs` (a pixel's place in the location); effect: `Features.md`; cost: `Performance.md`, "Cost of the options".

## Where it lies
- **Which locations have mist** nothing in the data says: `mist.rs` lists them with how much each has (the port, the
  sewers, the city's streets; no interiors, no roofs).
- **It is a volume, marched through:** from the highest crest down to what a pixel shows, eight steps go along the way
  to the camera, each with the mist of the place that way passes over at that height (a walking map is seen from one
  side everywhere, a battle's picture from its camera's place). Front to back, so a bank stands in front of what is
  behind it and over the shins of who stands in it; a crate or a car rises out of it, with no line where anything
  meets it. The place and height come from the pixel's depth as for the clouds' shadows (`Light.md`, "Cloud
  shadows").
- **Its shape:** a body 11 game pixels high where it is thinnest and 30 on a wisp's crest (of an upright thing in the
  picture's middle, where a character is some 65 tall), dense at its foot and thinning evenly to its top; a pattern of
  lumps in space (noise of three sizes, 64 × 64 × 32, repeating) adds to it and takes from it, the more the higher up,
  so the top is ragged and there are lumps and hollows inside. The lumps go with the drift and rise slowly, which
  makes it billow. Taking hollows only (never adding) left mist in the lowest third alone, flat again.
- **What was tried before, and why it was not enough:** one layer on the ground looked painted there, with the
  characters drawn on top, and was taken for the clouds' shadows; a sheet whose height came from the flat pattern
  alone had relief but no inside, and nothing in it told where a character stood. Height seen from the side, lumps,
  and above all shadows tell mist.
- **Dense enough to cover the ground:** on lit ground it must hide a third to two thirds of what is under it to be seen
  at all (the Trabant battle), while dark ground shows it at once (the port's map): so it is thinner by up to 0.45
  where the painting is dark. And pale ground shows mist of the ground's own brightness only as a blur (the citadel):
  the mist takes 5.2 times the painted light, well above the ground's.
- **The steps must not show as layers:** started at the same height in every pixel they did, most of all in the
  casters' shadows, which are either on a step or not. Each low pixel starts its steps at one of 16 offsets, in an
  ordered pattern over 4 × 4 pixels, and a pass evens the low mist out over those (weights 1, 2, 2, 2, 1 each way,
  which counts every offset alike, only among pixels at about the same depth) before it is scaled up. A different
  offset by pixel alone, not evened out, showed as a woven grain.
- **A character's depths are a little off the scenery's under it**, each by its own amount (`Light.md`, "Shadow maps":
  up to 0.014 in Z, where the mist's whole height is about 0.012 in a battle), so some stood, to the mist, above it or
  under the ground. Each caster's feet give how much deeper the ground under them is than the character there, and a
  character's pixels (nearer than the scenery) are moved by that of the feet nearest on screen. The ground's depth
  there is the fitted ground's where the scenery under the feet is within a step and a half of it (the picture's
  depths come in steps, and idle feet sway across them), going over to the scenery's own (a platform) from there to
  three steps, and is eased over 0.15 s: a switch between the two, or a step crossed while walking, moved the mist on
  the legs at once, which flickered. Without soft shadows there are no feet, and characters keep their own depths.
- **The scenery's depths come in steps** (8 bits): in a battle a step is about a fourteenth of a character's height,
  a third of the mist's, and ground that is not quite level (a raised slab) showed bands 3 to 4 game pixels wide. The
  pass evens each depth out over the surface around it, up to 5 game pixels up and down the picture (the steps run
  across it), only among depths within a step or two; and heights under three quarters of a step count as the ground.
- **None where nothing is painted:** the black around a map's scenery has depths like any ground (the sewers' map), and
  mist greyed it. The share of each 8-pixel cell that is not pure black, blurred a little, gates the mist. None either
  far under the ground (openings in a wall, whose depths lie behind it); the port's water, a little under the ground,
  has it.
- **A walking map's ground is one depth** (0.5, where its characters stand), so its mist needs no fit; a map with
  floors at several heights would have mist only on that one (none of the listed maps).

## Wisps and drift
- **Two layers of the clouds' pattern**, stretched along the drift into streaks, each going at its own pace and sliding
  slowly across it, both bent by a third that goes slower still: the wisps change shape as they go. Finer than the
  clouds' shadows, which are wide dark patches.
- **The drift** goes from right to left on screen, a little toward the camera, unless the location's entry gives
  another way; its pace swells and ebbs (two slow sines summed into the way gone, so it never turns back). All from the
  game's clock, so a deterministic run draws the same mist.

## Light
- **The painted light:** the map's colours in linear light, in 8-pixel cells blurred over about 20 pixels each way,
  times a gain: mist is far paler than the ground it lies on, and with the ground's own colour it could not be seen on
  lit ground at all. A faint cool light of its own keeps it from vanishing in the dark; where the painting is dark the
  mist is dark, so it does not lift the blacks.
- **Lit from above, through itself:** each step takes the light left by the mist already passed on the way down
  (seen from above, about what lies over it), to no less than 0.22 of it: bright on top, dim in the hollows and deep
  inside. Its top is also shaded by its slope (toward the light brighter): the painting tells no direction of light, so
  it stands to the upper right in every location.
- **The casters' shadows fall into it:** where the shadow pass ran, each step is looked up in its shadow map and keeps
  0.2 of its light in shadow, so who stands in the mist throws a soft shadow through it. Without this the mist hid the
  shadows on the ground and the characters floated: the game's own flat shadows, drawn after the mist with
  `--no-real-shadows`, anchored them better than no shadow at all. A step's place in the shadows' camera space comes
  from the scenery depth the ground's fit gives it, through the location's line bent to each caster's feet as the
  shadow pass bends it (`Light.md`, "Shadow maps"), or the shadows start a dozen pixels off.
- **It hides what it covers** by 0.85 of its own opacity: scattering alone, with little hidden, left the ground and
  the boots as clear as without it, and the mist looked laid under them.

## Lights of attacks and fire
- **The game has no lights, only what it draws.** Every effect that glows (a shot's flash, an explosion, the Ion Rifle's
  beam, lightning, the flamethrower's stream, burning ground, the flame over a burning character) is drawn by adding its
  colours to the picture (Direct3D's destination factor ONE, the source ONE or SRCALPHA), and smoke, blood and a dying
  body's fade are blended over it instead. The effects are drawn in `location_frame`'s late pass (each object's vtable
  +0x54) and the mode's draw after it, which come after the bodies and `shadow_texture_upload`. So the triangles the
  renderer is given with an adding blend, from that hook to the frame's end, are the lights, whatever class drew them:
  no effect class needs to be known.
- **What adds but is no light:** the 3D fonts' letters (damage numbers, "Enemy Turn"), and a character's status marks
  other than its flame; both are told apart by their hooks. The battle's tile marks and the selection's brackets are drawn
  before the hook or blended over. A glow under about a twentieth of full strength is as good as none (the faint green
  left by a pulsing mark).
- **Place, colour, life:** a triangle's middle on screen and its depth give its place and height as for any pixel
  (`ground.rs`); its size times its colour (the vertices', times the texture's mean under it, from 8 × 8 of its texels)
  how much it adds. A frame's triangles are summed in squares of 64 game pixels, each a light: as strong as all it
  adds, in its glow's own colour deepened (a flame's texture is mostly dark around a bright core), reaching 34 game
  pixels and as far again as it is wide. A light takes over one fading out near it and fades to a third in 0.11 s once
  its effect is gone, so a flash of one tick shows at any frame rate; fire flickers with its own animation. The eight
  strongest are given out.
- **A frame late:** the mist's pass runs before the effects are drawn, so it takes the lights of the frame before.
- **Known gap:** fire painted into the scenery (a background sprite) lights the mist only as far as the map's painted
  light around it does, without flickering: those are not drawn through Direct3D.
- **Check:** `--ground-mist-debug 9` prints each glow gathered (place on screen, depth, size, colour); a replay with
  shots and fire: `ReplayBattle.sh` of a `01__port_citadel` battle with napalm, `--ground-mist --ground-mist-debug 3`
  for the light alone.

## The wake
- **A small fluid on the ground** (`flow.rs`): 128 × 80 cells of 8 map pixels around the view's middle, moved with it by
  whole cells. Per cell a velocity beside the drift, how far the mist there has been carried (which bends the wisps: the
  shader looks its pattern up that far back) and how much of it is gone.
- **Who moves it:** each shadow caster's feet (so only with soft shadows on), by where they stood a frame before: the
  mist within some 15 map pixels takes their speed and is pushed out from under them, the more the nearer walking
  pace. A character put elsewhere (over 500 map pixels a second) moves nothing.
- **The mist is displaced, not bent:** each cell also holds how much mist there is. A walker shoves what lies under
  its feet into a ring around them, beside its way and ahead (hardly behind, where it would fill the trench at once),
  so none is lost. It leaves a trail with about half its mist a second after it passed, three quarters after five
  seconds and all of it after some ten, with banks beside it and a wave before it. The shader takes the amount as
  the mist's density and, squared, as the height of its top. Bending the wisps by how far the fluid moved them, as
  the wake first did, read as a picture being distorted: only a fifth of that is left (at most some 10 map pixels
  behind a walker).
- **What filled a trail within two seconds,** before anybody saw it, each as much as the others: the mist dragged along
  by the walker followed it into the trail (the amount now goes with the flow by 0.15 of it); the drift carried
  through the cells a fraction of a cell a step blurred it away (the grid itself now goes with the drift, by whole
  cells and a rest the shader is told); and the seeping between cells that keeps single cells from standing out (now a
  third of what it was). The flow's own parting and meeting moves the amount by 0.3 of what it would.
- **Kept from piling up, mostly:** each step 0.6 of the flow's parting and meeting is taken out of it (six rounds of
  Jacobi, starting from the last step's pressure), so mist pushed aside also flows around the walker and curls in
  behind. All of it would let nothing be pushed aside; none would pile it up without end. Then everything is carried
  along by the fluid and the drift, and eases back (the motion in about a second, the carried wisps in two, the
  amount in seven): the wake closes.
- **Blasts:** a light that comes up strong where none was throws the mist around it outward at once, up to 24 map
  pixels, and pushes it on outward, which empties its middle.
- **On the picture, not the ground:** the cells lie on the map as painted, so in a battle a circle on the ground is
  flatter by the camera's pitch; the feet's and a blast's reach are flattened to match.
- **Steady and the same in every run:** steps of 1/60 s from the game's clock, at most four a frame, whatever the frame
  rate; the mist never feeds back into the game. A fluid at rest is not stepped, uploaded or sampled.
- **Check:** `--ground-mist-debug 4` shows the wake alone (carried to the right redder, down the picture greener, thinned
  darker).

## The passes
- After the 3D scene's bodies and the shadow pass (`shadow_texture_upload`'s hook): the mist at a third of the twin's
  resolution each way (half where the twin is under 1200 rows), then scaled up by depth as the shadows' light is, with
  a grain of under one of the picture's 256 levels against bands, then blended over the twin as the first draw of its
  next pass, after the light. The game's effects, flames and status texts are drawn after it, over it.
- **Check:** `--ground-mist-debug 1` shows heights (under the ground blue, in the mist's reach green to yellow, above
  red), `2` the mist's amount as grey, `3` the light it is in, `4` the wake, `5` the casters' shadows in it, `9` logs the glows. A location not in the list gives the same pictures with
  and without `--no-ground-mist`.

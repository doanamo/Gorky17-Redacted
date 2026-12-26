# The ground mist

Direct3D (Metal) only, not in F1's original look. Modules: `render/mist.rs` (the locations, the painted light, the
drift), `render/mist.metal` (`mist_at`), `render/renderer/mist.rs` (the passes), `render/ground.rs` (a pixel's place in
the location); effect: `Features.md`; cost: `Performance.md`, "Cost of the options".

## Where it lies
- **Which locations have mist** nothing in the data says: `mist.rs` lists them with how much each has (the port, the
  sewers, the city's streets; no interiors, no roofs).
- **It is a layer on the ground, seen through from above:** a pixel has as much mist as stands above its place in the
  location, falling off with its height over the ground (a third left at 7 game pixels of an upright thing in the
  picture's middle, where a character is some 65 tall). So one formula gives the ground all of it, a boot most, a knee
  little, and a crate or a car rises out of it, with no line where anything meets it. The place and height come from
  the pixel's depth as for the clouds' shadows (`Light.md`, "Cloud shadows"): characters need no other handling, as
  the game compares their depths with the scenery's.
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
  slowly across it, both bent by a third that goes slower still: the wisps change shape as they go. A wisp also stands
  higher than the thin mist between, which feathers the top.
- **The drift** goes from right to left on screen, a little toward the camera, unless the location's entry gives
  another way; its pace swells and ebbs (two slow sines summed into the way gone, so it never turns back). All from the
  game's clock, so a deterministic run draws the same mist.

## Light
- **The painted light:** the map's colours in linear light, in 8-pixel cells blurred over about 20 pixels each way,
  times a gain: mist is far paler than the ground it lies on, and with the ground's own colour it could not be seen on
  lit ground at all. A faint cool light of its own keeps it from vanishing in the dark; where the painting is dark the
  mist is dark, so it does not lift the blacks.
- **It scatters more than it hides:** what lies under it loses 0.4 of the mist's own opacity, so tiles, items and boots
  stay clear.

## The passes
- After the 3D scene's bodies and the shadow pass (`shadow_texture_upload`'s hook): the mist at a third of the twin's
  resolution each way (half where the twin is under 1200 rows), then scaled up by depth as the shadows' light is, with
  a grain of under one of the picture's 256 levels against bands, then blended over the twin as the first draw of its
  next pass, after the light. The game's effects, flames and status texts are drawn after it, over it.
- **Check:** `--ground-mist-debug 1` shows heights (under the ground blue, in the mist's reach green to yellow, above
  red), `2` the mist's amount as grey, `3` the light it is in. A location not in the list gives the same pictures with
  and without `--no-ground-mist`.

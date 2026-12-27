# The floating dust

Direct3D (Metal) only, not in F1's original look. Modules: `render/dust.rs` (the rooms, the room's light),
`render/dust.metal` (`vertex_dust`: the specks, `dust_moved`: the air), `render/renderer/dust.rs` (the draw); effect: `Features.md`; cost:
`Performance.md`, "Cost of the options".

## Where it floats
- **Which locations have dust** nothing in the data says: `dust.rs` lists them, the small rooms no battle is fought
  in, most of them entered by one character alone (the port's castle, citadel, store, tunnel and worker's room, the
  city's hotel entrance, elevator, factory, garage, shop and tenement).
- **Dust or mist, never both:** a location with the ground mist (`Mist.md`) has no dust, and a test of `mist.rs` keeps
  the two lists apart. The rooms the mist has (the harbour chief's office, the silos, the laboratory's rooms) keep it.

## The specks
- **Nothing is kept from frame to frame:** a speck is worked out anew from the time and its cell of a grid that lies
  on the map, so the specks stay in the room as the camera goes and a zoom enlarges them with it. A deterministic run
  draws the same specks every time (the time is the game's clock).
- **Three grids,** each with at most one speck a cell (about seven cells in ten have one): two of fine specks about a
  game pixel across, and one of few, large, soft and faint ones, as if near the camera and out of focus. Each grid
  drifts its own way at about a game pixel a second, and a speck wanders within its cell on two slow turns of its
  own, glints as it turns in the light, and fades in and out over twenty seconds to a minute. It comes back as
  another: elsewhere in its cell, or not at all.
- **A small square for each speck,** one for every cell that may be in view, placed by the vertex shader; a cell
  without a speck, or with one in the dark, gives a square of no size. Asked for every pixel of the picture instead
  (which cell is it in, is its speck here) the same specks cost 0.1 ms a frame at 3.5× and, with the air's movement,
  0.4 to 0.6 ms (0.3 with that worked out on a coarse grid); as squares, nothing that can be measured, at any resolution.
- **Never smaller than a twin pixel can show:** at a small window a speck is drawn wider and as much fainter instead,
  or it would flicker as it crosses pixels.
- **Not beyond the map's rim:** a speck near it is cut there. On the black around the map the half outside stood out,
  a row of bright dots along the picture's lower edge.
- **In front of everything in the room:** the specks are added over the scenery and the characters alike, under the
  interface. They take no depth: the small rooms' grounds are not known (`ground.rs` has only the locations of the
  clouds and the mist), and specks this small don't show which side of a character they are on.

## The air
- **The room's air moves unevenly:** slow currents carry the specks some 10 game pixels to and fro, differently from
  place to place, over the grids' own drift. With the drift alone every speck of a grid went the same way at the
  same pace.
- **A walker stirs it:** around each character (a column some 70 map pixels up from the feet) the specks are moved
  out of its way and around it, by up to 14 and 9 map pixels, less with the distance (gone some 80 pixels away). How
  much follows the walker's pace: full at a walk within a third of a second, and calm again over a few seconds once
  it stands, so the specks drift back. Up to four walkers, the most stirring first.
- **A jump is not a walk:** a character moved far in one frame (a scriptlet placing it), or seen again after another
  screen, stirs nothing.

## Its light
- **A speck shows by the light of the place it floats over,** taken once per map from the painting: the mean colour
  of each 8 × 8 map pixels, blurred over two cells each way, so a speck takes the light of the room around it and not
  of the one thing painted under it (a dark crate in a lamp's pool). In the dark parts of a room there are no specks,
  as dust shows in a beam of light only.
- **As a share of the room's own full light** (the brightness nine in ten of its cells stay under): by the painting's
  brightness alone a dim room (the store) had none at all. A room whose full light is low still has fainter specks,
  down to 0.6: as bright as a lit room's they glowed in the dark like sparks.
- **Mostly white:** a speck takes about a third of the light's colour. In a lamp's full colour the specks in the store
  were yellow and were taken for sparks.
- **Added to the picture,** so a speck brightens what is behind it and can never darken it.
- **Check:** `--no-floating-dust` gives the room without them, and `--floating-dust-strength 2` shows them plainly. A
  location not in the list gives the same pictures with and without `--no-floating-dust`.

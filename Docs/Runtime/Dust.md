# The floating dust

Direct3D (Metal) only, not in F1's original look. Modules: `render/dust.rs` (the rooms, the room's light),
`render/dust.metal` (`fragment_dust`: the specks), `render/renderer/dust.rs` (the draw); effect: `Features.md`; cost:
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
  game pixel across, and one of few, large, soft and faint ones, as if near the camera and out
  of focus. Each grid drifts its own way at about a game pixel a second, and a speck wanders within its cell on two
  slow turns of its own, glints as it turns in the light, and fades in and out over twenty seconds to a minute.
- **A speck never reaches its cell's rim,** so a pixel asks only its own cell of each grid. A speck free to cross
  cells would need the cells around asked too, nine times the work for the same picture.
- **Never smaller than a twin pixel can show:** at a small window a speck is drawn wider and as much fainter instead,
  or it would flicker as it crosses pixels.
- **In front of everything in the room:** the specks are added over the scenery and the characters alike, under the
  interface. They take no depth: the small rooms' grounds are not known (`ground.rs` has only the locations of the
  clouds and the mist), and specks this small don't show which side of a character they are on.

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
- **Added to the picture,** so a speck brightens what is behind it and can never darken it. Pixels with no speck are
  left out of the draw (`discard_fragment`): written as zeros they cost a write into every sample of the twin.
- **Check:** `--no-floating-dust` gives the room without them, and `--floating-dust-strength 2` shows them plainly. A
  location not in the list gives the same pictures with and without `--no-floating-dust`.

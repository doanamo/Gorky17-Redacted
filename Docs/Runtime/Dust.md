# The floating dust

Direct3D (Metal) only, not in F1's original look. Modules: `render/dust.rs` (which rooms, their light, floor and
obstacles), `render/dust/specks.rs` (the specks), `render/dust/air.rs` (the fluid that carries them),
`render/dust.metal` and `render/renderer/dust.rs` (the draw); effect: `Features.md`; cost: `Performance.md`, "Cost of
the options".

## Where it floats
- **Which locations have dust** nothing in the data says: `dust.rs` lists them, the small rooms no battle is fought
  in, most of them entered by one character alone (the port's castle, citadel, store, tunnel and worker's room, the
  city's hotel entrance, elevator, factory, garage, shop and tenement).
- **Dust or mist, never both:** a location with the ground mist (`Mist.md`) has no dust, and a test of `mist.rs` keeps
  the two lists apart. The rooms the mist has (the harbour chief's office, the silos, the laboratory's rooms) keep it.

## The room
- **All eleven rooms have a true camera in perspective,** and the game's view matrix takes the room's places to it
  (`VIEW_TRANSFORM`, then x and y over the depth). Taken back through its inverse, the painted scenery's depths give
  real places: the floor comes out level at the height of the walkers' feet, everywhere in the picture. So nothing
  has to be fitted to the painting, as `ground.rs` does for the clouds and the mist. The matrix squashes the three
  axes differently, so its inverse is not its transpose.
- **The room's units differ from room to room** (a man is 0.4 to 8 of them tall): every length here is counted in
  body heights, by the tallest character seen in the room.
- **The floor is where the walkers' feet are,** as it changes: the elevator takes them from one level to another.

## The specks
- **Each has its own place in the room,** kept from frame to frame, and is drawn through the game's camera with the
  characters' depth: it passes behind a pillar or a person, and is the smaller the further off it is. A speck lives
  14 to 50 seconds, fading in and out, and comes back elsewhere.
- **Evenly over the picture:** a new speck is put at a random point of the picture and somewhere between the camera
  and the scenery there, one for every 255 game pixels. A flow that keeps its volume leaves them even. One that
  leaves the picture (the elevator's view scrolls) comes in again at the opposite edge.
- **None right before the camera** (nearer than about half the way to the walkers), nor before scenery painted that
  near (a cut wall): out of focus there, they were pale blobs. The rest before the walkers are a little soft.
- **Never smaller than a twin pixel can show:** at a small window a speck is drawn wider and as much fainter instead,
  or it would flicker as it crosses pixels.
- **Not beyond the map's rim:** a speck near it is cut there. On the black around the map the half outside stood out,
  a row of bright dots along the picture's lower edge.

## The air
- **The room's own currents** are slow (under a hundredth of a body height a second), a flow in space that keeps its
  volume and shifts over a minute or two; each speck wanders a little by itself besides.
- **Walkers stir a fluid** (`air.rs`): the flow over the floor, seen from above, in cells of 0.07 body heights on a
  grid of 112 × 112 around the walkers. A body moves the air mostly level and much the same from the feet to the
  shoulders, so one layer does for the height; it fades out from there to half a body over the head.
- **What makes it air:** a body only takes the air at its own place along (half its pace). That the air ahead gives
  way to both sides, flows back beside the walker and closes in behind follows from the flow keeping its volume (a
  staggered grid, 10 rounds of Gauss-Seidel from the last step's pressure). Pushing the specks away from a walker by a
  formula instead looked like a magnet: they went aside and came back the way they had gone.
- **Each step sheds a whirl** (`Shed`): from the walker's left and right side by turns, growing over 0.3 s where it was
  let go, the fastest (1.5 times the pace) 3 cells from its middle, and turning so that the air between the two sides'
  whirls follows the walker. From there on the flow has it: the whirls carry each other along, merge and die down (to
  a third in 4 s). It grows only where the way from its middle is open, else a walk along a wall stirred the air
  behind it. A body going straight on leaves a wake as straight as a rule, and even with its shoulders swinging only
  one in fifty specks beside its way ever turned full circle.
- **Whirls are not kept up by pushing them** (vorticity confinement, as the mist's fluid has it): giving them energy
  fed the flow until all the room's air was churning after two walks through it, and with the energy held level it
  went into whirls the size of a cell, gone at once.
- **They lean toward the camera:** what flows away from it rises by 0.6 of that, less the more the camera looks down.
  Whirls that lie level like a plate are seen from the side in a room with a low camera, and the specks in them went
  to and fro instead of around. The same at every height, this too keeps the volume.
- **Carried along by a curve through sixteen values,** not a line between four: the plain way smeared a whirl of a
  body's width away within half a second. It never goes beyond the four values around it, so carrying the flow makes
  it no faster.
- **Eddies smaller than a cell** push each speck at random, by 0.15 of the flow's speed there: without them a whole
  column of specks turned as one, and with much more of it the whirls were lost in the jitter.
- **The scenery stands in it:** a cell with a few of the picture's points between a quarter and nine tenths of a body
  over the floor is solid. Only the sides the picture shows are known, which is enough for a wake to go around a
  pillar. Where someone walks nothing stands, whatever the picture says.
- **Steps of 1/30 s,** whatever the frame rate; the specks are carried every frame, so they move smoothly. Only the
  cells around what moves are stepped, and air at rest costs nothing.
- **Who stirs it:** the characters among the shadow casters, so only with real or soft shadows on. A jump (a scriptlet
  places someone) stirs nothing.
- **Check:** the unit test `preview` prints the flow and its whirls for a walk past a pillar, and the cost:
  `cargo test --release --offline --manifest-path Source/Runtime/Cargo.toml dust::air -- --ignored --nocapture`.
  `--log-shadow` prints a room's floor, body height, obstacles and the time each frame takes.

## Its light
- **A speck shows by the light of what is painted where it is seen,** taken once per map from the painting: the mean colour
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

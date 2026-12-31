# The picture: Direct3D on Metal

The game's Direct3D 6 drawing runs on Metal (`render/renderer.rs`) at the window's resolution; this is the default, the
Software Renderer the alternative. Tests and repro scripts use the Software Renderer except the `direct3d` group.

## What the game draws through Direct3D
- **Pretransformed vertices only:** the game transforms and lights everything itself; Direct3D only rasterizes, so
  scaling the picture means scaling screen x and y.
- **Little of the API is used:** indexed triangle lists (characters), 4-vertex fans (effects, the menu's flare), line
  lists; D3D5-style render states only. No vertex buffers, texture stages, transforms or lights.
- **Textures** are 8×8 to 256×256 (plus a 1024×1024 shadow), mostly RGB565, a few ARGB 4444 (3D fonts, blood). The game
  makes no mipmaps and uses no colour key: RGB565 transparency comes from blend modes where black adds nothing or white
  changes nothing.
- **Mixed CPU and GPU drawing:** background, panel, portraits, text and cursor are drawn by the game's own code into the
  same back buffer and Z-buffer, through several `Lock`s a frame, before and after the 3D scene. Only characters and
  effects are 3D.
- **The driver dialog** picks the first device that isn't "Software Renderer", so the hardware device is reported first.

## Twins, Locks and Flips
- **Why twins:** the game reads and writes 640×480 16-bit surfaces on the CPU, so each GPU target has a high-resolution
  twin; a `Lock` after GPU drawing must shrink the twin into guest memory (the only CPU waits), and an `Unlock` paints
  back only the pixels the game changed.
- **Colour marking:** shrunk colours have their low bits flipped so a game write of the same colour still counts as a
  change; the game reads colours at most one step off. Without it, old frames survived under redrawn pixels.
- **Depth:** guest memory holds only one 16-bit depth per game pixel; pixels whose twin depths differ are repainted on
  every Z-buffer write, or the battle grid's tiles z-fight.
- **Ordering:** both threads share one Metal device and queue, so the GPU runs work in submission order without fences.
- **Tracing** needs the real picture in memory, so it reads back at every flip. Costs: `Performance.md`, "How a frame's
  Locks work".

## Resolution and smooth edges
- **Twins follow the window** (640×480 up to 8×, lowered by the render scale), are remade on resize, and are shown 1:1;
- **The edges are smoothed on the finished scene by default** (SMAA, `renderer/smaa.rs`), before the interface, the
  labels and a body fading out are drawn. Three passes: the picture's edges (a contrast of at least 0.06, and half of the
  strongest beside it), how much of each pixel lies on the other side of the straight line the edge's steps stand for,
  and the mix. Our own shaders after the method's idea: the ends of an edge are searched for pixel by pixel (up to 24) and
  the areas worked out, without its lookup textures, and diagonals get no treatment of their own.
- **Only where a model is seen:** an edge counts where a pixel on either side of it shows a model, by the objects'
  outlines (`draw_outlines`) and the depth twin, so the painted backgrounds stay sharp. What has no number of its own
  there (a thrown thing) is drawn into them as `NOBODY`, but not an effect pass over a body (`Models.md`).
- **After the light and mist, not before:** those are laid on pixel by pixel by depth, so they leave steps of their own
  along a dark model before bright mist, which multisampling, done before them, can't smooth.
- **With `--no-smaa` the scene is multisampled** (4× by default, `msaa`). In Low Power Mode there is neither.
- **The battle's coloured squares are smoothed by neither:** the game draws them over the finished scene. Their edges'
  contrast is low.
- **The twin has one sample a pixel; multisampling is only for the drawing of the scene** (`open_pass`): the background and
  the 3D models go into a pass with four samples a pixel that exist in tile memory only (memoryless textures), and it
  ends resolved into the twin's picture and depths. The light, mist, motion blur, blood and fire are worked out once a
  pixel, so they and the interface over them are drawn with one sample, which spares storing and loading four
  between the two passes. Every pipeline of the twins' passes is made for both (`Sampled`).
- **The frame can't be one pass:** what comes between the two reads the depths and the resolved picture around each
  pixel, which tile memory (one's own pixel only) doesn't give. Effects that only read the depth twin don't end the
  open pass: their command buffer is committed ahead of it (`end_pass_for_depths`), so they must read nothing that pass
  draws.
- **The depths kept are sample 0's**, the pixel's own (not the nearest or a blend, which would be another surface's):
  what is laid over the scene ends at a model's edge pixel by pixel.
- **A multisampled pass that doesn't cover the twin** (a menu, the map or the clip ending inside the frame) starts from
  the picture and depths so far, drawn into all its samples (`fragment_carry`). A pass can't read what it resolves into,
  so it ends into a second pair of textures, which become the twin's.
- **A body fading out over the finished scene** is drawn with one sample, as its colours look for its own depths of an
  earlier pass: its outline is not smoothed while it fades, by SMAA neither.
- **The depths are kept past the frame only where something needs them** (`close_pass`): a background that covers the
  whole twin (`plane_covers`) starts its pass without loading, so the frame before drops them. Whatever else draws next
  gets its depths from guest memory.

## How triangles are drawn
- **Pixel centres:** Direct3D 6 has them at whole coordinates, Metal at .5: every vertex moves half a pixel.
- **Depth** is rounded to 16 bits as the original Z-buffer stored it, and clamped rather than clipped.
- **Perspective-correct** by default; the original turns perspective correction off.
- **Main menu brightness:** art multiplied onto a grey clear (DESTCOLOR, ZERO). Metal follows Direct3D's definition; the
  Software Renderer comes out about 1.7× brighter, so the Metal menu is darker. Not checked against Windows.
- **Translucency** is smooth where the Software Renderer dithers.

## Characters behind scenery: the Z-buffer calibration
- **How the game hides characters:** per pixel, not with layers: every frame it writes each background pixel's depth
  from the location's depth picture, then draws characters with LESSEQUAL. A GPU background would have to carry that
  depth picture.
- **Calibration:** while a location loads, the game draws 256×256 one-pixel triangles at known depths and reads the
  Z-buffer back into a depth → Z table; if the table is uniform after 10 tries it quits with "DirectX initialization
  failure". At most window sizes the shrink missed these tiny triangles and characters showed in front of walls, so
  `depth_calibration.rs` answers that Lock with an exact CPU rasterization under Direct3D 6's rules.
- **Repro:** `ReproSave.sh`; quick save slot 31 (Cole by a wall and lamp post).

## The game's own pixels: filters
- **No hidden detail:** a location's scenery is one picture of the whole map at the screen's scale (no high-resolution
  backgrounds in the data), reaching the screen 1:1.
- **MetalFX spatial** (macOS 13+, FSR-1-like) is the default upscaler of the game's pixels, called through the
  Objective-C runtime; sharp bilinear if unavailable. The temporal scaler and frame interpolation need motion vectors
  and depth: useless for a 2D picture.
- **MetalFX's input is compared in 16 bits and goes through a buffer:** the spatial upscale depends only on its input,
  so the same picture again (a camera standing still) reuses the last output. The paint compares the picture's game
  colours (RGB 565, half the bytes of its 32-bit values) row by row with the last upscaled picture's, and only a changed
  picture is widened into opaque values in a shared buffer, which a blit copies into the private input texture on the
  GPU. Filling a texture from the CPU (`replaceRegion`) rearranges the pixels into the GPU's tiled layout on the CPU:
  about 2% of a walk's game thread. The renderer's values buffers are reused once the GPU is done with them, so a
  buffer's identity never stands for its contents (the shadow pass's smoothed depths are keyed on the depth cache's
  version).
- Compare: `CompareFilters.sh`.

## The location's background
- **Original:** the camera object holds the location's background and depth pictures, loaded with the location by
  `camera_load_background` (`f_00430310`) from `background\<name>` in the location's `sprite.dat` and never changed
  while it lasts. A `.jpg` (59 of them, 640×480 up to 1640×480) is decoded into one whole picture (kind 0x457); a `.bkg`
  (8 maps, up to 2600×1916 in `04_city`) is raw RGB 565 pieces, mostly 256×256, read in place from the pack. The depths
  (`.zbf`, the game's 16-bit Z values) are laid out the same way.
- **The same background is not loaded again:** `camera_load_background` keeps the name it loaded (camera +0x80) and
  returns at once when given it again (the location loaded anew: a save of it loaded there, also after leaving and
  coming back), though `change_location` has unmapped the pack and mapped it again (`location_data_load`). A `.bkg`'s
  pieces then stay pointers into the old view (the depths of `01_port` are one whole picture, not in the pack). On
  Windows an unmap and a map of the same size most likely give the same address (not checked); the port's
  `MapViewOfFile` takes freed address space wherever it fits best, and the save's other locations' `other.dat` views
  come and go in between, so the pack could land elsewhere and the pieces were read from it shifted or from another
  file: the scenery black or garbled for good, in the original's look too, and the characters not drawn (why was not
  traced; they show again with the fix). Repro: `--level 01_port_chief`, then F9 twice with a quick save in `01_port`
  (the second load maps the pack 0x190000 lower). **Port** (hooks.rs, on `location_data_load`): the name is cleared, so
  every location load reads its background from the pack as mapped now.
- **Each frame** `location_frame` locks the Z-buffer (`lock_depths`), blits the view's part of the depths
  (`camera_draw_depths`) and lets each enabled object draw its depths (vtable +0x3c), then locks the picture and blits
  the colours (`camera_draw_background`) and the objects' colours (+0x40). The blits (`camera_blit`) are opaque copies
  at the camera's whole-pixel position, clipped to the camera's clip rectangle, MMX copies ending in `emms`; they leave
  alone what lies outside the map (the camera goes up to 50 rows below its bottom) and outside the clip rectangle: there
  the panel's rows stay as drawn, and the game redraws them only where they change. If a Lock fails, its whole block is
  skipped and the frame goes on.
- **Background sprites:** only the .ba and .aba classes (`background_sprite_draw`, `_draw_depths`; every other class's +0x3c
  and +0x40 are empty) draw on the CPU: animated scenery, a frame of their .spr over the colours and of their .spz over
  the depths, written unconditionally (key colour or runs left out), reading neither the picture nor the Z-buffer. Few
  have a .spz (`01_port`, `03_museum_observator`, `05_laboratory` one each), whose frame is the picture's modulo their
  count (`Light.md`, "Animated scenery": the port corrects them). Nothing else reads the Z-buffer during a
  frame.
- **Port** (`background_plane.rs`, Direct3D on Metal with MetalFX or the neural upscaler's backgrounds): the renderer holds the whole map once per location
  and twin size: the colours upscaled by MetalFX (the next whole scale up, at most 8192 pixels a side; a fraction such
  as 3.5× samples between its pixels), the depths as the game's 16-bit values (an R16 texture) and upscaled as the
  colours (`upscale_depths`, below). Both are drawn at the camera's position between pixels and at its zoom ("The zoom"
  in `Runtime/Motion.md`), inside the clip rectangle and the map only. The rectangle moves with the world between pixels,
  but its sides at the frame's edges stay there: nothing else clears the pixels it would leave, which kept an earlier
  frame's once the panel no longer covered them. The colour Lock is skipped, so the game draws none of it:
  the port draws the enabled background sprites itself, in the game's order, each frame upscaled once per frame picture
  at the map's scale (MetalFX, its shape upscaled into the alpha as the interface's pictures) and blended over the plane
  at its map point, placed and clipped as the plane. The Z-buffer's Lock is skipped too unless an enabled sprite has a
  .spz: then the blit is skipped, and memory is filled with a value the sprites' depths are told apart from (0xfffe;
  zoomed, also the camera's zoom buffer, which the sprites write and the game stretches into the Z-buffer). The game
  steps these animations far slower than the port draws (the port's water: a new picture every third frame of a
  deterministic run), so with `smooth-scenery-animation` each new picture fades in over the last one, premultiplied and
  in one pass, over as many draws as the last one lasted (counted per sprite and sprite set, so the deterministic runs
  stay the same): a frame later than the game's, which a looping animation never shows. Their depths are still written into memory for the CPU's readers. The picture's memory is filled with one colour
  (`PLANE_FILL`). Memory holds no background then; every Lock that needs the picture
  reads the twin back (it is marked as lagging). The scenery's depths for the shadow pass are made on the GPU from the
  depth map and the sprites' painted depths (`plane_scenery`), and the shadows' feet calibration reads them from the
  map's CPU copy (`scenery_depth`), both at the map point each game pixel's middle shows. The depths' hook leaves
  the x87 stack as the blit's `emms` does.
- **The map's key** tells the plane, its colours and the scenery's light which map they were made from: both pictures'
  layouts plus pixels sampled across them, as a new location may reuse the last one's memory. Sampling is too slow for
  every frame, so the key is worked out once per load and kept. A hook on `camera_load_background` forgets it, not one on
  the location's load: besides the two location loads (`change_location`, `f_00411940`), `f_00421660`, an object's
  method, puts up a background of its own without one. The key is forgotten once the load is over, so one asked for
  while pictures are half loaded doesn't stay. The camera's fields (size, kinds, pointers, piece counts) are compared
  at each use as well. The same background loaded again gives the same key, so nothing is upscaled anew. Check:
  `Source/Verify/Measure/CompareLocationChange.sh`.
- **The game's depth picture is a rough hull of its scenery:** blocky (steps of about two game pixels) and off by
  several pixels (the observatory's telescope: its wheel's outline a few pixels out, the depth under the bracket about
  10 pixels below the metal, the bracket's holes much smaller), so at a high scale characters were cut by edges that
  weren't the scenery's. Picking among the 2×2 nearest game pixels by colour moves an edge by one game pixel at most:
  not enough.
- **First the hull's edges are moved to the painting's** (`scenery_hulls.rs`), at the game's resolution and by up to 8 pixels. Such
  a hull may be whole pixels off with its holes as well: the railing on the observatory's platform has its depth on the
  bare floor beside the rail, and holes on the rail. Votes by colour can't mend that, as the floor beside the rail looks like the
  floor through the holes. So surfaces are told apart by the way between them: a pixel belongs to the one whose middle is
  nearest, an edge in the colours being a long way, and gaps of up to four pixels don't part a surface. What lies right behind a moved edge and
  has its colour takes its depth.
  - **Only on clear evidence:** the colours need an edge at the new place and hardly one at the old. Without that, struts and cables at
    `01_port` went and walls frayed: among beams, planks and rubble there are edges everywhere.
  - **Limits:** a thin post may lose a short piece where its colours are those behind it (the scaffold of `01_port`), and a moved edge may end in a step where
    the evidence does (the far edge of the ground in `01__port_bulldozer`).
- **The depths upscaled and cut again along the colours** (`scenery_depths.rs`; `recut_layers`, `recut_votes`, `recut_depths`,
  `recut_edges`): around each game pixel, within 8, the depths are sorted into up to four layers, one for each surface
  whatever its slope (`recut_layers`). With one layer a fine pixel takes the bilinear blend of its 2×2 nearest game pixels:
  one surface, its depth steps smoothed. With more, the game pixels around vote for their layers, weighted by how alike their
  mean colour is to the fine pixel's and how close they are; the game's own layer starts ahead, by a share of all the votes, so where
  colours tell little the hull stays. Colours are compared by their square roots, as most edges lie in the dark, but not down to
  black, where a model's noise would count.
  - **Layers, not a near and a far side:** split by the middle of the depths around it, a pixel where three surfaces
    meet had another split than its neighbour, so the edge between them came out as barbs and islands, and steps smaller than the split's were
    lost. A layer means the same in every pixel, whatever else is near.
  - **A pixel's layer is the one with the most votes around it,** not of its own
    alone: each pixel deciding for itself left the edge frayed, with hairs and islands of a pixel or two on the wrong
    side, which the ground mist showed at once. The votes are averaged over a Gaussian 0.4 game pixels wide and, where the
    edge runs straight (the votes' structure tensor), 2.5 long along it: some hulls fit well but their colours tell little,
    and a round Gaussian left those ragged. Its depth is the four nearest on that layer,
    blended, else that of the layer's game pixels nearest.
  - **Check after a change** with `--dump-scenery-depths FOLDER` (`depth_study.rs`: the edges drawn over the colours, the game's own
    beside them): the ladder of `01_port_silos` (its shaded edges as dark as what is behind them), the observatory's telescope
    (a hull far off its picture, thin spokes and wires) and its platform's railing, and the quay and bushes of `01_port` (many surfaces close together), each with and without the neural upscaler.
  - **Not the upscaler's model on the depths themselves** (not tried): what is wrong with them is where the edges lie, which only the colours
    tell; and a blend of two depths is a surface between them.
- **The edges' soft form is kept beside the depths** (`fine_edges`): how much of what is around a fine pixel lies on
  the near side (the depths' sides, blurred over half a game pixel: a half on the edge itself, 0 and 1 a game pixel
  off it) and the depth on the other side. A depth is one side or the other, but what must meet the scenery
  softly (the ground mist) blends the two sides by it. The votes' own share is no such measure: it is far from 0 or 1
  well off an edge. With multisampling it also cuts within a pixel (`fragment_plane_depth_edges`, a second pass over the
  plane's depths): the samples across the edge get the other side's depth, so what stands behind scenery is antialiased
  there as at its own outline. Upscaling the depths by MetalFX could not do this: a blend of two depths is a surface
  between them, not a softer edge. Sample 0 always keeps the pixel's own depth, as the later passes (shadows, mist, fire,
  motion blur) read that one for the pixel and compare it with the map's. The cut of a character behind scenery then follows
  the edge MetalFX drew (the observatory's telescope at frame 1200 of `--level 03_museum_observator`; the Trabant
  battle's boulders, and a battle tile beside a pipe ends along its own edge instead of the pipe's steps). The shadow
  pass tells characters from scenery by the same fine depths (`fine_scenery`: the fine map where the plane drew, the
  game pixel's where a sprite's own were painted); its scenery depths and its feet calibration stay at
  the game's resolution, taken from the right side of an edge (`Light.md`, "Beside an edge").
- **The animated scenery's depths are cut the same way** (`renderer/placed_sprites.rs`): its frame's depths are laid over the
  map's and its picture over the map's picture, and the map is cut again there, 16 game pixels beyond what changed. So
  everything that reads the map's fine depths has its edges too; painted into the depth twin by the Unlock, they were
  steps of a game pixel in the mist and the light (the observatory's bridge). What the frame covers is kept and put
  back when the sprite goes or the queue's cut arrives there. A moving sprite's next picture cuts only where its depths differ
  from the last one's: the laboratory's train, 705×385, would take the GPU several frames' time whole. The queue
  cuts along the game's depths without sprites, so the renderer has a copy of its own to lay them on. The Unlock paints
  a sprite's depths only if its picture can't be had. Check: `--dump-scenery-depths` (`…-sprite…-placed`), and `--log-bridge`
  for the parts cut (`background sprites' depths`), with the moving bridge and train of `Light.md`, "Animated scenery".
- **Fine detail** (`scenery_detail.rs`, `scenery-detail`): MetalFX sharpens edges but makes no texture, so from about 3×
  rough surfaces look soft. A noise in map coordinates is multiplied into the upscaled map once, after the depths are cut
  along its clean colours, and into the background sprites' frames at their map point, so the water doesn't stand out;
  drawing a frame costs nothing more, and a load needs a second copy of the upscaled map for a moment.
  - **How fine:** two layers, 1.5 map pixels and three of the upscale's pixels (0.75 at 4×). Finer noise would change
    strength with the camera's place between pixels, as the plane samples the map bilinearly: a shimmer while scrolling.
  - **How strong:** by how much the painting itself varies there (the mean root of its luma's distance from its 3×3
    mean, so many small differences count and one edge hardly does, less what JPEG and 565 leave in flat areas), limited
    to that of the quietest places 4 and 8 pixels around. Without that limit smooth things look sandy along their
    outlines (the Trabant's window frames). It levels off where the painting is busy: in proportion, it buried the
    ribs of `05__lab_group3`'s metal plates. Near-black takes none.
  - **Not on narrow smooth strips between rough areas** (the rims of those plates, about 4 game pixels wide), which have
    no quiet place around: none where the smoothest of 16 lines through a pixel is much smoother than the average of what
    lies around it. Neither half works alone: along themselves the rims vary as much as the Trabant battle's concrete
    does, and the smoothest line against the average line is about the same for both.
  - **No depths used:** the grain does not shrink with distance or follow a surface's slope.
  - **Check:** two runs with `--save-screens`, one with `--no-scenery-detail`. The picture's mean stays within 0.02 of
    255 in each channel, and flat or dark places within 0.1.
- **Upscaled by a model instead** (`--scenery-pictures FOLDER`, a study: `scenery_pictures.rs`): the map's colours come
  from a 4× picture made outside the game, where the folder has one; where not, the game writes the map's own colours
  there (deblocked, as MetalFX gets them) to make it from. The depths are cut along the picture's edges, and it gets no fine
  detail. Such pictures are the game's art in another form: never
  committed or published. What the models tried on the Trabant battle, `05__lab_group3` and `01_port_store` do:
  - **Small models trained to look sharp (GAN) redraw edges and surfaces far cleaner than MetalFX, but invent** where the
    painting's pattern is one or two pixels wide: a scribble for the Trabant's grille, wavy netting for the lab's tilted
    grating, twig-like cracks on cobbles. 4xNomosWebPhoto_RealPLKSR (CC-BY-4.0) most, WinkyUpscaler 2 Detailed
    (Apache-2.0) clearly less. They also darken light pictures a little.
  - **The invented parts can be told from the rest:** upscaled in all 8 orientations (flipped, transposed) and turned
    back, real edges agree and invented patterns don't. The mean of the 8, faded into MetalFX's upscale where their
    spread is large for the brightness, with MetalFX's broad colours put back, keeps the clean edges and gives the
    grilles, the grating and the cobbles back. It costs 8 runs a map, so it can't be done while a location loads.
  - **The background sprites' frames** (water, lamps, doors) have pictures too, the game writing out every frame of the
    location. Each is painted on the map and upscaled on the same tiles as the map, so that it equals the map's
    picture where it changes nothing; how far it differs is its shape. That way unchanged parts neither show a seam nor
    flicker. In the original's art `01_port`'s fire at 1504, 606 lies about 3 pixels beside the map: sharper pictures
    show the edges of its rectangle more.
  - **In the game itself** (the settings under "Neural upscaler", `render/upscale_model/`; the launcher also calls it the second pass): the network without a library, on the
    GPU, from the author's safetensors file in `Data/Upscalers/`, which `Source/Build.sh`
    downloads. `network.rs` writes each network down as a list of layers. A second engine runs it on the CPU (`cpu.rs`): the
    reference for the GPU's, only in the tests. The three (`neural-upscaler-model`), all Philip Hofmann's, are
    named after the network's design, not the pictures it was trained on (Nomos, for two of them):
    - **`plksr`** (4xNomosWebPhoto_RealPLKSR, CC-BY-4.0): the most detail, and the most invented.
    - **`nerve`** (4x_NERVE_OTF_gan, Apache-2.0): about a quarter of the work, as clean along edges, with fewer cracks on cobbles;
      grilles and gratings come out as slanted scratches.
    - **`span`** (4xNomosUni_span_multijpg, CC-BY-4.0): about a tenth, clean but softer, little detail added. Its file holds each
      convolution twice: `eval_conv`, the one meant for running it, is out of date and gives noise; the branches it is trained with, joined, are right.
    - **Not used:** 4xNomos2_hq_mosr is little faster than `plksr` and, trained on clean pictures, sharpens the maps' JPEG blocks
      and speckles them; 2xNomosUni_compact_multijpg is hardly faster than `span`, softer, and only 2×.
  - **How they are run:** nearly all the work
    is convolutions, and both engines take the same two exact shortcuts: Winograd's F(4×4, 3×3) for the 3×3 ones, a
    quarter of the multiplications, and the Fourier transform for the 17×17 ones, about an eightieth. On the GPU the
    multiplications are then the smaller part and the order in memory decides: what neighbouring threads read has to
    lie together. Half precision is enough there (Winograd's points in full precision gain nothing). The CPU's result is
    that of Apple's engines to within 2 of 255 (NERVE's but for a tile's outermost pixels, which its margin covers), the GPU's in half
    precision a few off at most. In full precision (`--neural-upscaler-precision full`, `layers.metal`'s `real`) it is the CPU's to within 1, for about three times
    the time. Check: `cargo test the_gpu_makes_what_the_cpu_does -- --nocapture`, needs the models' files.
  - **MetalFX first, then the model** (`finer.rs`): nothing waits for it. What is drawn shows MetalFX's upscale and asks for
    the model's; once that is there the shaders mix it in over two seconds, and it replaces MetalFX's. One kept from an
    earlier game only has to be read: a map while its location loads, the others faded in quickly. The model gives colours
    only, so shapes and outlines stay MetalFX's; a map's depths are cut again along its picture (below).
    - **The first pass's settings don't matter to it** (`upscale_model::draws`): the model gets the original's pixels, and a kind it
      makes is drawn by the port's own way (the plane, the window's pictures) even where the setting for that is off or `--filter` isn't MetalFX.
      Those settings then only choose the colours shown until the model's are there: crisp blocks, or smooth for a map with
      `--filter smooth`. Shapes, and the depths' first cut, are MetalFX's even then.
    - **Maps**, and **their animated scenery** (`finer_frames.rs`), each frame on the map's own tiles. An object's frames
      change over together, once all are there and the map under them is finer: one by one, the animation would flicker between
      the two looks. A map shows what is there of it while it grows (`partly.rs`): where all tiles that overlap at a spot are done, that part
      fades in, so there is never a join between tiles, only a soft edge to MetalFX's picture.
      - **Its depths come with it:** the queue cuts a tile's depths along the model's colours before that part shows, in the time the game leaves
        the GPU (`headroom.rs`), and half way through the fade they take the place of those cut along MetalFX's. The cut looks 16
        pixels around, so a square of 16 is ready once its neighbours' colours are there, and what is cut in parts is what is cut whole
        (`cargo test depths_cut_in_parts_are_those_cut_whole`). Squares with no depth edge in reach need no second cut. For this the
        first pass makes the map 4× too, whatever the window's size, where the model's picture is to follow. A picture kept from an earlier game has its depths cut along it as the location loads.
    - **Objects' and units' textures**: those without alpha, up to 256 pixels a side, drawn solid, once they no longer change.
    - **Items' icons, portraits and the interface's sprites**, where the window draws them enlarged.
  - **What it made is kept** in the player's `Saves/Cache/`, also by a run in the window with other saves (`--saves`); one in the
    background keeps its own (`upscaler_cache_folder` in main.rs). There is a folder for each kind and a file a picture, named by its name, size and a key
    of its colours and `MADE`, then the model and the precision (`cache.rs`, `settings::upscaler`), so that the models' pictures lie side by side and
    whether one is made can be told from the file names alone. Raise `MADE` when the engines change the picture. Packed without loss to about
    half of 3 bytes a pixel, a file is read far faster than its picture is made, and a damaged one is made again. Only
    the launcher's Delete cache removes files.
  - **In the background** (`queue.rs`): the pictures are made while the game runs, at 120, 60 or 30 frames a second, in what
    each frame leaves free (`headroom.rs`; `--log-neural-upscaler` tells its state each second). The GPU's work is cut into steps
    of a few tenths of a millisecond, a few of them a frame. A small picture takes a smaller tile. `--save-screens`
    takes the time the queue would get: to see a fade, save few pictures.
    - **How much of the GPU is free can't be read off.** Metal's start and end times count a command buffer's waits, so the
      game looks busy for longer than its frame lasts. What tells is when the window's picture is finished
      after the refresh (`done`): with too much extra work it falls whole frames behind while the game thread still
      keeps its rate. Finishing in the second half of the frame is no sign of that: with little to do the GPU slows its clock until its
      frames take that long, so giving less for it leaves the model nothing at a steady 120 frames a second. Its share shrinks only
      where frames come close to the next refresh or miss it, and has a floor while the game holds its rate.
    - **Measure it alone:** another game on the same GPU (another agent's hidden run) makes both miss frames.
    - **The CPU is no help beside the GPU** on Apple's chips, so it isn't used: it takes over ten times as long for a tile. Given the
      small pictures at the far end of the order, on a quarter of the cores, it added about a twentieth to what the GPU made.
    - **A picture that nearly fills the GPU** (3200×2400 at 120 frames a second) leaves the queue little more than that floor: there a
      map takes minutes, or waits for a menu or a lower rate.
    - **Memory:** a location's animated scenery stays on the GPU at 4×, 64 bytes for each of the original's pixels: hundreds
      of megabytes in `01_port`.
  - **The order** is decided in one place (`queue.rs`, `Need`), tile by tile as the camera moves. Needed now: the map's tiles in view,
    the textures of the characters and objects that are there, the map's animations in view, the heroes' portraits and any other on the screen,
    the interface, the icons of what the party has. The models come before the animations because they are few: a location's take
    seconds, the frames of its animations minutes with `plksr` while playing. One animation is finished before the next is begun, the nearest to
    the middle of the view first, as none shows before its last frame is made. Each object is one animation: its sprite set holds a
    single sequence, a loop or a door, lever or hatch that moves once (.ba, .aba). Then what is needed soon: the other portraits and the rest of the interface (few and
    small, and any may be opened next), what is seen on entering the locations next door, the rest of the map, the location's battles
    still to come with their fighters, its other animations, the other items' icons, and the locations further on.
    - **Only what comes soon is made** (`soon.rs`), then the GPU rests: the rest of this chapter's locations and the next chapter's way in and main
      map. So the port brings the sewers and the museum, the museum the city, the city the laboratory. In the main menu it is the location
      last played (`Saves/Cache/Location.txt`), else the port. The launcher can still make everything.
    - **With `--neural-upscaler-frame-rate 60` or `30`** everything else follows (`Need::Rest`), and the game keeps to that rate until all of it
      is made (`soon::frame_rate`, used by vsync.rs and clock.rs), then returns to its own once. Capping it only while something soon needed
      is missing would change the rate many times in a playthrough. At 60 the model gets most of each frame. A cache that is complete
      by the list at the start never caps it, and nothing is read ahead then.
    - **What comes soon is read from the game's scripts** (`routes.rs`; `Datamine.md`, "How the game's content is stored"), so the
      nearest door and the nearest battle not fought yet come first. During a battle it is the plan of the location around it. The doors
      from the museum's middle level to the city and to its balcony arrive at different places: the nearer one's is made first.
    - Check: `--neural-upscaler-cache plan` prints the plan of every location; `--log-neural-upscaler` has "the plan at",
      "begins <kind> <name>, <need>" and "all that comes soon is made".
  - **What is needed now interrupts the rest:** the tile being made is given back within a step of the GPU, as
    a whole one can take seconds while the game is played. A picture's finished tiles are kept and it goes on from there later, with the same result to the bit.
    From the start of a loading screen nothing of other locations is worked at until the new one is shown. Check: walk into a battle with
    an empty cache (`Battle.txt`, `--log-neural-upscaler`): the lines "a loading screen: N pictures wait" and "a tile given back", then the
    battle's map.
  - **Before a location is shown** (`ahead.rs`): its loading screen stays up to `--neural-upscaler-loading-wait` seconds for what is
    seen at once: the map and its animations in view, the panel with the party's portraits, the models. Not for the map out of view, nor
    for what the player has to open first (the inventory's icons). The game loads the location's background once more
    as the screen goes; that is no new location, or all asked for meanwhile would count as an earlier one's. There is no game to leave anything to then, so the model gets the whole
    GPU. With `--no-neural-upscaler-while-playing` a picture is begun only then, before the main menu, during videos and in the run below.
  - **From the launch on** (`from_launch.rs`): the main menu's background, logo and letters first, for which the menu waits as a loading screen would, then what
    comes soon. The menu's background is `menu.msh`'s four textures, quarters of
    one 512×256 painting stretched to 4:3, multiplied onto grey; made apart they show the joins, so each is made as a
    part of the whole. (Single bright pixels on the joins are gaps in the mesh, there without the model too.) The logo
    (`gorky.3df`) and the letters are no model's textures: `3d_menu_1` and their glow `3d_menug_1`, each with a second file for the
    language (`_2_pl`, `_7_sp`), which in English only the plain ones have (`3d_menu_1_1`). They are added to what is under them, and
    a model turns black into noise of a few 255ths, which would show as a box: a texture's black stays black where no colour is
    within 2 texels (`Tiles::keep_black`).
  - **A location's pictures without loading it** (`location_files.rs`): read from the game's files on a thread of low priority, one location at a time and
    only while something is missing, so the game never needs a second copy of itself. They must be the game's to the last bit, or their key is
    another. The map is `background\<name>.jpg` or `.bkg` in the location's `sprite.dat`; `jpeg.rs` decodes as the game's libjpeg 6b does with its defaults
    (the slow integer DCT, the triangle filter for halved chroma). A piece of animated scenery is a `.ba` or `.aba` in its `other.dat`, which
    names the sprite set; its place is `pos_x`, `pos_y` in `variables\<its name>.var` of common's `other.dat`. Three are special: the city's
    `04c_ten_door` is at -44 there and at 0 in the game, the laboratory's `36` is deleted by its `.lev` as it starts, and the lift of
    `04_city_elevator`, the only scenery the game moves about the map, is taken where its scriptlet leaves it (`ABA_POS`): it comes down the shaft once, as the party first arrives,
    and finer pictures are asked for only of what stands still. All others, of both releases (English and Polish), are the
    same as from the locations loaded in the game.
  - **Whether the order was right** is told by `Saves/Logs/UpscalerCache.txt` (`history.rs`), which the player's own runs from a
    checkout or worktree write, and any other with `--log-upscaler-cache`. A line with columns parted by tabs for each picture kept (made ahead, or only
    when needed) and for each that was on the screen without its finer one: as what it was planned, how far it had come by then, what it
    was given back for, how long it was missing, and the frame rate, the GPU's time and what held it back, which tell a wrong order from a slow computer.
    What is found in the cache isn't written, so it stops growing once all is kept. A picture in one location is planned anew as the camera
    moves, so "planned as" a map's own animations means that they came into view later. An animation has one line, not one a frame: it is
    missing until all of it is there ("an animation, N frames left").
  - **During a video** the GPU is free but for a few pictures a second, so the model takes most of it, in steps of 3 ms at most. Check:
    `--log-video-waits` counts the same pictures and waits as without the model.
  - **The list of all pictures** (`Data/upscaler_assets.txt`, `settings::upscaler::listed`) comes with the port, as the game's files don't change: names with a hash
    of the colours, sizes and tiles, nothing of the pictures. It tells what there is to make and how much, never when or where: the game goes by
    where the party is, and "Upscale everything now" in the launcher goes through it from start to end. A picture's key is of the colours the
    renderer uses, so a line may hold for some values of the settings that change those only (`COLOURS`), or for one release: the menu's letters
    and one interface picture differ by language. Of the languages other than English and Polish these few aren't counted; they are made once they are drawn. Not in it either: what the
    game never loads with a location, such as textures of models that only a script brings in and that no `.msh` names.
    - **Written and checked by** `Tools/Analysis/Scripts/UpscalerAssets.py`, from the built game's `--neural-upscaler-cache list`. Run it when what is upscaled, its
      colours, the tiles or the names in the cache change: a picture the list has under an old name would count as missing for good.
    - **`--neural-upscaler-cache fill`** (`every_picture.rs`), the launcher's hidden run, makes what is missing. It ends before the game's code starts.
    - **What the port draws anew isn't made** while the setting for that is on (`settings::upscaler::REMADE`): the heroes' smaller
      portraits and the items' small icons, drawn from the large ones ("The portraits drawn again" and "The items' icons" in `Runtime/Interface.md`), the enemies' 92×85 pictures,
      which only the battle summary shows, the status icons and the dialog for giving a stack. The list has them all, each with its setting,
      so it holds whichever are on, and the launcher, the menu's label and the game leave out the same ones. Where the game's own shows after
      all (an enemy without a new picture, a small portrait in a small window), it is made once it is drawn. The item list's panel and the
      heroes' greyed portraits are never made from the game's own and aren't listed.
    - **What repeats is made once** (`--no-neural-upscaler-reuse`: each on its own), without changing a pixel. A frame of the animated scenery takes the
      map's own tiles, and in many of them it changes nothing, or the same as another frame (the sewers most of all). A tile's key is of the
      map, its place and the pixels changed in what the network is given of it (`Tiles::keys`); its result is held in memory while another
      picture waits for the same, never on disk, as a finished picture has its tiles blended. So a repeat is made again where the first was done before
      the other was asked for. `05__lab_lamare` and `05__lab_thelastbattle` have the same map: the kept one is copied under the other's name. No other
      two maps are alike, and no battle's is a part of its location's. The list says how many of a picture's tiles repeat, for the time left. Check:
      `--log-neural-upscaler` ("a tile made before", "is the same as"), and the files of a `fill` with and without must be equal.
  - **General libraries don't do this:** Burn computes the convolutions plainly and took four times as long as our GPU
    engine, and Core ML is only about a quarter faster than it.
  - **A tile's size and place change `plksr`'s result** a little, as its group normalization works on the whole tile: a part made
    again must use the map's own tiles. The other two see no further than about 32 pixels.
  - **Apple's low-latency scaler** (VideoToolbox, macOS 26) is softer than MetalFX, with stair-steps and halos.
- **Kept the game's blits:** F1's original look and the Software Renderer (the original's way, on the CPU),
  `--no-skip-empty-locks`, the zoom with `--no-sharp-zoom`, the camera's row spans (`+0x40`, set by nothing seen), and
  the sharp and smooth filters. `--no-upscale-whole-map` keeps them everywhere. The last two only without the neural
  upscaler's backgrounds, which need the plane.
- **Pictures:** the same as the blits' but for MetalFX's output depending a little on the whole picture (the whole map
  instead of the view, each sprite frame on its own; no pixel more than about 130 off in a channel at 3×); characters
  are cut by scenery along its upscaled edges. Checking:
  `--level 01_port --skip-dialogues --save-screens DIR --screens-from 900 --screens-every 300 --quit-after-frames 1500 --metal-scale 3`
  against the same with `--no-upscale-whole-map`, `CompareBmp.py`; `--log-bridge` prints the map's upscale
  (`background map`) and shows only the interface's Lock in a battle without sprites.
- **Limits:** a big map's upscale is held whole (`04_city` at 3×: about 180 MB, its fine depths 90 MB more). A sprite's frame is upscaled on its own, so where its opaque edge meets the scenery
  the two are blended along the frame's upscaled outline rather than upscaled together (the port's water: no seam seen
  at 3×).

## Textures through MetalFX
- **Measured:** characters' skins land near one texel per screen pixel at 3.5×; the logo, fonts, flare glow and some
  objects are stretched far more. Study: `StudyTextures.sh`.
- **Upscaled only once stable** for a couple of flips; textures rewritten every frame (the shadow) never are. Mipmaps
  are generated because the game has none and shrunk textures shimmer.
- **MetalFX outputs no alpha** (alpha 1) and keeps pure black black, so blend-based transparency survives, but alpha
  textures take alpha from the original texture. Repro: `BattleTurnText.txt`; `CompareTextures.sh`.

## Textures changed by the port
- **McFadden's shirt** (`textures/shirt.rs`): her skin (`mac_fadden.3df`, 256×256) has anatomy painted on the shirt's
  bust, two dark rings about 8 texels wide with a bright point. At 640×480 they are a pixel or two; at the window's size
  they are plain to see. At the texture's upload each is filled in from the cloth around it and the light patch it sits
  in is softened, ending before the zip's stitching. MetalFX then upscales the result. The texture is known by a hash of
  that part's 565 texels, so another release's different texture would be left alone. The original look has a renderer of
  its own and keeps the game's texture. Check: `--log-bridge` prints "her shirt smoothed", and `--dump-textures` shows it.

## Full colour
- **Original:** every picture ends up in RGB 565, which shows as bands in dark gradients. The sources differ: the 59
  JPEG backgrounds (the battles and some rooms, such as the port's radiator room) have 8 bits a channel, decoded by
  libjpeg 6b into 24-bit rows and narrowed by a generated converter (3 bytes, red first, to 565); the textures are
  `.3df` with 8-bit palettes, narrowed by palette converters (4-byte entries, red in the low byte). Both converters keep
  the high bits (truncate), so the 565 picture is on average half a step darker than its source. The 8 walk maps
  (`.bkg`) and the sprites (`.spr`, animated scenery) are stored in 565: their low bits do not exist.
- **Port** (`full_colour.rs`, on the Direct3D path only): the converter dispatch hands each such row's 8-bit colours,
  read from the converter's own channel masks, to the runtime, kept by the row's guest address (at most 24 M pixels, the
  oldest dropped). The map's colours (below) and the texture uploads take a pixel's 8-bit colour only while memory still
  holds exactly the 565 value it narrows to, so a picture rewritten or memory reused shows at worst a colour that
  narrows the same. Measured: every pixel of a JPEG map and of every texture uploaded (`--log-bridge`).
- **JPEG blocks** (`deblock.rs`, `deblock-scenery`): of the sprite packs' 71 JPEGs (`JpegBackgrounds.py`, checked in
  `RunReports.sh`), 47 backgrounds are 4:2:0 at about IJG quality 90 (luma DC step 3, first AC steps 2), 12 backgrounds
  sampled 1×1 at nearly lossless steps, and 12 small 112-wide pictures at coarse ones (DC 12); all baseline. At quality
  90 the blocks are faint in the 640 picture (luma steps across 8-pixel block edges about 15 % larger than inside), but
  MetalFX's sharpening makes the grid and the flat patches show in dark, flat areas (the radiator room's window glass).
  The hook on `jpeg_start_decompress` reads the picture's own tables from libjpeg's decompressor (its 6b layout with
  single-byte booleans: `num_components` +0x24, `quant_tbl_ptrs` +0x90, natural order, `comp_info` +0xc4, 0x54 a
  component); the next 8-bit row's destination is the picture's start. A JPEG map with every pixel in 8 bits is then
  deblocked once on the CPU (4 bands of rows on threads; 640×480 about 36 ms, 1360×1280 about 70): smoothed in YCbCr
  where it is smooth (5×5, neighbours unlike the pixel left out), then each whole 8×8 block's DCT coefficients clamped
  to within half a quantizer step of the decoded ones, chroma on its own 8×8 samples. What the file says stays; only
  what its rounding left open is filled in. Tables of all 1s are skipped. The result is the map's colours (below).
- **Pixels known only in 565** (the 8 walk maps, all at least 1280 wide; any JPEG pixel not seen in 8 bits) are smoothed
  on the CPU (`deband.rs`, 4 bands of rows on threads): each takes the mean of the samples on rings of 2 to 32 pixels
  round it that lie within one 565 step in every channel, clamped to the colours its own 565 value stands for. Steps
  become ramps, edges and detail stay, and the map never leaves what its 16 bits say. On the CPU rather than the GPU so
  that every user takes the same values: `04_city` about 155 ms once, against about 20 on the GPU.
- **The map's colours** (background_plane.rs, `MapColours`): the JPEG's or smoothed colours with the 565 picture they
  stand for, made once per map (its key). The plane uploads them; the zoom's stretch, where the plane isn't used, takes
  them for each zoom buffer pixel that still equals the map's 565 pixel at its place (the buffer's rows are the map's
  moved by the camera's position, as `camera_blit` copied them). An animated scenery frame (water, 565) takes them where
  its pixel is still the map's under it, so it meets the map without a seam; its own pixels are smoothed like the map's,
  with the map's colours where it is transparent; once per frame picture and place. Checked on `01_port`'s water at 8×
  brightness.
- **Transitions** (`screen_copies.rs`, `renderer/screen_copies.rs`): the game copies the finished screen into a 16-bit
  640×480 buffer of four pictures and draws from it the squeeze into a battle (`change_location`: each row of picture 0
  stretched, its halves moving apart over the spinner) and the fades (`fade_draw`: two neighbouring pictures mixed; 1 is
  picture 0 in grey, 2 the next location, so a cross-fade goes through grey). The game over's fade
  (`fade_out_location`) copies with a twin of that function, whose picture 1 has the brightness in the red channel
  alone (`red_row`). Both take the brightness as 151 red, 76 green and 28 blue of 256: red and green are swapped from
  the usual weights, so red things come out bright. The port keeps the frame as the window shows
  it at each copy, 8 bits a channel at the twin's size, and draws the same frames from that: the squeeze's rows and gaps
  are noted from the game's own row copies, the fade's share from its call. The game still writes its 16-bit frames, so
  memory holds the same picture and the twin is not read back; read back, the spinner counted as the interface's and was
  painted with the sharp filter. Check: `ReproBattle.sh --background --deterministic --metal-scale 2 --widescreen-width 854
  --no-wide-menu --save-screens DIR --screens-from 264 --screens-every 1 --quit-after-frames 300` (the squeeze, up to
  frame 291) with and without `--no-full-colour`; the fade: `Runtime/Interface.md`, "The fade after a battle".
- **The game over's picture** is the game's own copy of the back buffer after the fade, so 640×480 in 32 reds, and of
  the frame before the last. The port draws the fade's last frame again in its place (`draw_still`), also when a key
  cut the fade short, and paints only what the game draws after it (the pointer). Check: `ReproBattle.sh --background
  --deterministic --game-over 700 --widescreen-width 854 --no-wide-menu --metal-scale 2 --quit-after-frames 960
  --save-screens DIR --screens-from 878 --screens-every 1`: from frame 882 green and blue fall evenly to 0 at 941, the
  picture stays the same from there on under the texts, and with `--no-full-colour` they fall the same way.
- **Limits:** the Software Renderer, F1's original look and the other filters keep 16 bits (the transitions are in full
  colour with every filter). Check: `--save-screens` with
  and without `--no-full-colour`, the darkest areas brightened.

## Picture edges
- **Edge slivers:** Direct3D 6 covers an edge pixel whole or not at all, by its centre; finer sampling sees the
  uncovered part. The main menu's meshes end at 0.64/639.36 and 0.48/479.52 (a light line along the edges) and the
  location fade misses the top row and left column. Vertices within a pixel of the picture's edge are therefore snapped
  just past it, inside interpolated from the triangle's plane.
- **Columns past a 640 frame** in a wide surface are ignored: the game writes into columns 640–643 itself (the flare),
  which lit the last column. Repro: `ReproWidescreen.sh` with `WideEscapeMenu.txt`.
- **The main menu's black frame** (four lines the game draws each frame) is not drawn with Metal, whose frame is drawn
  whole each time. The Software Renderer (and so the original's look) draws it as the game does: its mesh leaves the
  bottom and right lines uncovered, and without the frame nothing cleared them, so the flare cursor's pixels stayed
  there. A location's dark bottom row is the panel's own edge.
- Studies: `MenuEdge.txt`, `EdgeProfile.py`.

## Locks that skip the read-back
- **Measured** (`StudyLockReads.sh`: fill memory with two colours, compare): at every Z-buffer Lock the game writes all
  depths; colour Locks only write, except the carried item's soft shadow (`sprite_shadow_draw` `f_0041bdb0`, seen in the
  battle item list run), which darkens the pixels under the item to ½, ⅝ or ¾ per channel by reading them.
- **So** Z-buffer Locks don't read back, and the interface's are neither read nor painted (the window draws the
  interface: "The interface drawn on the GPU" in `Runtime/Interface.md`). Nor does the location's background pass, which writes the whole picture, read back a twin the
  interface pass left behind memory, also when the GPU drew into it after that pass (the toast, quick_save.rs; texts
  during a dialogue): read back, the twin counted as the interface's, so the background was painted with the sharp
  filter instead of MetalFX while the toast showed, each frame waiting for the GPU (with `--filter sharp` the pictures
  differ only by the read-back's 16-bit rounding). A Z-buffer Lock doesn't even read memory: its Unlock paints every
  depth. The game doesn't write the Z-buffer between that Unlock and the shadow pass (`shadow_texture_upload`
  `f_0040d150`), so the pass takes the depths the Unlock painted without reading them again (pictures the same as
  reading them, battle and walk).
- **A GPU draw inside a colour Lock is painted over:** the Unlock paints every pixel memory changed since the Lock, and
  memory there came from the twin read back with the last frame's draw, then the game drew its screen over it. The game
  makes no such draw, but the inventory screen calls `tooltip_draw` with the render target locked, so the port's toast
  drawn from there with Direct3D showed only for the two frames after a switch of the looks. It waits for the Unlock
  instead (hooked `unlock_render_target`, quick_save.rs). Check: the `direct3d` group's look switch in the inventory.
- **Skipped Locks** (`empty_locks.rs`): the main menu's Lock when no visible item draws anything, the console's when it
  is closed, and the 1-pixel black border (original bug). A skipped Lock returns failure and the game skips that
  drawing, so the main menu frame is pure GPU work. Repro: `CompareMenuLocks.sh`.

## The game's other per-frame work on this path
- **Shadow fill skipped:** with shadow maps nothing reads the game's CPU shadow buffer, so filling it is skipped; its
  settings are still made.
- Profiling: `ProfileRender.sh`, `ProfileBridge.sh`, `ProfileMenu.sh`.

## Software Renderer: the wrong span patch
- **Original-game bug 2** (`Todo.md`): in the span drawer (`f_0043ca40`), the multi-level-texture branch for lit,
  textured, translucent triangles with depth test and write both off calls the wrong patcher (`f_0043d880` instead of
  `f_0043d8d0`) on the shared span routine. On Windows this corrupts that code for good; here the copied-code check
  would stop the program. `span_patch.rs` redirects only that call.
- **Never seen reached**, in any test run; which draws trigger it is unknown. Check: `TestCopiedCode.sh`.

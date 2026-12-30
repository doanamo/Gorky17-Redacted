# Models

## Smooth models
Characters' models drawn as curved surfaces (`render/models/mod.rs`, `loop_subdivision.rs`; Metal only). Costs:
Performance.md; open work: Todo.md.

### The models' shapes
- **Characters:** one body mesh (≈176–640 faces) plus 1–7 small parts (12–54 faces); other objects are small and boxy.
- **Clean meshes:** each edge has one or two faces, no degenerate faces, one consistent winding. Several vertices on one
  position are texture seams, so neighbours must be found by position, not vertex.
- **Posed by a skeleton, on the CPU:** the game writes each pose into a part's positions before drawing it, so positions
  and normals change with nearly every frame. The points as modelled, their bones and the faces never do ("The game's
  skeleton"), but for those the port moves ("Which parts are smoothed").
- **No facet/crease gap:** bends spread evenly from 0° to over 100° (median ≈30°); an angle alone can't tell a modelled
  crease from a coarse curve. Check: `Source/Verify/Measure/StudyMeshes.sh`.

### The game's skeleton
- **A part's points** are kept as modelled (`ModelPart::rest`), each with the bones that move it, how far each does
  (`BoneWeight::share`) and the share of its place that none moves (`WeightRange::own_share`). A person has about thirty bones;
  a point has one to six, 1.5 to 3 on average on a body; a cap or a helmet hangs on one.
- **A pose** is a 3 × 3 matrix and a shift for each bone (`PoseBone`). `mesh_part_pose` (`f_004c6750`) makes each point the
  sum of its bones' places for it times their shares, plus its own share of its place as modelled, then the part's box,
  face planes and normals. `object_draw` has every part posed right before it is drawn.
- **Between ticks** `animation_blend` (`f_0044fdc0`) blends two poses number by number, the matrices too (`pose_blend`,
  `f_0044fd30`): from keyframe to keyframe, or from the pose at a change of animation into the new one. A bone's matrix is
  then no pure turn, so a skeleton of turns (quaternions) would not give the game's points.
- **No pose:** the barrel's model has no animation; its points are drawn as modelled.
- **Smoothing and posing can change places,** as both are fixed weighted sums of the points (Loop's sums with the size
  correction are, once the layout is made). A model can so be smoothed once and then only be posed, with today's surface
  in every pose. Two ways, both within 0.0002 game pixels of the points drawn, which is rounding:
  - **By the bones:** an entry of four numbers for each final point and each bone that reaches it. The size correction
    spreads a point's reach over its neighbours' neighbours, so that a final point takes from up to 24 bones, 9 on average.
    Leaving out the weakest shows soon: without those that reach a point by less than 0.001, one point in a hundred is
    0.02 pixels off, with the four strongest alone 0.4 and the worst 6.
  - **By the control points,** the way taken ("Smoothed on the GPU"): the posed points, moved out by the size correction,
    are still worked out each frame; a final point is a sum of up to 16 of them, 8 on average, one weight each. It takes
    a third of the memory, and serves parts without a pose alike.
  - **The usual skinning** (one smoothed place as modelled, its bones' shares blended) is another surface: one point in a
    hundred is 0.8 pixels off, the worst 9.
- **Check:** `--study-skeleton` compares all of these in a run and changes nothing drawn, e.g.
  `Source/Verify/Repro/ReplayBattle.sh latest --deterministic --study-skeleton`; its last lines count.

### Which parts are smoothed
- **Only the game's object-part draw:** the mesh routines also draw enemy attack effects and facing arrows; those must
  stay untouched, so the caller is checked (`Source/Verify/Measure/SurveySmoothCallers.sh` counts per call site).
- **Whose body:** the character is `character_draw_model`'s own (its this, still in edi when it calls `object_draw` for
  the body), not the location's current object (0x592868). The location sets that only in its main pass; a dead enemy is
  drawn only in the late pass (class entry +0x54, `character_status_draw` → `character_draw_fading`) while its fade-out
  counter +0x311c falls from 255, with blend mode 2 and alpha +0x311c / 255, and there 0x592868 still names the main
  pass's last object (an item on the ground in the first battle). Repro: `ReproDeath.sh`, then `--wireframe-characters`
  (a smoothed part draws as lines).
- **Bodies, and items by name:** weapons in hands (mostly right angles, they would inflate) and items on the ground are
  left alone, but for the items whose model is a named one (below): the oxygen cylinders (`tlen` in `01_port`) and the
  barrel under the yellow card in `03_museum_forgotten` (`03mf_beczka`, the battles' barrel model). A model's name is
  looked up once per location, as another model can lie at its address in the next.
- **By class:** only heroes and fighters (`.hro`, `.ftr`); the shared character draw also draws scenery.
  (`CharacterClasses.py`).
- **Named actors:** actors (`.act`, animated scenery) include people, creatures, corpses and the pontoon, which are
  smoothed by name; props (pipes, logs, machines, barriers, bathtubs) are not. `ListActors.py` lists all 44 actors.
  Unverified in a run: thieves, hounds, museum soldiers, Spetsnaz, corpses.
- **Named models:** the barrel (sides curve, rims stay creases; the Trabant battle, `--level 01__port_trabant`, at the
  right), the sphinx (large flat plates at 90–150° that swell, so a lower sharp angle and less size correction), the
  pontoon (open shells with coarse rings and outline, sides up to 15 units long: its collars' and floor's corners,
  turning 81° and more, stay put, its rings, up to 72°, round off; and half a round of size correction, as a surface
  passing through its corners bowed out past its ends and long sides, none shrank it inside them), the Hornet (its sting
  and feet, spikes whose edges run 9–13° from their middle, the next sharpest point 48°, were rounded off to blunt
  noses, so their points stay put) and the oxygen cylinders (`butlatlen`: two six-sided bottles, their sides, 60° apart,
  round off, while level edges, the same height at both ends, stay sharp from 30°: the shoulders' 45° and necks' 67° are
  less than or near the sides' angle, so no angle alone tells them apart, and rounded with the size correction they
  swelled into domes, with less of it the bottles thinned out). The same rule at 25° for every model changes 29 of the
  37 kinds of enemy, some tips to thin needles, so it is set per model. Check: `--level 01_port`, the pontoon at
  frame 600, the Hornet's picture by `EnemyPictures.sh 01__port_park`, the cylinders from a save in `01_port` before
  they are taken (left of the wall, by the fallen tree), and the museum's barrel by
  `--level 03_museum_forgotten --repair-items "900;enable 03mf_beczka"` with the camera scrolled to the upper right,
  against `--no-smooth-models`.
- **The Judge's spikes** (`@#judge2`; on his back, shoulder and arm, edges 6–22° from their middle, and on the mace,
  19–26°; the next points are at 30° and more) are mostly slim three-sided pyramids, several of them closed shells of
  their own. With only the point kept, Loop's edge rule pulls the sides together under it and they are needles, so they
  also keep their width: the edges at the point are cut in their true middle in every step, and a spike that is its own
  shell keeps all its points, as the size correction would swell it. A spike is told by all the points on its spot: a
  texture seam splits a spot into several, and one of them alone can look like a spike's (at his head and his waist). Not for the Hornet: its feet end blunt that way.
  Check: `EnemyPictures.sh 01__port_store`, against the same with `--no-smooth-models`.
- **Pieces within a model:** Garcia's feet stand in cement blocks and his arm carries a gun, all in one mesh with his
  body (the blocks even in one shell with his legs), so a setting for the whole model would sharpen the body too. A pose
  moves every position, so these faces are told by their part of the texture. Their edges bend 47° and more, the folds
  within a side at most 18°, so edges are sharp from 40° there.
  - **Cement blocks:** every point stays put, as a side's texture seam is two borders lying on each other, which would
    part if only one of them moved.
  - **The gun's body, its ammunition belt and its handle:** soft edges, by being sharp in the first step and smooth in
    the second, with their seams' points joined. The belt's box lies half inside the body's: rounded off whole, it swells
    and shows through the body. With the full size correction the sides bulge, with none the body shrinks into the belt,
    so they get half.
  - **The barrel:** a five-sided tube (72° apart) with a flat end (95°): sharp from 80°, and its seam's points joined,
    or the seam's side stays an edge.
  - **Check:** `EnemyPictures.sh 01__port_park`, against the same with `--no-smooth-models`.
- **The Medusa's upper arms** (the long pair over her shoulders) are angular limbs with one ring of points at each joint,
  so smoothed as the rest each bends into one curve, like a hose, and loses its elbows. They are soft-edged pieces, as
  Garcia's gun, told by their part of the texture. Sharp from 5°, as with 25° and more a side shows through at the elbow.
  Check: `EnemyPictures.sh "03__museum_medusa'sdeath"`, against the same with `--no-smooth-models`.
- **Points moved for the smoothing** (`models/reshape.rs`): Joan McFadden's bust (`mac_fadden`, the body part `cialo`) is
  eight points up to 1.2 units in front of the flat of her chest: a low angular shape in the game's model, two domes once
  the surface is rounded through them. No sharp-edge or size setting helps, as they are part of the body's one shell, so
  the points themselves are moved back, to about a third of that height. They are moved in the loaded model, as modelled:
  the game makes pose, normals, box and shadow from those points, so light and shadow fit the shape drawn. Written only
  where a point lies as modelled or as moved, and put back whenever models are not smoothed (the original's look draws
  both in one frame during the fade). What is painted there on her shirt is smoothed apart from
  this (`Direct3D.md`, "Textures changed by the port"). Check: the sewers with
  `--level 02_serwers --repair-items "300;enable MacFadden;join MacFadden"`, a click on her and one to walk her sideways,
  against the same with `--no-smooth-models`.
- **Texture slips on the barrel:** the curved surface keeps each original face's own texture coordinates, so where
  neighbouring faces disagree on a shared corner the texture jumps along the old edge. The barrel's (`beczka`, 28
  faces) do by up to 0.013 (also between a side's two triangles), its real seams (its sides in two strips of the
  texture, the lids) by 0.1 and more: on facets the jumps read as edges, on the curved sides as broken bands. So its
  corners within 0.02 are averaged first (`weld_uv`). The strips' seams lie on opposite side edges and their art doesn't
  meet, so the label (sides and lids alike) is turned by whole sides until both lie on the outline as the camera sees
  the barrel (`label_turn`: the drawn sides are the half toward the camera), chosen at its first drawing in each
  placement so it never moves. Characters' differences run evenly from 0.005 to 0.1, with no gap to tell a slip from a
  seam, so they are left as drawn. Check: `--log-meshes` prints each corner's coordinates.

### Effect passes over a model
- **Frozen and electrified** are drawn by `character_draw` (`f_0042a2e0`) as a second pass over each mesh part: it sets
  a callback (0x64ea14) that the part draw (`f_0044e3e0`) runs instead of its plain draw, once the part's vertices and
  indices are built. The callback draws the triangles, then again with the effect's texture (`f_0040aa30`).
- **Frozen:** an ice level (+0x3268, 0-4) eases toward +0x3264 (capped at 4; `fighter_start_state` sets 100) one step
  every other tick; level L uses `(5 - L).3df`. **Electrified** (state 2 in +0x3120, started by a queued action) uses
  `current.3df`, its coordinates tiled by 0x5928fc and offset by the frame count (u by t, v by cos 2t), so the pattern
  moves.
- **The second pass:** on Direct3D additive (blend mode 1), depth as for the body, stage 0 reading the vertices' second
  coordinate set (TEXCOORDINDEX 1) with wrapping, set back after; in the Software Renderer at 0.6 alpha (blend mode 2)
  without depth writes. A model vertex is 40 bytes: position, rhw, diffuse, specular, then two coordinate pairs; the
  second is the model's second set times (0x51c9bc, 0x51c9c0) plus (0x54b194, 0x54b198), where the electrified tiling
  and scroll go.
- **On Metal:** stage 0's coordinate set (TEXCOORDINDEX) picks which pair of a vertex is read (`ddraw.rs`), and its
  addressing is kept as render states 44 and 45, which are the same setting in Direct3D 6 (the game sets both ways). The
  smooth models curve a draw straight after a refined part with the same indices and screen positions (the pass) the
  same way, its coordinates from the new set; else the coarse pass fails the depth test under the curved body. With
  `--smooth-method loop` the faces the game culled still take the first set. Repros: `ReproFreeze.sh`, `ReproShock.sh`
  (the stun gun).
- **No part in the outlines** (`Light::over_body`; `Light.md`, "Light from the scenery"): the pass has the body's shape,
  which is there already. Drawn into them as `NOBODY` for the smooth edges, it hid the body's number at the same depths,
  so the body's inside counted as outside it and the rim light covered whole limbs. Check: `ReproShock.sh` and
  `ReproFreeze.sh` with `--no-rim-light` differ from the picture with it only along the figure's edge.
- **Electrified fade-out** (`shock_fade.rs`): a stun gun's hit (`f_00491920`, weapons 0x34, 0x37, 0x5c) queues on the
  target four steps: draw state 2, the hit animation, a wait of 0x6b6864 ticks (kind 0x16: `f_00424df0` takes one from
  its count each tick and is done at 0), then the end of the state (0x2e); the current vanishes on the tick the wait
  runs out. The time left is therefore known while the wait is the current step (+0x24568) and the step at the queue's
  read index (+0x30cc) ends the state: the count less the tick fraction. Over its last 0.4 s the port scales that pass's
  vertex colours down (additive: black adds nothing), so the fade ends when the original's cut happens and the effect
  lasts no longer. Not with the Software Renderer (a fixed 0.6 alpha there). The light it gives off fades with it (`Light.md`,
  "Light from attacks and fire"). Repro: `ReproShock.sh`, the fade in frames
  1782-1800, the cut at 1804.

### Finding the part's draw
- **One triangle per visible face:** the game culls faces itself and writes the visible faces, in order, into an index
  list; the next indexed draw is the part, triangle t = visible face t.
- **Uncut at the screen's edge:** the game transforms and lights vertices on the CPU, each at the first visible face that
  uses it, and has two routines for it: `mesh_faces_a` culls the faces turned away; `mesh_faces_b`, for a part across the
  edge, also leaves out faces beyond the view planes and cuts those across into fans with new vertices. The hook has
  `mesh_faces_a` draw a smoothed part in both cases: its faces stay whole, every corner lit by the game, and the GPU
  cuts them. Smoothed from the cut draw, faces across the edge have corners missing and leave holes (arms and weapons). The
  scenery's light too measures the whole body then, not the part in view.
- **Still cut by the game:** a part reaching past the near or far plane, drawn unsmoothed; and all that is not smoothed.
  Camera space runs from the near plane's z (negative; 0 with the orthographic camera) to -1 at the far one. A cut draw
  can have as many triangles as visible faces, so the corners are checked against the game's vertex cache too.
- **Back to the screen:** the draw's projection is fitted to its vertices; any miss over 0.02 px keeps the game's draw.

### Loop subdivision
- **Default method;** sharp edges after Hoppe et al. (1994). New points lie in the old hull, so nothing swells, but
  plain Loop thins bodies; a few rounds of size correction move the originals out so the surface passes through them.
  Too few rounds open gaps between overlapping shells (armpits, collar); on coarse shapes it bows the surface out
  between the corners (the pontoon's own setting).
- **Corners (the pontoon's only):** a point where two sharp edges turn by over a model's corner angle stays put, as
  Hoppe's corners; moved along its edges it is cut off, and the size correction then pushes the rest out past the
  original's sides (the pontoon's collars). Only in small shells: the pontoon's hull lacks faces on its underside, so
  its open border turns up to 108° at points that, kept, stick out of the rounded tube at both ends. No angle tells
  those from the collars' corners, the shell's size does (150 faces against at most 22). A collar's kept corner beside
  that border moves with its nearest point, or the collar's end stands off the hull. Other models keep the plain rule,
  so they are drawn as before.
- **Two steps** (16 triangles a face; `--smooth-steps`): one leaves corners in the outline, which the rim light draws as
  an angular line.
- **Layout fixed at first drawing:** sharp edges are chosen from the first pose so they don't switch mid-animation. The
  layout also keeps each step's sums, so a frame turns only the original points to the camera and works the final ones
  out from the step before (four terms on an edge, where sums of the original points take up to a dozen); every face is
  cut alike and shares one set of weights.
- **Nothing is smoothed twice:** in a battle each part is drawn once a frame (an effect pass over a model is the
  exception) and its pose changes with nearly every frame, so its posed points can't be kept and the work is their
  number, not repeats. What can be kept is the smoothing's sums ("Smoothed on the GPU"). Limbs have so few sides that nine in ten of the culled faces touch a drawn one, so nearly every final point
  is wanted: all are worked out, which is cheaper than finding out which.
- **Faces share vertices:** a final point is one vertex for all faces that show it with the colours of the same smooth groups
  and the same place of the texture; only sharp edges and texture seams have several. Each face with points of its own had
  half as many again, and every later stage (motion blur, outlines, the copy to the GPU) goes over the vertices. Where a
  draw's texture coordinates are not those the layout was made with (the electrified pass, a barrel's label turned
  another way), the texture can break elsewhere, so there each face keeps its own.
- **One projection for all parts:** fitted to one part's vertices, it serves the next ones as long as it misses none of theirs
  by more than a fifth of what a fit may miss.
- **The texture follows the points** (`follow_texture`): Loop moves points along the surface as well as off it, most on
  coarse, uneven triangles. With the texture spread evenly in each original face it slides and bends at the old edges
  (the Judge's eyes became slanted wedges, straight stripes on weapons zigzags). So each point takes the texture from the
  spot of the flat face it lies over; on an edge, the mean of its two faces.
  - **Seams:** a point only slides along a seam, as far for both sides. Subdividing the texture coordinates by Loop's
    rules instead, with seams as sharp edges, does not work: the points cross a seam's line while its coordinates cannot,
    so the texture leans near it (his lower teeth), and other parts of the texture show (a red band at his neck).
  - **From the first pose,** with the layout, as poses hardly change how far points slide along their faces.
  - **Check:** `EnemyPictures.sh`, against the same with `--no-smooth-models`; eyes, stripes and badges show it best.
- **Culled neighbours drawn:** the curved surface turns culled faces along the outline toward the camera, leaving holes;
  those faces are drawn too, but only pieces wound toward the camera (else the backs of open plates show).

### Smoothed on the GPU
`loop_subdivision/gpu.rs`, `renderer/models.rs`, `models.metal`; `--smooth-on-cpu` for the way before, to compare.

- **What a draw sends:** a part's control points turned to the camera, its smooth groups' colours and the numbers of the
  faces to draw. The sums of each final point, the faces, the texture and the colours' shares are on the GPU once a part
  (`Fixed`). Each face is an instance of the same few points and triangles, so no list of triangles is made or sent.
- **Culled neighbours** are a draw of their own, where the GPU's culling leaves out the pieces turned away.
- **One vertex function for all that must meet:** a body's effect pass and the two passes of a see-through model test
  their depths against each other's, so the body and what lies over it are always worked out the same way.
- **The outlines and the motion blur** draw the model again from the same lists. A point's motion is its face's corners' by
  its shares, as those are known from the game's points; the blur's tiles go by the faces' control points.
- **The surface lies within its control points** (each final point is a mean of some), which gives a draw's rectangle.
  The light an effect gives off and where a burning body lies on the ground go by the game's own vertices.
- **Still on the CPU:** the enemies' pictures, PN triangles, `--no-smooth-shading` and the studies that look at vertices.
- **The picture:** some pixels differ from the CPU's by rounding. Only fast motion blur differs by more, in its grain,
  and a body crossing the picture's edge keeps its own shape there (`snap_to_picture_edge` moved its corners).

### Models of our own on the game's skeleton
The animations, the attachments and the poses stay the game's; a part's points are ours (`models/skin.rs`): as modelled,
with the bones that move them, posed by the game's bones each draw. Read from the loaded model now, they could come
from another mesh on the same bones, smoothed or not. What such a mesh still needs:
- **Its faces and texture coordinates** (`Face`), read from the game's list now.
- **Which faces are turned to the camera, and light on its corners.** Both are the game's for its own mesh (`drawn` and
  `vertices` in `smooth_model`): it lights a corner when it draws it.
- **The shadow map, the bodies' own light, blood and fire** take the faces the game draws (`note_part` and `mesh_faces`
  in the hooks).

### PN triangles with rounded bands
- **Alternative method** (Vlachos et al. 2001). PN pushes out along normals, so plates at 90–150° swell; Phong
  tessellation swells the same and is not built.
- **Crack-free:** shared edge points are computed from one side, bit for bit; sharp edges get rounded bands tangent to
  both faces.

### Smooth shading
- The game lights per vertex with hard-edge corners split, so each face has its own shade; corners are averaged over
  their smooth group to remove the steps.

### Materials
Modules: `render/materials.rs` (what a skin is, its maps), `renderer/materials.rs` (on the GPU), `model_light.metal`.

- **A model has one picture of 256×256 texels,** its skin, with folds, ribs, muscles and highlights painted in and 16-bit
  colours dithered. Nothing says what a part is made of. `ListSkins.py` lists the skins and writes them as pictures.
- **What a skin is** is a table by file name (`SKINS`): people are cloth with rectangles of bare skin and leather,
  monsters flesh, all else things. In the rectangles only skin-coloured texels count, so hair and collars stay cloth;
  monsters' raw meat (red) and bone, shell or metal (grey) are told by colour.
- **Relief:** painted light is taken for height, in three sizes, the finest above the dither's, and steep steps are held back.
  Faces get nearly none: with it, and with grain, they looked scabby. The skin's empty ground is left out, or its
  edges are ridges.
- **Straight from the front light shows no relief,** so a raking light shows it besides, brighter on one slope as it is darker
  on the other.
- **Painted highlights** are taken back in part, less on monsters and leather, whose folds they are: pale monsters went dull.
- **Wet flesh** has small, strong highlights in part in its own colour; white ones on dark red leather were a pink haze.
  They widen where the relief turns within a pixel, or they would sparkle in motion.
- **Made as a skin is first drawn,** beside the game (a deterministic run waits); until then it is drawn without. A changed
  texture is made anew. The game's files stay as they are.

### Checking
- `Source/Verify/Measure/CompareSmooth.sh`; `FrameOutliers.py` finds one-frame fallbacks to the coarse mesh.
- `direct3d` test group hashes include smoothing; `TEST_OPTIONS=--no-smooth-models` runs without.
- **Not done:** the shadow map and shadow-light character lighting use the coarse faces.

## See-through models drawn whole
- **Original:** blend mode 2 (`set_blend_mode`: SRCALPHA over INVSRCALPHA, MODULATEALPHA, alpha blending on) lays each
  face over the picture by the model's alpha, in the model's face order, with the depth test and writes as set. A face
  drawn before a nearer one shows through it; one drawn after a nearer one is hidden: the faces show as a patchwork (an
  open chest's inside walls through its front). `object_draw` is called in this mode from `item_draw`'s pulse
  (`ITEM_PULSE_DRAW`) and for a dying body and the weapon in its hands (`character_draw_fading`, through `BODY_DRAW`
  and `WEAPON_DRAW` like the normal draw, which runs in mode 0). The current mode is kept at 0x54b1dc.
- **Port** (`whole_fade.rs`, Metal): such an `object_draw` runs twice, the renderer told which pass (`ModelPass`): first
  only depths, always written, no colour; then the colours with LESS taken as LESSEQUAL, so only the faces whose depths
  are the model's nearest pass. Both passes use the same vertex function and the same vertices, so the depths match
  exactly (no fighting seen). The flip resets the pass. The shadow pass's `object_draw` (casters only) is left alone.
  `--no-whole-fades` keeps the original. Cost: none in the Trabant profile (no such draws there); the model's CPU work
  is done twice while it fades.
- **The light on a dying body:** it is drawn in the late pass, after the frame's shadows, bodies' own lighting, clouds,
  mist and fires were laid over the picture, all of them worked out from the depth twin. Without them it changed at the
  fade's first frame: brighter in the dark and in mist, darker by a fire. So between the two passes, with its depths in
  the twin, they are worked out again within its rectangle on screen (`Own` in `renderer.rs`; its faces join the
  shadow map's for its own shade), and its colours are drawn with them. Fires are added up into one picture, which is
  near enough where two cover one body.
- **Where a dying body stands:** the game registers no shadow caster for it, which is where a body's feet come from. They
  are those of its last frame as one, in the model's space (the pose no longer changes), through the model's transform
  now: kept on screen instead, the scenery's light on it would be another place's once the camera moves.
- **Limits:** its shadow on the ground goes at the fade's first frame, as in the original. The motion blur, the dust and
  the blood in the air pass it by.
- **Check:** at the fade's first frame only the ground's shadow may change: `ReproDeath.sh` with
  `--no-volumetric-fire --no-explosion-fires --no-explosion-embers --no-scorch-marks`, frames 1666 and 1667. Weapons and
  many bodies at once: `BattlePoisonDeaths.txt` with `--level 03__museum_guard` or `05__lab_generatorentrance`.
- **Checked:** the port store's chest opened and left full (`--level 01_port_store`, Open, Cancel), F2 shots while it
  pulses: with the switch its inside walls show through its front, without it the front fades as one; `ReproDeath.sh`
  frames 1680-1755 differ in the body only.

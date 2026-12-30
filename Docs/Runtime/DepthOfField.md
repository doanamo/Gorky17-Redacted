# The depth of field

Direct3D (Metal) only, not in F1's original look. Modules: `render/depth_of_field.rs` (what is sharp, and the lens),
`game/battle/attack_focus.rs` (who attacks whom now), `depth_of_field.metal` and `render/renderer/depth_of_field.rs`
(the blur); effect: `Features.md`; cost: `Performance.md`, "Cost of the options". Off with `--no-depth-of-field`.

## What is sharp
- **A zone, not one distance:** the player must be able to read the whole fight, so the zone starts from the nearest and
  the furthest character in the picture. Its ends then come in toward its middle, but hardly blur a character at one
  of them, whatever the lens. A big one near the camera (Jet Elmer) has its head at the near end wherever it stands: a
  game pixel of blur there was plain to see in the middle of the picture.
- **An attack** closes the zone in on the attacker, those it hits and the square aimed at (all there is with an attack
  on empty ground), and opens the lens further. An enemy's attack is queued with its plan, long before it plays: it
  counts from the first of its two waits (0x32 and 0x33), when the game's camera goes there too. A soldier who aims
  ahead while others attack (`EnemyTurns.md`, "Aiming ahead") takes some of its steps long before its turn: it counts
  only once that has come, or the focus would lie on it with the view on others. One killed is no longer among the
  shadow casters the places come from, so its last place is kept.
- **The mouse** takes the place of that middle, only while its cursor shows and the player is in control: in a cutscene,
  where the game draws no cursor, and in the enemies' turn it lies where it was left. The panel's flag does not tell a
  cutscene, as only Space clears it. What is pointed at gets sharp however far it is. A character pointed at is sharp whole, also near the
  frame's edges; the scenery painted behind it would take the focus past it.
- **The frame's edges** blur too, as with a lens whose sharp surface is curved: a battle's camera looks down so steeply
  that the fight's left and right are as far off as the fight itself, so distance alone would leave the sides sharp. It
  is a band along the edges, strong at the edge itself and gone some way in, moved a little toward the mouse. Wider, it
  reached the characters beside the fight. An attack's rectangle is always clear of it, so those in it are sharp
  wherever in the frame they stand.
- **Sharp comes sooner than blurred:** an end of the zone that moves outward goes some three times as fast as one that
  moves inward, so whoever acts next is sharp in time.
- **The focus leaves an attack from its hit on, gradually:** zone and lens together along one curve that starts and
  ends gently; at the usual speed for what gets sharp, the whole picture would snap into focus. The hit is the end of
  the first wait (0x16) among the attacker's steps. The steps after it take up to some three seconds more, and in Lucky's
  critical hits the camera zooms out and goes on during them. A rocket still in flight and a target's hit or death stay
  sharp, as the zone only widens. The enemies' next attack often begins within a tenth of a second: whom it needs gets
  sharp as fast as ever, and only what it does not need goes along the curve, or the one before would blur in its own
  muzzle flash.
- **It leaves with the view:** when that scrolls on or zooms out sooner, the focus goes as far as the view has, or all
  that comes into the picture would be blurred. An attack out of the picture does not count: the view has yet to come
  to it.

## The lens
- **Depths are distances:** in perspective the game's depth is the distance from the camera, for characters exactly and
  for the painted scenery nearly (the ground fitted through its depths, `ground.rs`, starts within about 0.1 of 0).
- **The scenery's depths are not the characters':** they lie on a line with them that is each battle's own, which the
  shadows measure under the feet (`shadows/map.rs`, `scenery_line`). In most battles the two nearly agree; in
  `03__museum_corner` the ground lies behind the feet on it by as much as the whole picture reaches, so with the
  characters sharp all of the ground was not. The scenery's depths are taken to the characters' first, for the zone, the
  mouse and the lens as in the shader, which tells the two apart as the shadow pass does (`before_scenery`).
- **Every picture has its own lens:** battles are seen through long lenses of very different length and pitch. The
  logarithm of the furthest over the nearest distance runs from 0.14 (`05__lab_incubus`) to 0.9 (`03__museum_fatman`)
  over a whole map, and in the frame it is often half of that. A real lens would do nothing in the one and smear the
  other. So the blur is set by how far what the frame shows reaches, and follows as the view scrolls.
- **Without perspective** (the walking maps but for some rooms, and the battle `01__port_heavy`) one takes for near what
  is near in the picture, so the picture's rows alone tell the distance, as if seen from about as far as battles are.
  The distance a camera would see, which a height shortens, looks wrong there: a roof got as sharp as ground at the
  picture's other end and blurred when the ground beside it was pointed at.
- **Heights count apart there:** what rises above the characters, or lies below their ground, blurs the more the further
  it does, so a tower is clear at its foot and soft at its top. Pointing at something high takes the focus up to it, and
  the ground gets soft. Only what is higher or lower than all the characters does that: pointing at the ground
  beside them must not take the sharp heights down from their heads.
- **The painted ground may lie lower than the feet** on it, in `03_museum` by half a body. A character's heights
  therefore start from the ground painted under it, but not from the bottom of a pit it stands before.
- **The active hero is always sharp** on a walk, wherever the mouse points and also near the frame's edges, where the map's
  end keeps the view from following: it is whom the player looks at.
- **As such a map scrolls** the distances, which count from the view's middle, change: what is sharp is moved along with
  the map, or it would trail behind the party.
- **On those walking maps the lens is weaker,** as the player looks for ways and things all over them, but the blur of
  the frame's edges stronger, as the view keeps the party in the middle.
- **Where nothing is painted** (cracks in a floor, the void around the scenery) the depth is the far end. The ground's
  depth on that row is taken instead, or a crack in a sharp floor would blur.

## The blur
- **When:** after the scene, its fires, blood and embers, and after SMAA, which finds its edges in the sharp picture;
  before the late pass's effects, the texts and the interface, which stay sharp. The floating dust comes after it: its
  specks have a blur of their own by where they float.
- **Two layers** at half the twin's size: what lies behind the zone never spreads over what is sharp before it, and what
  lies before the zone spreads over all behind it. The foreground gets less, as its characters must still be known.
- **Edges:** a pixel at a sharp body's edge holds some of the body's colour but may have the depth behind it. Blurred by
  that depth it would cost the outline its smoothness, so it is as sharp as the sharpest pixel beside it.
- **What is cheap matters:** tiles tell where nothing is out of focus, the samples' places are a table (their sines
  worked out for each pixel took several milliseconds), and the twin's depths are read again only beside an edge.
- **Checking:** `--depth-of-field-debug 1` tints what is out of focus, blue behind the zone and red before it; `2` logs
  the zone, the attacks, the place pointed at and the view each frame, and how many game pixels each character in the
  picture is blurred by (`*`: in an attack). With `--no-real-shadows` a light picture (`--background`) needs
  `--soft-shadows` too, as the characters' places come with either. Enemies who attack one after the other from far
  apart: the enemies' turns of a replay of `04__city_crossing`, where the one who fires and the one hit must stay near 0
  for a quarter of a second after the hit. An attack at the back with men in front: a replay of `03__museum_lumber`. The
  mouse: `03__museum_child`, pointing at the back wall, then near the camera. The scenery's line: `03__museum_corner`,
  where the ground under an attack must not be tinted. A cutscene: `--level 03_museum --repair-items
  "200;scriptlet museum-slavsky"` with the mouse over the scenery and `--trace-cursor`, where the mouse's share (in
  brackets after the place pointed at) must go to 0 once the cursor is no longer drawn.

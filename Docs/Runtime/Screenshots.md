# Comparison screenshots

## The original's look drawn again (comparison screenshots)
- **Two original looks:** the software one (the game's Software Renderer) and the hardware one (the game's Direct3D as a
  graphics card of the time drew it); "the original's look" below is either. They share the 640 view, the original
  interface and the ticks, and differ only in the drawing. F1 switches between the port's look and the one the
  setting `original-look` names; a game without Direct3D (`--no-metal`) has no hardware look and shows the software one.
- **The hardware look** has a renderer of its own (`Renderer::original`), in the port's place while it draws: affine
  textures (the game turns perspective correction off), the game's textures and filters, no multisampling, no mipmaps,
  the game's shadow squares, every Lock as the game makes it, the finished picture rounded to 16 bits. The setting
  `hardware-look-resolution` gives it fixed 4:3 sizes, never the window's: 640×480 is the only mode the game offers, the
  others (1024×768 by default, for a fair comparison) raise the 3D alone. The 2D (interface, texts, cursor, scenery: all
  640×480 pixels the game writes itself) stays sharp at any of them, as the game showed it at its own size: enlarged
  with the 3D, a pixel covers 1.6 of 1024×768's, which no filter draws both evenly and sharp. So the game's pixels are
  painted as whole blocks into a second picture, 2560×1920 (4×), and what the triangles changed in the twin is laid over
  it, in the order drawn, before the game's next pixels (`renderer.rs`, `Crisp`); where they are translucent (shadows,
  the battle's squares), as much of the sharp ground shows through as the blend leaves, kept in the twin's alpha. The
  window, F2 and F3 and the game's own Locks take that picture. Limit: what the game draws with textures (the main
  menu's words and logo, the 3D battle text) is as soft as the card drew it. Its frame goes back into guest memory after
  each drawing, as the Software Renderer leaves it there. The renderer is made at the first switch to the look and kept,
  but its shaders and the blends the game uses are compiled on a thread of their own from the start: compiled at the
  switch, they froze the picture for half a second whenever macOS had not kept them from an earlier run (when it keeps
  them is not known: a new build or a copy of the program usually finds them, but not always). **Not checked against
  Windows:** a card's dithering is not drawn, and the main menu's brightness is Metal's ("How triangles are drawn" in
  `Runtime/Direct3D.md`).
- **Two renderers in one game:** a texture the game rewrites or releases is news to both; their frame numbers go on from
  each other's, as the window's events count on them; the one taking over trusts nothing in guest memory, colours or
  depths; and the device's render states are put back with the game's memory of them, or the port's next frames differ
  by some pixels at the characters' edges. The shadow maps' depth samples (`before_draw`) skip the hardware look's
  draws. The game's shadow texture keeps its own size with the port's shadow maps, which don't use it, and the shadow
  tiles' places on the screen follow the projection's width (left at a wide frame's, the shadows lay ever further right
  of the characters). Check: after F3 a later improved frame is the one without it, but for the toast (`direct3d`
  group).
- **What:** F3 (`comparison_shots.rs`) saves the frame just shown (with Metal at 2160 lines high in the frame's own
  aspect ratio, no black bars, the interface, letters, pictures and the Mac's cursor included unless Space hid the interface) and
  then draws the same moment again
  in each of the original's looks (`original_look.rs`): the hardware one at 2560×1920 whatever the 3D's resolution, the
  software one at 640×480, the port's drawing switches at the original's (Space's hiding of the interface included).
  Into `Saves/Screenshots/<date>_<time>_{improved,hardware,software}.png`. F2 saves only the look the window shows
  (during a fade, the one it goes to): the port's frame as in F3's picture, or an original's, drawn again rather than
  read from the window so it has no toast and the steady squares.
- **Why the Software Renderer can draw in a Direct3D game:** the game always sets up Direct3D, and every drawing helper
  reads the Software Renderer flag (0x54b150) at the time it draws (39 functions; textures keep the Direct3D form at
  record +8 and the software form at +0x20, each loaded on first use). The only things apply_device makes for the
  Software Renderer alone are the rasterizer's pixel routines patched for the screen's masks (`f_0043c8d0`) and the
  depth copy (0x54b154, rows filled 0xff); `bridge::software` makes them at the first shot.
- **Leaving no trace:** for that drawing DirectDraw has no Metal (its Flip saves the picture, shows and swaps nothing)
  and the port runs as with the Software Renderer (`direct3d` off: no shadow maps' notes of the casters, which otherwise
  moved the next frame's shadows); afterwards the helpers' remembered render states (0x51c990..0x51c9e0, the current
  texture among them), the back buffer and, in deterministic runs, the clock are put back. What the drawing left for the
  shadow map is forgotten too (`shadows::map::forget_frame`), as it has no end of its own: the hardware look marks the
  frame's light as laid, and the port's next frame then took no casters, so the characters stood without the shadows on
  them all through F1's fade from or to that look and got them back at once at its end. Checked: with F2 every later
  frame is as without it (`direct3d` group); a battle replay played with every frame drawn twice (`--study-draw-twice`,
  Metal and software) plays as recorded, its own replay file the same, rand calls included: drawing decides nothing.
- **Depths:** a location measures its depth → Z table (`measure_zbuffer_depths`) for the renderer the game started with,
  and the scenery's depth pictures it writes every frame are in that table's units. The Software Renderer's depth copy
  holds other units (about half: in a catwalk save 4596-34404 with Direct3D, 2244-16798 in software, the same in a real
  `--no-metal` run), so with the Direct3D depths characters were drawn in front of scenery. The original's look measures
  the software table once per location (with the Software Renderer drawing) and turns the scenery's depths through it at
  the frame's first `unlock_depths` (the frame unlocks twice with the same depths). Checked with `ReproSave.sh` on a
  quick save by a lamp post: the original picture and a `--no-metal` run's differ only in the port's ammo count.
- **The view:** in widescreen the 640 frame is centred where the wide one was (the camera moved right by half the extra
  width, unless `--no-centred-camera`) and without the fit's zoom, its view (the visible rectangle and the camera's
  clamp) worked out by the game's own `camera_update_view` for 640: with the wide frame's, a picture taken while the
  game's zoom was above 1 (an attack's zoom) stretched the wide frame's visible rectangle into 640, squeezed sideways
  with a black bar at the right (checked with the zoom forced to 1.045 in a first-battle replay: the bar gone, the
  scenery zoomed evenly around the middle). The game's state is the tick's: positions between ticks are not blended, so
  a moving character can stand up to a tick (33 ms) apart from the first picture. Compared with a real
  `--no-metal --no-settings` run of the same battle start, only the characters' idle animations differ (other runs,
  other looks' random numbers).
- **The interface:** the port's additions that live in the game's own data are laid out as the original's for the
  drawing and put back after it: the menus' Continue entry and quick save slot are taken out of the current menu
  (`Menu::without_first`), the item list and the bag get the game's order (kept when they are filled), the bag's cells
  go back down the left column and on into the right with the scroll bar counting entries, and the push button's shutter
  is shut out of battle. The item list is the game's own draw (four rows, ammo and armour as entries, no charges, ammo
  or badges in the cells) with its scroll bar moved back to the game's place; tooltips are the game's (one line; a
  healing item's amount in it; the push button's own text where the heal button's was); the cursor is the game's sprite
  (while the window shows the original's look the Mac's cursor is hidden, or both showed, the game's a tick behind as a
  trail); the version label and the attack's cards are left out, and the toast from an F2 or F3 screenshot (the fade's
  picture has it, as the window in the original's look does: left out, the switch's message faded out under the fade and
  came back at its end, a flicker). While the window shows the original's look (F1) each tick runs the same way, with
  the push button shut and the tooltips without stats too, and the item list takes clicks through the game's own update,
  so the mouse meets what is shown; a scroll or a refill made in the tick is kept. The tick also takes the original's
  blood and answers the game's question whether it draws with the Software Renderer (`renderer_is_software`, 0x40a690)
  with yes in the software look, as the effects it makes depend on them: the port's blood is spilt at the hit, and the
  shot effect's constructor (0x45ded0, the pistol's and rifle's flash and smoke) picks its drawing mode by the answer;
  with Direct3D's it made a see-through smoke the original with the Software Renderer never makes, drawn by the
  translucent span routine as a big green blotch. Only the answer changes, not the flag: with the flag itself set for
  the whole tick, a location loaded in it measured its depth table (and read other set-up) for the Software Renderer,
  and back in the port's look its characters failed the depth test and were not drawn. A battle replay played with F1
  plays the same either way, rand calls included.
- **The battle's squares** (the move range, the overlays, the battle modes' squares: one drawing function,
  `battle_square_draw`) pulse their translucency, and through the Software Renderer's 12 stipple patterns (8 rows of 32
  bits, picked by opacity × 11.5) some steps read as lines; in an F2 or F3 screenshot they take the sixth, a
  checkerboard (opacity 0.5); in the window they pulse as in the original.
- **F1, the original's look in the window** (`original_look::live`; the setting `start-look` shows one from the first
  frame, as F1 in the main menu: no location is loaded yet, so the camera and projection need no switch): the switch
  fades at one speed, 0.4 s the whole way (a key during a fade turns back from where the fade is, taking only the way
  left: spread over the whole 0.4 s, F1 pressed again and again left the picture hanging between the looks). Its message
  (`quick_save::look_toast`) keeps to the 640 frame's top left in a wide frame too, where the original's picture fading
  in the middle has it: at the wide frame's own top left the two pictures' messages stood half the extra width apart and
  every switch jumped between them: meanwhile each frame's original picture is drawn too and the window draws it over
  the port's frame (`display::set_fade`: in the middle 640 of a wide frame, black beside it, so the end matches the
  original's 640 frame with its bars); going back, the port's drawing returns at once under the fading picture. Once
  faded in, each frame is drawn the same way instead of the port's drawing and flipped as with the Software Renderer
  (DirectDraw without Metal: swapped, paced and shown as a picture). Widescreen is off meanwhile
  (`widescreen::enabled`), so the game lays out and takes the mouse in the 640 frame it shows, without the fit's zoom
  (`sync_zoom`, run by the location's tick and by the switch itself, the camera's scale with it): left in, the picture
  was a narrow map zoomed to fit the wide frame and cut to 640, and the tile picking, which unzooms the mouse around the
  wide frame's middle, was ever further off the mouse toward the edges; left to the tick, the live frames drawn before
  it were still zoomed, a flash where the original's look took over in a battle (most battle maps are narrower than a
  wide frame, the locations walked through are not; checked at 854 in a battle: 239k of the 640 picture's pixels changed
  for two frames, now an ordinary frame step); the camera moves by half the extra width each way, so the view keeps its
  middle (a location loaded while the original's look is shown, after F1 in the main menu or with `start-look`, has the
  game's camera for the 640 frame, which only the way back moves: left, the first switch back kept the 640 frame's left
  edge and the camera following the party eased by the half width, checked at 854 from the new game save: 1158 to 1051
  over 15 ticks, now 1051 from the first frame), and the follow code's centre (`CAMERA_CENTRE_X`, set by the port's
  drawing each frame) is set for the frame shown at the switch: left at the wide frame's middle, the camera following
  the party eased back by the half width afterwards. The camera's view gets the new width before that move, as
  `camera_move_to` clamps to the map by the last view worked out (the other look's until the next tick): a camera at the
  map's right edge, as in the new game's arrival cutscene, otherwise stayed put and the 640 frame showed the wide one's
  left part. A DOLLY or a script's glide under way moves its start and goal with the camera, or its next tick put the
  camera back on the other look's line. In the original's look the projection is the 640 frame's, as the original's: its
  width (`PROJECTION_WIDTH`), the renderer object's width and the 3D picture's centre and scale all together (the port's
  drawing sets them for its frame each time). Edge scrolling (`edge_scroll_smooth`) takes the screen's right edge from
  `PROJECTION_WIDTH`: left wide, the camera never scrolled right (checked in the last battle, 960 wide: right, left,
  down and up all scroll in the original's look). A DOLLY puts its point at the middle of `PROJECTION_WIDTH`, and the 3D
  characters are placed and zoomed about the picture's centre: left wide, the arrival cutscene's DOLLY stopped half the
  extra width off and, zoomed in, the characters stood apart from the scenery; with the width alone set, the characters
  stood half the extra width right of the scenery everywhere. Its frames are shown from the back buffer without swapping
  (the GPU's pictures swap only with Metal, so a swap without them left the port's frames going to the other surface's
  twin). Back to the port's look, the twins are set up as after an interface pass painted over them without a read-back
  (`forget_painted`: memory `MARK`ed, so every pixel the game writes is painted; left as they were, the first background
  Lock read the twin back and the location's background was painted with the sharp filter instead of MetalFX until a
  cut), the running mean the characters' light goes by starts over from what is in view (it stood still meanwhile), and
  the original's picture stays whole for 60 ms before it fades. The Software Renderer is made ready without
  Metal too (`prepare_alongside`'s Lock only asks for the picture's size; with Metal it read the twin back, one frame's
  background sharp). A picture of the original's look drawn alongside the port's is drawn with the 640 frame's
  projection too, in the main menu as in a location (zoomed in, its characters were off the scenery; in the wide menu
  the background mesh showed enlarged and off centre all through the fade and jumped at its end), and takes its camera
  shift from the width the port draws the location at, not from the frame the window shows: the window still shows the
  640 picture while the first frames after the switch back are drawn, and their original pictures showed the wide
  frame's left 640, half the extra width off (checked: last picture of the original's look against the fade's first
  ones, 107 pixels at 854 before, 0 now). The twins' size follows the rectangle of Direct3D's own frames only
  (`display.rs`, `PICTURE_FOR`): following every frame shown, the original's 640 pictures (and a video between wide
  frames) left a 640 frame's rectangle behind where the window letterboxes wide frames, and the twins were made anew
  twice at the switch back. The characters' screen rectangles (the selection brackets, the status over a character) are
  worked out again for the drawing in a picture of the original's look drawn alongside the port's and until the first
  tick after a switch: the tick's are for the other look's frame and camera, and the brackets jumped. Each frame handed
  to the window carries the fade set for it (`display::set_fade` is taken with the frame, not when the presenter draws):
  taken by the presenter, a fade went with whichever frame it drew first, so the first port frame after the return could
  show bare, a ghost frame. During a video (no `draw_screen`; the switch is made at the primary's unlock) the original's
  look is the game's own picture, line-doubled with black lines between, without the video layer; a fade waits for the
  video's end. The Software Renderer flag is put back as it was after each drawing, so a game started with the Software
  Renderer keeps it. Checked: the `direct3d` group switches there and back in a battle.
- **Textures:** the game's texture loader (`texture_load`) reads a texture's header once, from the file of the renderer
  that loads it first, and some textures have a file of their own for the Software Renderer; the other renderer's pixels
  read through that header ran past the file's end, a fatal error (an attack's effect first drawn in the original's
  look). A header read with the other renderer is read again; a game that draws with one renderer only reads each once,
  as the original.
- **The rasterizer's target:** the Software Renderer's span routines draw into a target of their own (depth copy
  0x63e094, pixels 0x63e090, pitch 0x63e08c), set by `f_00438b40` from the locked render target (`lock_render_target`
  sets the canvas pixels 0x54b1e4 and the locked surface 0x54b1a4, which `unlock_render_target` clears; the target
  itself is never cleared). `draw_sprite` sets it only for a sprite at a depth of its own and otherwise draws into the
  last one set. The inventory screen draws through the canvas alone and never sets it: the port's message drawn there in
  the original's look (the toast, in the menu font) wrote through a null pointer, a fatal error. The port's own drawing
  through the game's helpers goes through `bridge::software::with_target_locked`, which locks if no lock is held and
  points the target at it for the drawing. Checked: the `direct3d` group switches to the original's look in the
  inventory.
- **Limits:** features that change what the game makes rather than how it is drawn show as the port made them: weapon
  effects out of the barrel. Blood on the ground is not shown, and a hit made while the original's look is on leaves
  none for the port's. The fading shock is drawn as the original (its hook draws only with Direct3D).

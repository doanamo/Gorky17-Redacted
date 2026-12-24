# The interface drawn sharper

## Render scale and the interface layer
- **Render scale** (`render/scale.rs`): the twins (MetalFX, shadows, 3D) can be smaller than the window and are upscaled
  at the end. Costs: `PERFORMANCE.md`, "Render scale".
- **Interface layer** (with `--no-upscale-interface`): pixels the game writes in the interface pass are also drawn at
  output size, so text stays sharp under a render scale; any later write into the twin that frame falls back to the
  twin's copy to keep order. Unverified: a fade between locations. Compare: `CompareWideInterfaceLock.sh`.
- **Layer textures are never rewritten while a recorded frame may still read them** (`display.rs`, `LayerTextures`): the
  window's command buffer for a Direct3D frame waits on the game's queue and can run after the next frame's layers are
  uploaded. With one texture that frame showed the next frame's interface over its own picture, which held the interface
  where it was a frame before: a carried item and its text left a faint trail at fast mouse moves, in full screen only.
  `--save-screens` composes each frame on the spot and never showed it; check on screen.

## Sharp edges for the 3D text
- **Scope:** only the 3D battle text (`3d_msg`: a 256×256 ARGB 4444 texture, white letters ~25 texels tall in a grey
  outline, shape in alpha). `3d_menu` has no alpha and is left to MetalFX; the pixel fonts are the next section's.
- **Method** (`text_edges.rs`): signed distance fields for fill and outline, drawn one screen pixel sharp at any size;
  letters read bolder than the original's blurred ones. Traced from the texels, the letters kept the texel grid's steps
  on diagonals and curves ("z", "w"), so by default the shape is Oswald's letter (OFL, weight 700) in each character's
  cell: the font's table (in the font object from +0x18, 20 bytes a character code: left, top, width, height, texture;
  the square drawn is one texel larger than the texture coordinates' span) gives the cells, the release's code page the
  character. All letters share one size (the median over the cells of the game letter's box against Oswald's, across and
  down) and one baseline (the median of where the boxes put it); each is centred across its game letter's box, narrowed
  to fit it, widened by 0.7 of a shortfall up to 1.3 times (Oswald's "w" and "t" are narrower and left gaps). The fill
  is the shape less the outline's width measured from the texels, as before. `3d_msg` is two textures (`3d_msg_1`, and
  `3d_msg_2_pl` with the Polish letters in the Polish release); a cell that is empty, shared by two characters or lacks
  Oswald's letter keeps the game's shape. The game's texture is black outside its letters, and the status labels over
  characters (`character_status_draw`) draw additively (ONE, ONE), which ignores alpha; for a blend whose source factor
  is not the source's alpha the shader premultiplies the colour by the coverage, or each letter's square showed as a box
  (checked by setting a character's stunned flag +0x248f4 before its draw; no console command sets a status). Fields are
  built ahead on worker threads (`PERFORMANCE.md`, "Hitches"). Repro: `BattleTurnText.txt`.

## The pixel fonts drawn again
- **The game's text fonts:** four pixel fonts, `TextFont` 0-3 = other.dat's `01_credits` (34 px, a worn typewriter: the
  credits), `02_dialog` (18 px, a thin squarish sans: only `dialogue_draw`'s names and lines), `03_small` (10 px:
  tooltips, the unit info at the cursor, message boxes, the panel's HP, the summary's results) and `04_system` (10 px,
  bold: the inventory's item box, the stats and weapon-skills popups, the item list, the summary's names). Each file
  (`<name>_1.fnt`, "CZC1", 256 offsets after 8 bytes, data from 0x408) holds letters of one byte a pixel (width, height,
  bytes a pixel 1, key; ink is anything not the key); `load_text_fonts` puts the language's `<name>_<n><lang>.fnt`
  (string 0x3b6's number) over the base, so the letters are the release's code page. `draw_text` draws a shadow pass
  (+1, +1, RGB 10,10,10) then the text, both through `glyph_blit` (`f_00434d10`), advancing by the width less 1;
  `<black>`-style tags switch colours. Separate from them: three digit and letter sprites in fonts.spr (`01_inv`,
  `02_HP`, `03_sejf`, drawn by `draw_sprite_frame`) and the 3D fonts (`3d_menu`, `3d_msg`, previous section).
- **Method** (`render/fonts.rs`): the hook on `glyph_blit` notes each letter of a font with a replacement (cell, clip,
  code, colour, the pixels it writes and what was under them), in the locked picture's pixels. At the twin's Unlock,
  letters whose pixels still show their colour are taken out of the picture the twin is painted from (their pixels get
  back what was under them), so neither the twin nor the interface layer has them; guest memory keeps them as drawn. A
  letter something drew over stays a pixel letter. The twin keeps its letters until its next interface pass (drawn
  afresh over each 3D frame), a colour clear, a fade's frame, a write over most of its pixels or the twins being made
  anew; the frame shown carries them, and the window draws them in the order the game drew them among the pictures
  (`pictures::next_order`; each run of letters between two pictures in one draw), over the interface and panel layers,
  under the F1 fade, from an atlas rasterized by `ab_glyph` at the window's scale: the baseline on the pixel letter's,
  the size between those matching its capitals and its x-height, as wide as the pixel font runs (`width_ratio`: its
  advances over the replacement's for A-Z and a-z, Jura about 0.8 of its own width for the dialogue font, about 1 for
  the others), each run of letters side by side (a line, spaces included) set with the font's advances and kerning
  fitted evenly to the pixel run's width; a run still much wider than the pixel one (narrow pixel digits and points, a
  badge's "Poz.14" right-aligned against its cell's edge ran out of it) is drawn narrower first, in steps of 5 % down to
  0.7 (letter by letter in the pixel cells, narrow letters like "ll" crowded their neighbours; fitted word by word at
  Jura's own width, letters were squeezed together), clipped as the game clipped it. In an item's picture (the bag's
  cells, the hand slots, the item list's cells: their rectangles noted as they are drawn, `keep_inside`; the weapon
  skills popup's rows, from its row table and place; text drawn over them ignores the pictures under it: the weapon
  skills popup over the inventory screen's bag, or its hero's name ended inside a bag cell, away from the portrait; the
  inventory's count dialog over its hand slot, or a long enough "Accept" was pulled left off its button; the tooltip
  over the bag and the item list, or each part starting in a cell was pulled left into it and the line fell apart) a run
  ends no further right than the pixel run and at least 4 game pixels inside the picture's right edge: the game sets a
  stack's two-digit count and the level badges a pixel or two from the scroll bar beside the bag, the list and the
  weapon skills, and the brighter, sharper replacement looked as if it ran into it. Fonts: `Data/Fonts/` (SIL OFL, each
  with its licence).
- **Replacements:** Jura for `02_dialog` (weight 500), `03_small` (600) and `04_system` (700, smeared a quarter of a
  game pixel more as a synthetic bold); TT2020 style E (OFL: worn, heavily inked typewriter letters, drawn by `ab_glyph`
  without the font's contextual alternates) for `01_credits` and the captions (below). Jura has the accented Latin and
  Cyrillic letters of every GOG release; Share Tech, closer to the small fonts' shapes, has no Polish or Russian
  letters. TT2020 lacks Ð, Ø and ø, which the Polish release's `credits.inf` doesn't use (such a letter stays a pixel
  letter). A test checks every replacement has every code page letter (TT2020 those three excepted; the captions' font
  every letter of every language's captions).
- **Interfaces centred in a wide frame** (widescreen.rs, `Target::narrow`: the side popups, the inventory and the other
  640 screens) are drawn with LOCKED_PIXELS moved within the picture; letters are placed by the picture's own start
  (`picture_start`), or they landed a shift to the left, failed the intact check and stayed pixel letters.
- **The scaled panel** (widescreen.rs, `draw_scaled`: a wide frame's panel, drawn into a picture of its own and shown as
  the window's panel layer): its letters are noted apart while the game draws it (`panel_begin`, `panel_end`), taken out
  of that picture before it is scaled onto the frame and into the layer, and drawn by the window over the layer at its
  scale, bottom edges together. `--save-screens`' `_shown` draws the last frame's layer too.
- **Kept letters partly covered:** a later Lock that writes over part of a kept letter (a tooltip's icon over a stack
  count's edge) leaves it drawn whole over what covers it; only one most of whose pixels are written again goes (erased,
  covered or drawn anew), since the twin no longer has its pixel letter. A letter drawn again within 4 game pixels of a
  kept one with the same font, character and colour has moved, and the kept one goes too: the credits scroll a pixel a
  frame and redraw only their rows, so most of a kept letter's pixels lay under its moved copy and its edge showed below
  it.
- **The sprite fonts** (fonts.spr: `01_inv` small green letters and digits, `02_HP` thin teal digits ~25 px, `03_sejf`
  italic segment digits; each letter a rectangle of one frame with its advance and baseline row, drawn by
  `sprite_font_draw` `f_0047a6e0` through `draw_sprite_frame`): the hook notes the pixels the letter changed in its
  rectangle and takes as its colour the mean of the brighter ones (the letters are shaded); then as the text fonts.
  `01_inv` is Jura 700 (the level-up screen's counters). `02_HP` (the level-up screen's points, the give dialogue's
  count) is Josefin Sans 400 at its 0's height (a font of digits is sized by the replacement's 0, not its H), its
  flagged 1 drawn with its I brought to the digits' height, and shaded with the game's bevel (`bevel`: strokes lit from
  the top left, the side facing the light about 1.15 times the middle's brightness and the far side about 0.75, by the
  slope of the coverage blurred over a stroke's width; the atlas holds those shades, the letter's colour tints them).
  Its own shapes smoothed stayed blurred (linear filtering, a softened outline) or blocky (Scale2x colours), and Jura's
  thin zero has a dot. The intact check compares each pixel with what the letter wrote there (a sprite letter writes its
  shades, a text letter its colour). `03_sejf` keeps its look. Checking: `ReproBattle.sh --level-up 1150` at frame 1500.
- **The captions** (`render/caption.rs`): "gdzieś w Rosji, 25 września 2008" under the opening cinematic and "gdzieś w
  Polsce, 14 sierpnia 2009" on arrival in the port are no text but pictures, frames 0 and 1 of `intro.spr` (each release
  has its own): 640×40 opaque black strips with teal typewriter letters (capitals 11 px on row 16's baseline, x-height
  8, a fixed step of 9 px from x 17). Both show from 2 to 8 s, faded in over 2-3 s and out over 7-8 s by a black quad
  (the game's `seconds` clock). The port's: `Signature(1)` in `01_port.lev`; `draw_sprite_frame` draws it at y 440,
  `signature_draw` lays the quad. The cinematic's: `play_video` loads its own `intro.spr` and, for each new video
  picture, draws frame 0 at 0, 0, fades it there and copies the strip under the video to row 420 (from 2.1 s); its time
  counts from the `seconds` it takes right after `start_ticks` (whose entry hook knows its caller). The hook draws each
  strip in its background colour and hands its letters on as font `CAPTION` (TT2020 style E), the text from
  `text_localization.txt` (`caption_russia`, `caption_poland`: our translations), the colour the brightest that at least
  16 of the picture's pixels have (the English release's letters have a dark glow whose colours are far more frequent,
  the Polish one's a few brighter stray pixels), darkened by the fade (the window's letters are drawn over the quad).
  The port's go to this renderer, each with its cell of the strip as ink, so it is kept and dropped as a pixel letter
  is; the cinematic's frames are pictures, not the Direct3D path's, so the video layer draws its letters itself
  (display.rs, `draw_video`) where it draws the frame's rows under the video. Checking: a new game with
  `--widescreen-width 854 --no-wide-menu --metal-scale 3 --save-screens DIR --screens-from 300 --screens-every 300`
  (input: `100 move 320 207`, `200 click left`), its `_shown` picture; with `--skip-intro-videos` instead of
  `--skip-videos`, the `window_` pictures from 800 for the cinematic.
- **Limits:** `03_sejf` is not replaced. Letters drawn into no twin stay pixel letters, and so does a code the release's
  code page doesn't map (`Texts::character`). `--save-screens` shows them only in `_shown` pictures (`--metal-scale`).
  Checking:
  `INPUT=Source/Verify/Inputs/WideDialogueResize.txt Source/Verify/Repro/ReproBattle.sh --background --deterministic --quit-after-frames 770 --metal-scale 3 --save-screens DIR --screens-from 760`,
  against `--no-smooth-fonts`' `_full`; add `--render-scale 960p` for the interface layer;
  `INPUT=Source/Verify/Inputs/InventoryBadges.txt` at frame 255 for the inventory, the stack counts and a tooltip,
  `InventoryCount.txt` at 340 for the count dialog.

## The interface upscaled
- **Screens that are all interface** (inventory, map, dialogues, load and save: every screen but the location and the
  main menu) go through MetalFX whole, as the background does (`paint_filter`).
- **Over the 3D scene** a whole-picture MetalFX would upscale the shrunk 3D picture a second time (softer, and a second
  upscale a frame), so the window draws the interface pass and the wide frame's scaled panel itself, from pictures
  upscaled once ("The interface drawn on the GPU"). Where the pass is painted instead (`--no-gpu-interface`,
  `--no-upscale-interface`, the original look) it is sharp, and at a render scale its pixels also go to the window as a
  layer at the window's resolution (`interface_layer`).
- **MetalFX unavailable:** sharp, as the other filters.

## The portraits drawn again
- **The portraits:** `icons\` in common's sprite.dat holds a set per character: a hero's four frames (86×90 for
  dialogues and the inventory's large one, 51×70, 39×47 normal and 39×47 greyed), a speaker's or monster's one (86×90
  people, 92×85 monsters). The items' pictures there have two frames ("The items' icons"), so the frame sizes tell them
  apart. The heads are cut out: a third to two thirds of a frame is transparent. Drawn as sprite frames
  (`draw_sprite_frame`) by the dialogue, `draw_portrait` (`f_0047d6e0`: the battle panel, the inventory) and the popups;
  the bars over a hero who has acted are another sprite (inventory.spr frame 3) drawn over the portrait in the same
  Lock.
- **Method** (`render/portraits.rs`): as the letters (previous section): the hook notes each portrait with its cell's
  pixels before and after, the twin's Unlock (or the scaled panel's end) takes it out of the picture the twin and the
  layers get, and the window draws it again over the interface, in its place among the letters and pictures. In a
  picture left unread a portrait is noted whole, as every sprite there (next section). Unlike a letter, which is kept or
  dropped whole, a portrait keeps a mask: only the cell's pixels still showing what it left are drawn again, so the
  bars, a tooltip or another portrait drawn over it stay on top; a later Lock's writes take their pixels out of the
  mask. Letters and portraits are taken out together, the last drawn first (`strip_all`): a letter over a portrait must
  give back the portrait's pixels before the portrait looks for them, or it leaves holes.
- **The upscale:** once per frame picture (by its pixels) and size drawn, MetalFX straight to the whole window pixels
  the portrait covers, drawn onto them one to one, on the window's queue (a fixed 4× resampled to the window's scale was
  visibly softer, most at 2×, where the mipmaps blend; MetalFX takes 8× as well); the transparent pixels take their
  neighbours' colours first (without, MetalFX pulls the black of the transparent pixels into a dark rim), and the shape
  (opaque white, transparent black) is upscaled the same way into the alpha, so the outline is smooth rather than a
  blurred or stepped one. The large and 51×70 frames (dialogues, the inventory, the stats and level-up popup, the weapon
  skills popup) are cut off by their sides and bottom at the shoulders: their shape fades out over the last 9 % of the
  frame's width to each side (a smoothstep), so the body melts into what is behind; the 39×47 heads fill the battle
  panel's slots and keep their edges. Without MetalFX, and at 1×, the frame is drawn bilinear. MetalFX's spatial scaler
  has no quality or sharpness setting (only sizes, formats and the colour mode); the portraits are 39×47 to 92×85,
  16-bit, so it smooths edges but adds no detail.
- **The heroes' small frames:** the 39×47 frames (the battle panel; the greyed one for a hero below the action point
  limit, as `draw_portrait` draws the frame its state names) are a separate, coarser drawing of the dialogue frame's
  head, colours crushed, some heads turned (Bt, Ovitz); the 51×70 one is the dialogue frame cut at its own scale. For a
  39×47 frame the window upscales instead the dialogue frame's 63×76 pixels at 8, 4: a fit per hero (scale and place
  against the small frame's luminance) lands within a few pixels of it, and one cut needs no table a release could
  break. The greyed frame is the normal one's luminance with each hero's own brightness and contrast: a line fitted
  through the two frames' pixels gives it back within a few of 255 and greys the cut. Below about 1.6× the cell has
  fewer pixels than the cut and the frame itself is drawn (MetalFX only enlarges). Checking: `BattleAttackCards.txt` at
  frame 1500 against the main checkout's build.
- **Limits:** a GPU drawing over the interface (the game's fade, the quick-save toast) goes under a portrait, as under
  the letters. Not seen in a run: the unit cards' monster portraits. Checking:
  `INPUT=Source/Verify/Inputs/WideDialogueResize.txt Source/Verify/Repro/ReproBattle.sh --background --deterministic --quit-after-frames 770 --metal-scale 3 --save-screens DIR --screens-from 770 --screens-every 1`
  (the dialogue) against `--no-upscale-portraits`; `BattleAttackCards.txt` (with TestRuntime.sh's `--repair-items`) at
  frame 1700 for the bars over an acted hero; `InventoryBadges.txt` at 255 for the inventory;
  `--widescreen-width 854 --no-wide-menu` for the scaled panel.

## The items' icons
- **An item's set** (`icons\`, 83 sets, `Tools/Analysis/Scripts/ItemPictures.py`) has the large picture of the
  inventory's item box (frame 0, 65 to 229 pixels wide) and the icon drawn everywhere else (frame 1, 31 to 76 wide): the
  bag and hand slots, the panel's weapon slot, the item list, a carried item. They are separate renders: margins and
  scale differ (two to four large pixels an icon pixel), and a few items stand at another angle or proportion (axe,
  sabre, stiletto, yellow card), so no offset or scale fits all, and the large axe is cut off at its handle by its own
  frame. No other two-frame set of the game has such sizes.
- **Port** (`render/item_icons.rs`): the icon's look has the large picture as its finer one, placed by the two shapes'
  bounds, as large as fits the icon's with its proportions kept (a scale that keeps the area instead pushes the shotgun
  over the bag's border). Below the large picture's own pixels (about 2 to 4×) it is averaged down, as MetalFX only
  enlarges; at 1× the icon itself is drawn.
- **The shadow** (`sprite_shadow_draw`, called by `fit_sprite_in_rect` after `draw_portrait` drew the icon) darkens the
  pixels beside the shape, 3 rows of the frame down to 3 below it: to 1/2 where the shape moved 1 right and down covers
  them, 5/8 for 2, 3/4 for 3. The window draws it from the large picture's shape, or it would show the icon's outline
  beside another one; in a picture that is read it is noted and taken out as the icon is.
- **An icon moved in the inventory** (dragged) left specks behind: the pixels of its old place that happen to equal the
  new picture's count as not written over. The inventory draws its opaque 640×480 background first each time it draws,
  so that drops every portrait and icon kept or noted before it (`portraits::covered`).
- **Checking:** `InventoryBadges.txt` (frames 240 and 300, the item list at 1200), `InventoryDrag.txt` (340) and, at 854
  with `--no-wide-menu`, `WideInventoryBadges.txt`, with ReproBattle.sh, `--metal-scale 4 --save-screens`, against
  `--no-detailed-item-icons`; `--repair-items "180;weapon cw_axe.s Sullivan"` adds an item to look at.

## The defeated enemies' pictures
- **The summary** (start `f_00451d70`, draw `f_00452120`) knows only how many of each kind a hero defeated (noted at
  each kill by `f_0048fd40`, at the hero's +0x24910) and shows the kind's 92×85 picture from `icons\` (`f_00451d30`, 39
  kinds; Lillith's two kinds share one), columns 85 pixels apart and rows 102, the name over the picture's top 6 rows.
  The enemies themselves are gone by then.
- **Port** (`render/enemy_pictures.rs`): so a kind's picture is made in the battle, the first time one of the kind
  stands idle on screen, by calling the game's character drawing again with its camera and the character's angle set for
  the picture. The draws are recorded after the smoothing and drawn apart (`renderer/apart.rs`) at 736×680 with the
  frame's shaders, 4× MSAA and the rim light. The summary's sprite then has it as its finer picture, as an item's icon
  has the large one.
- **The camera:** the view's points are stored z, y, x, and its near and far limits as 1 less the distance from the eye.
  Each battle sets its own limits (0.8 and −9.1 in the Trabant's, −6.3 and −12.1 in the courtyard's, where a model
  nearer than that is left out whole) and its own size of figure (about 0.5 to over 2 units a man), so a first shot from
  afar measures the figure and the picture's is placed by it, with limits of its own.
- **The size:** the largest figures (the Judge, the Puppet; from about one and a half times a man's height) fill the
  picture, the others are drawn smaller, in its middle, by the square root of their size: a man at about four fifths,
  the Judge's child, a seventh of that size, at two fifths. In true proportion the small ones would show no detail.
  Their true size is the size in the view over the location's one scale for all its characters (0x51e24c, 0.03 to 1.25)
  and the world transform's own (0.002 or 0.0057, by location): so measured, a kind is the same size in every battle,
  within its pose.
- **The light** is the game's, which is fixed in the world: all figures are turned the same way so that it falls on them
  alike. The rim light is the port's, red and from the right, stronger than the battle's.
- **Limits:** a kind has no new picture, and the summary shows the game's, if none of it stood idle on screen while the
  improved look was on, or if all of it were defeated before the save the battle was continued from. The pictures are
  not saved.
- **Checking:** `Source/Verify/Measure/EnemyPictures.sh` makes every kind's that a battle has, and a sheet of them,
  without fighting; any battle replay played to its end shows the summary, against `--no-detailed-enemy-pictures`.

## The interface drawn on the GPU
- **What** (`render/pictures.rs`, with `upscale-interface`; `--no-gpu-interface` paints the interface pass sharp): the
  location's interface pass (the overlay over the 3D picture, renderer.rs `interface_blind`) and a wide frame's scaled
  panel are left unread. All the game draws into them is noted instead of written: each sprite (`draw_interface`; a
  portrait with its look), a sprite's soft shadow, a fill (`canvas_fill_rect`: the cutscene letterbox), the port's own
  pictures (`draw_own` and `fill`: the unit cards' bars, damage pulse and trail, the item list's stretched background,
  the heal button's face, the location caption's strip, the game's cursor where it draws it), the pixel fonts' letters
  (fonts.rs; a font without a replacement, such as the panel's small digits, as white pictures in its colour) and the
  sprite fonts' (the panel's HP: the letter's sprites handed back, `capture`, its colour read from their pixels). The
  Lock reads nothing and the Unlock reads, compares and paints nothing; the window draws the notes over the frame in the
  game's order (`next_order`).
- **A picture** is a part of a frame (`draw_sprite_frame`'s part is x, y, width and height within the frame, drawn with
  its corner at the call's x, y: a digit of the panel's 210×30 segment digit sheet, a bar partly filled), where that
  corner lies, its clip and a tint, or a fill's rectangle and colour. Its look (the frame and how its shape is made: a
  portrait's fade and finer frame, a shadow's alpha) is made once per decoded frame, and a frame is decoded once
  (`guest_frame`, cursor.rs: kept by where its data lies, with a copy of that data, since the game has no unload the
  port hooks and a set loaded later may take the same place), so a sprite drawn every frame costs a lookup and a
  comparison of its data.
- **The window** (display.rs, `picture_quads`) upscales each look once for each size drawn, the whole frame as a
  portrait's ("The portraits drawn again"), and draws a part by texture coordinates onto the whole window pixels its
  frame covers; a fill is a quad of its colour (a white texel). A frame's pictures lie in one vertex buffer, and a run
  of them with the same textures and no letter between is one draw. `--log-bridge` prints each upscale made
  (`picture upscaled`).
- **Each piece is its own picture**, as the game draws the panel (its background, the buttons' frames and shutters, the
  weapon icon, the wide panel's side pieces, the portraits, bars and digits): a battle or walking frame has 25 to 53
  pictures of 13 to 36 looks, a run 27 to 60 looks, so each look is upscaled once for each size and steady frames make
  no upscale, a shutter's animation frames included once seen. Pieces upscaled one by one join without a visible seam:
  against the panel's art put together into one picture first, the outlines differ by 3,300 pixels of 2.8 million at 640
  and 11,800 at 854 (DiffBmp threshold 40), along the shutters' edges, not visible at 2× zoom. In the surveyed runs no
  upscale is made in the last 200 frames (bars pulsing, the letterbox moving, items hovered, the scaled panel;
  `CompareGpuInterface.sh`'s `upscales` column, which also counts `--save-screens`' own window).
- **Soft shadows** (`sprite_shadow_draw`): the panel's weapon icon casts one every frame over the panel's sprites, the
  carried item over anything. Noted as a picture of its own, black with each darkened pixel's alpha (1/2, 5/8 or 3/4),
  in its place among the sprites (left to the game, the panel under it was painted sharp with a stepped dark edge). The
  darkening depends on the frame's shape alone (an item's icon: "The items' icons") and is worked out once per frame
  (`shadow_look`: the game's shadow drawn into a white scratch picture in guest memory, the drawing target and clip
  moved there for the call).
- **Memory is left as it is** at the interface Lock (nothing flipped with `MARK`): the twin is left lagging and marked
  unread (`Target::unread`), and the next background Lock of it, where the game blits its own background
  (`--no-upscale-whole-map`, `--filter sharp`), counts and paints every pixel (`all_written`), as the Z-buffer's skipped
  Lock does. Counted only where memory differed, a background pixel the game wrote unchanged kept the last frame's 3D
  picture (solid move ranges, smeared characters; `CompareGpuInterface.sh`'s `game-blit` and `sharp`). The plane (the
  default) refills memory at that Lock anyway. After F1 the twins are left the same way (`forget_painted`).
- **The scaled panel** (widescreen.rs, `draw_scaled`) is drawn into its own scratch picture as before, with everything
  noted (`fonts::panel_unread`) and nothing filled, scaled onto the frame, copied or scanned. The window gets its
  pictures and letters and no layer pixels, and draws them at the panel's scale at the panel's place in the game's
  drawing order (`Layer::order`, taken after the popups it covers): over all the pass drew before it, the popups
  included, and under the cursor and tooltips drawn after, with no holes. With `--no-gpu-interface` its picture is read
  as "Drawing over the panel layer" in `Widescreen.md` says.
- **Saved pictures:** memory lacks the interface, so every picture kept of a frame is the window's drawing of it, made
  offscreen once (display.rs, `render_shown`): F2 and F3 as a 4K 16:9 full screen shows the frame (3840×2160, a narrower
  frame between bars; the twin is upscaled as the window upscales it, so the detail is the twin's, the window's
  resolution), as wide as the frame was flipped (the active width is back at 640 when they are taken, after
  `draw_screen`), with the Mac's cursor drawn over it at the mouse point the frame was drawn with (the window shows it
  over the frame, so the frame lacks it), and with the interface and panel layers that frame's Flip kept for them (the
  keys are taken up before the frame is drawn: a key pressed after its Flip would find them gone); a battle replay's
  `picture.bmp` and a save's `N.wide.bmp` at the game's size (renderer.rs `shown_picture`: drawn at the whole multiple
  of the game's size nearest the twin's, blocks averaged), letters included. The save's 213×160 thumbnail is made from
  that picture by the hook on `capture_menu_thumbnail` (save_info.rs, 3×3 means of the middle 640 columns) instead of
  the game's every-third-pixel read of the screen: the game keeps it in a buffer of its own (0x55d3a0, rows of 426
  bytes) and its surfaces only point at their pixels (`surface_wrap` copies the pixel format, not the pixels), so the
  hook writes the buffer and makes both surfaces as the original does. The menu and a save then read it as the game's
  own. With no GPU frame (the Software Renderer, the original look, `--no-gpu-interface`) memory holds the whole
  interface and the game's shrink runs. The game allows no save in battle, so a thumbnail reaches a save only out of
  battle.
- **Screen copies and fades:** the game's copies of the screen (`screen_copy` and the two for fades) read a frame whose
  interface is in no memory, and the one after a battle is made inside the interface pass's own Lock. That Lock ends the
  pass as a read one: what the pass has noted so far becomes the twin's (left noted, it went to the next pass's twin),
  and memory gets the frame as the window would show it (renderer.rs `interface_into_memory`, the picture as a saved
  one's), so the copy holds the panel and the fade darkens it with the rest. A fade's frame (`fade_draw`) writes the
  whole picture from such a copy, so its Lock drops the twin's letters and pictures: nothing in memory tells that they
  were drawn over, and the two flipped twins keep different ones. Any other read Unlock drops each letter and picture of
  the pass most of whose rectangle the game wrote (fonts.rs, `Shown::unlock`; they have no pixels of their own to
  compare): the inventory, drawn with ordinary Locks over the location's last frame, otherwise showed that frame's
  panel, HP and the hero's brackets over it.
- **Checking:** `--check-interface-lock` reads both pictures all the same (the panel's filled first) and reports any
  pixel written into them: a drawing not noted, which the window would leave out. `CompareGpuInterface.sh` runs battle
  and wide cases with it and compares their `_shown` pictures with reference pictures its `--save` kept from a build
  known to be right (the runs are deterministic: an unchanged picture matches); keep a set from before a change to the
  interface's drawing.
- **Limits:** a GPU drawing over the interface (the game's fade, the quick-save toast) goes under the pictures and
  letters.

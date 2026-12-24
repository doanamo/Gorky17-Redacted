# Video

## The game's videos
`AsfInfo.py` (log `Logs/Videos.txt`).
- **15 ASF files:** 14 MS-MPEG-4 v3 + WMA v1; `incubus.asf` MS-MPEG-4 v1 + MP3. All 15 fps, sound 44.1 kHz stereo. **AVFoundation
  can't decode ASF/WMV;** hence FFmpeg.
- **Start-up:** `logo1`, `monolith`, `presents` are missing from GOG's release and the game skips them.

## DirectShow multimedia streams (`amstream.rs`)
- **What the game uses:** `IAMMultiMediaStream` with the primary video on its DirectDraw object and audio on the default
  renderer; it pulls pictures with sample `Update`, polls `GetTime` against `GetDuration`, and copies rows from a locked
  first-version surface onto the screen itself.
- **No `Flip` during videos:** pictures reach the window only on unlocks of the primary; identical pictures are dropped
  so window events aren't starved.
- **The original player never waits:** `play_video` (`f_00436ae0`) loops `Update`, copy, unlock without a pause, so a
  new picture every 1/15 s is copied onto the screen thousands of times a second (a whole core). In real time `Update`
  sleeps when no new picture is due, until the next one, at most one refresh; deterministic runs keep the busy loop
  (their timing and screen counts stay as they are).
- **Sound starts late in some files:** `topware` and `introkon` start audio 0.2 s after the first picture; the offset
  must be kept.
- **FFmpeg's log is silenced:** its messages contain memory addresses that break deterministic logs.
- **Check:** `TestRuntime.sh` (video log lines with sound length and start).

## Decoder thread
- **Never skips a picture:** it waits instead, so output matches a single-threaded run. Measure with `ProfileVideo.sh`
  (`Performance.md`).

## Video layer
- **The cinematics are letterboxed 16:9 by line doubling:** the game writes each of 180 rows to every other screen row
  (rows 60–418), leaving black lines. The source is not interlaced (a 360-row render shrunk to 180), so the missing rows
  exist nowhere and must be upscaled. The layer keeps the game's rows as they are and interpolates only those between: a
  scaler that centres the doubled picture blends every row, costs about a tenth of the detail across the lines and
  stands half a line off the original's picture when F1 switches.
- **The cinematics' last 4 rows are streaks,** in the file itself: 180 rows end half-way through an 8-row block of the
  compression, which the encoder filled with much the same row over and over. The layer leaves them out (what isn't a
  whole block), so the picture is 640:352, a little wider than 16:9; the original's look shows them.
- **`topware` and `logo` are drawn 1:1, centred.**
- **The game never clears the rows between:** they keep what the screen held. After the Direct3D bridge has drawn, that
  is its black as left in memory, marked (`0x0821`, `render/renderer.rs`), not 0; whether and when it shows depends on
  timing (the opening after played start-up videos, at full speed). The layer takes both as black; without the layer the
  window shows the raw interlaced 640 picture.
- **Check:** `StudyVideos.sh`, `ReproVideo.sh`; `newgame` group.
- **Not checked on screen:** the 12 in-game cinematics other than the opening.

## Dither, denoise, deblocking and grain
- **The opening's dark scenes carry a 4×4 ordered dither** from their 16-bit render, a weave about ten times as strong
  as the picture's own detail at its frequencies (1/4 cycle a pixel down, 1/4 and 1/2 across); its bright scenes,
  `intro` and `guard2` have none. It is removed first, by taking out those waves alone where they are weak enough to be
  dither: a denoise takes the weave for strong noise and, set for that, wipes out ridges, far windows and wall texture
  with it.
- **The source grain** is ~3× stronger in dark areas and mostly carried over in still shots (the codec copies unchanged
  blocks until refresh, which flickers). It is almost all in luma.
- **Why filter at all:** MetalFX sharpens raw grain into a zigzag texture and MS-MPEG-4 blocks (8×8, no in-loop
  deblocking) into a grid; so deblock, then temporal average where still, then non-local means, then add grain **after**
  MetalFX.
- **Faint detail is no stronger than the noise** at 640×180, and non-local means takes both. Only its colours are taken
  whole (the coloured speckle goes); most of the luma it removes is given back (`video-detail`), so the fine grey noise
  left is the price of the texture. The temporal average's motion limits are tight for the same reason: looser ones blur
  faint detail that moves with the camera.
- **Non-local means runs on the GPU** (a compute kernel on its own queue, the worker waiting for it): on the CPU it was
  the cutscenes' main cost, about two cores. Its pictures match the CPU filter's except ±1 in about 0.1% of luma values
  (float rounding, `exp`).
- **Check:** `StudyVideos.sh` (`--processed` dumps; `Video*.py` scripts). Costs: `Performance.md`.
- **Not checked on screen:** the 12 in-game cinematics other than the opening.

## Skipping videos
Entry point `video_skip.rs`.
- **The original:** skips on Escape, Space or an unidentified combined key; mouse buttons don't count. One skip during
  start-up skips all remaining start-up videos.
- **The port:** start-up videos skip on any key or mouse button (clicks cleared so they don't reach the menu); in-game
  videos skip only on Escape, so stray Space presses don't lose cutscenes.
- **Check:** `ReproVideoSkip.sh`; `TestRuntime.sh` (scripted Escape skips the cutscene).

## FFmpeg build
`Source/Build.sh`; FFmpeg source never enters the repository.
- **Pinned tarball by SHA-256;** GPG isn't available, so the checksum proves consistency, not authenticity of the first
  download.
- **Minimal LGPL 2.1+ build:** only ASF, the two MS-MPEG-4 decoders, WMA v1, MP3, plus libswscale/libswresample; shared,
  `@rpath` libraries so users can replace them.
- **`configure` links CoreFoundation, CoreVideo, CoreMedia on every Mac** even with autodetect off.

## FFmpeg bindings and the version check
- **Bindings are generated by `Tools/Bindings` and committed,** so building the game needs neither bindgen nor libclang;
  rerun only when FFmpeg's version changes.
- **Version rule (FFmpeg ABI):** same major, at least the bindings' minor.micro; anything else stops the run. Keeps
  libraries replaceable, as the LGPL requires.
- **Struct rule:** the ABI covers fields, not sizes; FFmpeg-allocated structs are only created and freed by FFmpeg.
- **Check:** `TestRuntime.sh` (version line, search path, bindings regenerate byte for byte).

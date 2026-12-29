//! camera.rs: the location's camera drawn between ticks, so scrolling moves on every frame.
//!
//! The game moves its camera only on a tick, 30 a second (`main_loop`, f_00405ca0, counts them
//! in TICKS), but draws on every display refresh in between (`draw_screen`, f_00405e10). Drawn
//! as the tick left it, the scenery stands still on every other frame at 60 Hz and then jumps,
//! by whole pixels of uneven size (Runtime/Motion.md, "The camera").
//!
//! **How:** the camera's position is two integers (the view's top-left in the map, whole
//! pixels). The location's drawing (`location_frame`, f_004205b0, `draw_screen`'s screen 1)
//! reads them and rebuilds the 3D projection from them (`camera_build_projection`, f_0042cf60)
//! on every frame, so the scenery and the characters follow whatever they hold while it draws.
//! Before each drawing we set it to the point between the last two ticks that the game's
//! fraction gives (at the time of the display's refresh: frame_time.rs); afterwards the tick's
//! position is put back and the projection rebuilt from it, so the game's decisions see exactly
//! what they saw before. The picture is up to one tick behind the game, as the characters' own
//! animation is (`animation_blend`, f_0044fdc0, reads the same fraction). Between the two ticks
//! it follows a curve whose speed carries on from the tick before (`ease`).
//!
//! **Between whole pixels:** every mover truncates to whole pixels (a DOLLY's line, a glide's
//! curve, the follow of the party or a unit, edge scrolling), so a slow move goes 1, 1, 0, 1, …
//! pixels a tick. Each tick's position is therefore taken between whole pixels: the exact one
//! where the mover's own formula is known (a DOLLY from CAMERA_DOLLY, a glide from its tick,
//! `glide_update`), checked against the truncated camera; otherwise a tracker (`Axis`) with a
//! position and a speed that follows the middle of the tick's pixel and never leaves the pixel
//! (where the mover meant it), so it is never a pixel off; while the pixel stays it only goes on
//! the way the move went, and once the move has ended it stays put (a still camera never moves
//! the picture); at the map's edge, the whole pixel. On the Direct3D path the game then draws at the whole pixel below the blend
//! and the world is moved by the rest, times the zoom (render/renderer.rs, `set_world_shift`:
//! background, depths, the zoom's stretch and the 3D, not the interface pass after them; turn
//! texts, pinned to the screen, stay: widescreen.rs, `message_draw`). The Software Renderer,
//! `--no-skip-empty-locks` (whose interface pass the renderer can't tell apart) and
//! `--whole-pixel-camera` round the blend to whole pixels.
//!
//! **Not blended:** a move of more than JUMP pixels in one tick (a new location, a loaded
//! save, a cut to another place), a change of the map's size (another location), a camera or
//! zoom changed outside a tick, and every screen but the location. Several ticks between two
//! drawings (a slow frame) show the last tick as it is, the tracker carrying on at its speed.
//! The screen shake (screen_shake.rs, or with `--no-steady-shakes` the original's, which
//! `location_frame` adds while it draws and puts back) works on top of the position shown.
//! **The zoom** (zoom.rs, moved once per tick by `zoom_step`) is blended the same way, in
//! fractions: `location_frame` gives it to the camera's scale every frame and the projection
//! divides by it, so while the game draws, the zoom is the value between the last two ticks;
//! afterwards the tick's is put back, into the camera's scale too. A change of more than
//! ZOOM_JUMP in one tick is a cut; a cut of the position or the map is a cut of the zoom too,
//! and the other way round.
//! The game zooms at an even speed, starting and stopping at once. With `eased-zoom` the zoom
//! shown goes from where it is to the game's goal over the same ticks, but gently at both ends
//! (`gently`); the game's own zoom and camera, which its decisions see, go evenly as ever. The
//! camera meanwhile goes in step with the zoom shown, straight to where it will be at the end
//! (`Pan`): a DOLLY's goal, or where it is, put on the map as the view at the end of the zoom
//! allows. The game keeps the view on the map tick by tick instead: zooming out near the map's
//! edge it runs into the edge on the way and slides along it. The range the camera may be in is
//! the shown zoom's then (`within`), and the game's own clamp to whole pixels is off meanwhile.
//! `--no-smooth-camera` turns this off (the original). `--log-camera` (a study) prints a line per
//! drawing (its fields: `before_draw`).

use bridge::camera::{CAMERA, CAMERA_BELOW_MAP, CAMERA_BELOW_MAP_ON, CAMERA_DOLLY, CAMERA_UNCLAMPED, CameraGlide, ZOOM, ZOOM_STEP, ZOOM_TARGET, camera_build_projection, camera_set_scale, dolly_moves};
use bridge::program::{CURRENT_SCREEN, SCREEN_LOCATION, TICKS, TICK_FRACTION};
use bridge::Flow;
use std::cell::Cell;
use std::sync::atomic::Ordering;

/// A larger move in one tick is a cut, not scrolling (the fastest edge scroll moves about 23).
const JUMP: i32 = 64;
/// A larger zoom change in one tick is a cut too (the whole range is 1.0 to 2.0).
const ZOOM_JUMP: f64 = 0.5;
/// More ticks than this between two drawings is a cut (a pause, another game).
const GAP: u32 = 30;
/// The tracker (`Axis`; `slow_moves_go_at_an_even_speed` holds it to the speed): the share of
/// the gap to the middle of the tick's pixel that the position takes each tick,
const ALPHA: f64 = 0.15;
/// the share of it that the speed takes,
const BETA: f64 = 0.01;
/// the share of a step outside the pixel that the speed gives back,
const PULL: f64 = 0.5;
/// and how far into the pixel the position may go.
const BAND: f64 = 1.0 - 1.0 / 64.0;
/// A move has ended when the whole pixel stays longer than the tracker's speed explains:
/// STOP_TICKS more than STOP_PIXELS take at that speed (at least MIN_SPEED pixels a tick, so a
/// crawl stops too).
const STOP_TICKS: f64 = 2.0;
const STOP_PIXELS: f64 = 1.5;
const MIN_SPEED: f64 = 0.05;
/// How far a mover's position, worked out here in f64, may lie outside the camera's pixel: the
/// game's x87 arithmetic can truncate a value this close to a whole pixel the other way.
const EXACT_SLACK: f64 = 1e-3;
/// How far a still camera goes toward the game's whole pixel each tick while the window fades to
/// the original's look (`settle_for_original`): any rest of a pixel within 10 ticks, inside F1's
/// 0.4 s fade (12 ticks).
const SETTLE_STEP: f64 = 0.1;

/// What an axis's position follows.
#[derive(Clone, Copy, Default, Debug, PartialEq)]
enum Mode {
    /// The game's whole pixels (the tracker).
    #[default]
    Tracking,
    /// The position the mover meant (a DOLLY, a glide).
    Exact,
    /// Nothing: the move has ended, and the position stays where it ended.
    Stopped,
}

/// One axis of the camera between whole pixels, from tick to tick.
#[derive(Clone, Copy, Default, Debug)]
struct Axis {
    /// Where it is (map pixels) and how far it went in the last tick.
    pos: f64,
    vel: f64,
    /// Ticks since the game's whole pixel last changed.
    still: u32,
    /// The way the whole pixel last changed (1 or -1; 0 before any change).
    dir: f64,
    mode: Mode,
}

impl Axis {
    fn at(n: i32) -> Axis {
        Axis { pos: n as f64, ..Default::default() }
    }

    /// A tick left the game's camera at the whole pixel `n` (`last`: the tick before's). The
    /// movers truncate, so the position they meant lies in [n, n + 1): the tracker follows the
    /// middle of that pixel with a position and a speed and stays inside it. While the pixel
    /// stays, it goes on only the way the pixel last changed (a slow move between two
    /// changes), never back and never from rest; once the move has ended it stays where it is,
    /// up to a pixel off the whole one (going back onto it would move the still picture).
    /// `exact`: the position the mover meant, when known (a DOLLY, a glide). `pinned`: at the
    /// map's edge (or at 0), where the picture can't move further: the whole pixel. `settle`:
    /// the window fades to the original's look, which draws the whole pixel: a still camera goes
    /// onto it, SETTLE_STEP a tick.
    fn tick(&mut self, n: i32, last: i32, pinned: bool, exact: Option<f64>, settle: bool) {
        let whole = n as f64;
        let moved = n != last;
        self.still = if moved { 0 } else { self.still + 1 };
        if moved {
            self.dir = (n - last).signum() as f64;
        }
        if let Some(x) = exact {
            *self = Axis { pos: x, vel: x - self.pos, mode: Mode::Exact, ..*self };
            return;
        }
        // (A move worked out exactly that ended at the edge stays as it is.)
        if pinned && (moved || self.mode == Mode::Tracking) {
            *self = Axis { still: self.still, dir: self.dir, ..Axis::at(n) };
            return;
        }
        if settle && !moved {
            self.mode = Mode::Stopped;
            self.vel = 0.0;
            self.pos += (whole - self.pos).clamp(-SETTLE_STEP, SETTLE_STEP);
            return;
        }
        // An exact move ends where it was meant to; a tracked one when the pixel stays.
        if moved {
            self.mode = Mode::Tracking;
        } else if self.mode == Mode::Exact || self.still as f64 > STOP_TICKS + STOP_PIXELS / self.vel.abs().max(MIN_SPEED) {
            self.mode = Mode::Stopped;
        }
        if self.mode == Mode::Stopped {
            self.vel = 0.0;
            return;
        }
        let predicted = self.pos + self.vel;
        let gap = whole + 0.5 - predicted;
        let mut pos = predicted + ALPHA * gap;
        self.vel += BETA * gap;
        if pos < whole {
            self.vel += PULL * (whole - pos);
            pos = whole;
        } else if pos > whole + BAND {
            self.vel -= PULL * (pos - whole - BAND);
            pos = whole + BAND;
        }
        if !moved {
            // The pull toward the pixel's middle would move a stopping camera back, or a still
            // one off its pixel.
            if (pos - self.pos) * self.dir <= 0.0 {
                pos = self.pos;
            }
            if self.vel * self.dir < 0.0 {
                self.vel = 0.0;
            }
        }
        self.pos = pos;
    }
}

/// A move of the game's zoom at an even speed, shown eased.
#[derive(Clone, Copy, Debug, PartialEq)]
struct ZoomMove {
    /// The game's zoom at its start and its goal.
    start: f32,
    goal: f32,
    /// The zoom shown at its start.
    from: f64,
}

impl ZoomMove {
    /// How much of the move is shown done (0 to 1) when the game's zoom is `zoom`.
    fn done(&self, zoom: f32) -> f64 {
        if zoom == self.goal { 1.0 } else { gently((zoom - self.start) as f64 / (self.goal - self.start) as f64) }
    }

    /// The zoom to show when `done` of the move is.
    fn at(&self, done: f64) -> f64 {
        self.from + (self.goal as f64 - self.from) * done
    }
}

/// The camera's way while the zoom is shown eased: from where the picture was to where it will
/// be, in step with the zoom shown. The range the camera may be in grows with the zoom, but less
/// and less (`axis_within`), so a straight way between two places in range stays in range.
#[derive(Clone, Copy, Debug)]
struct Pan {
    /// How far the picture was from the destination at its start, and how much of the zoom was
    /// done then.
    lag: (f64, f64),
    since: f64,
    /// A DOLLY's destination; none: the camera stays where it was, `held`, as far as the map lets it.
    dolly: Option<(f64, f64)>,
    held: (f64, f64),
    /// The game's camera at the start; a DOLLY's: after its last tick. While it is there (or put
    /// back on the map from there) nothing else moves it.
    game: (i32, i32),
}

impl Pan {
    /// The position to show with the destination `to`, when `done` of the zoom is.
    fn at(&self, to: (f64, f64), done: f64) -> (f64, f64) {
        let left = if self.since < 1.0 { ((1.0 - done) / (1.0 - self.since)).clamp(0.0, 1.0) } else { 0.0 };
        (to.0 + self.lag.0 * left, to.1 + self.lag.1 * left)
    }
}

/// How far a move that starts and stops gently has come when an even one has come `p` of the way
/// (0 to 1): its speed grows from nothing to half as much again in the middle and back.
fn gently(p: f64) -> f64 {
    let p = p.clamp(0.0, 1.0);
    p * p * (3.0 - 2.0 * p)
}

#[derive(Clone, Copy, Default)]
struct Track {
    /// The tick count at the last drawing; None before the first.
    tick: Option<u32>,
    /// The camera between whole pixels after the last three ticks (`Axis`), oldest first, and
    /// the game's whole-pixel camera after the last one.
    before: (f64, f64),
    previous: (f64, f64),
    current: (f64, f64),
    game: (i32, i32),
    axes: [Axis; 2],
    /// A DOLLY's move ran at the last tick (`dolly_moves`), and how far it had come.
    dolly: bool,
    dolly_progress: f32,
    /// Its start and goal.
    dolly_way: [i32; 4],
    /// Where the last tick's position between pixels came from (`--log-camera`).
    source: &'static str,
    /// The whole-pixel position given to the game for the drawing in progress (to put the
    /// tick's back afterwards).
    shown: Option<(i32, i32)>,
    /// The game's zoom after the last tick (zoom.rs), and how it goes to its goal.
    zoom_game: f32,
    zoom_goal: f32,
    zoom_move: Option<ZoomMove>,
    /// The zoom to show after the last three ticks, oldest first, and as shown.
    zoom: [f64; 3],
    zoom_shown: Option<f32>,
    /// How much of the zoom's move was shown done after the last tick (1: none under way), and
    /// the camera's way with it.
    zoom_done: f64,
    pan: Option<Pan>,
    /// The game's clamp of the camera (`CAMERA_UNCLAMPED`) to put back after the drawing.
    unclamped: Option<u8>,
    /// The map's size at the last drawing: another map is a cut.
    map: (i32, i32),
    draws: u64,
    /// The window fades to the original's look (`settle_for_original`).
    settle: bool,
    /// The next drawing is a cut (`cut_next_drawing`).
    cut_next: bool,
}

impl Track {
    /// A cut: the camera at the whole pixel `now`, not blended from before.
    fn cut(&mut self, now: (i32, i32)) {
        self.axes = [Axis::at(now.0), Axis::at(now.1)];
        self.current = (self.axes[0].pos, self.axes[1].pos);
        self.pan = None;
        self.hold();
    }

    /// No blending from earlier ticks: the last one's position as it is.
    fn hold(&mut self) {
        self.previous = self.current;
        self.before = self.current;
    }

    /// A new tick left the camera at `now`: its position between pixels (`glide`: where a
    /// glide's tick meant it; `dolly_on`: a DOLLY's move is on).
    fn step(&mut self, now: (i32, i32), glide: Option<(f64, f64)>, dolly_on: bool) {
        // A DOLLY's move ran in this tick if it was on before it (it turns itself off on its
        // last tick).
        let dolly = dolly_exact(self.dolly || dolly_on, now);
        let glide = glide.and_then(|g| exact_if(g, now));
        self.source = if dolly.is_some() { "dolly" } else if glide.is_some() { "glide" } else { "tracked" };
        let exact = dolly.or(glide);
        let pinned = pinned(now);
        self.axes[0].tick(now.0, self.game.0, pinned.0, exact.map(|e| e.0), self.settle);
        self.axes[1].tick(now.1, self.game.1, pinned.1, exact.map(|e| e.1), self.settle);
        self.before = self.previous;
        self.previous = self.current;
        self.current = (self.axes[0].pos, self.axes[1].pos);
        self.step_pan(now, dolly_on);
    }

    /// The camera's way with the zoom at this tick (`Pan`), instead of the game's (`step_zoom`
    /// ran before, and the axes have followed the game's).
    fn step_pan(&mut self, now: (i32, i32), dolly_on: bool) {
        let Some(pan) = &mut self.pan else { return };
        let goal = self.zoom_goal as f64;
        let ran = self.dolly || dolly_on;
        let (to, own) = match pan.dolly {
            Some(to) if ran => {
                pan.game = now;
                (to, true)
            }
            Some(to) if now == pan.game => (to, true),
            None if whole(within((pan.game.0 as f64, pan.game.1 as f64), self.zoom_game as f64, true)) == now => (within(pan.held, goal, false), true),
            // Something else moves the camera: on to where that leads.
            _ => (within(self.current, goal, false), false),
        };
        self.current = pan.at(to, self.zoom_done);
        self.source = "zoom";
        if self.zoom_done < 1.0 || dolly_on {
            return;
        }
        self.pan = None;
        if own {
            // It stays exactly there, not on the game's whole pixel.
            for (axis, (to, n)) in self.axes.iter_mut().zip([(to.0, now.0), (to.1, now.1)]) {
                if (to - n as f64).abs() <= 1.0 {
                    *axis = Axis { pos: to, vel: 0.0, mode: Mode::Stopped, ..*axis };
                }
            }
        }
    }

    /// A zoom, or a DOLLY during one, starts to be shown eased: the camera's way with it, from
    /// the picture as last shown. `dolly`: the DOLLY's destination, if one runs. `since`: how much
    /// of the zoom is done.
    fn start_pan(&mut self, dolly: Option<(f64, f64)>, since: f64) {
        let held = (self.axes[0].pos, self.axes[1].pos);
        let to = dolly.unwrap_or_else(|| within(held, self.zoom_goal as f64, false));
        let lag = (self.current.0 - to.0, self.current.1 - to.1);
        self.pan = Some(Pan { lag, since, dolly, held, game: self.game });
    }

    /// A new tick left the game's zoom at `zoom` on its way to `goal`: the zoom to show, eased if
    /// `eased`. True when a move to a new goal started.
    fn step_zoom(&mut self, zoom: f32, goal: f32, eased: bool) -> bool {
        let shown = self.zoom[2];
        // Also in the middle of another move.
        let starts = eased && goal != self.zoom_game && self.zoom_move.is_none_or(|m| m.goal != goal);
        if starts {
            self.zoom_move = Some(ZoomMove { start: self.zoom_game, goal, from: shown });
        } else if !eased {
            self.zoom_move = None;
        }
        self.zoom_done = self.zoom_move.map_or(1.0, |m| m.done(zoom));
        let to = self.zoom_move.map_or(zoom as f64, |m| m.at(self.zoom_done));
        if zoom == goal {
            self.zoom_move = None;
        }
        self.zoom = [self.zoom[1], shown, to];
        self.zoom_game = zoom;
        self.zoom_goal = goal;
        starts
    }

    /// `step_zoom`, and the camera's way started with it or with a DOLLY that just `started`, or
    /// started anew without the DOLLY that was `dropped`.
    fn step_zoom_and_way(&mut self, zoom: f32, goal: f32, eased: bool, started: bool, dropped: bool, dolly_on: bool) {
        let since = self.zoom_done;
        let starts = self.step_zoom(zoom, goal, eased);
        if starts || started && self.zoom_done < 1.0 || dropped && self.pan.is_some() {
            self.start_pan(dolly_on.then(|| dolly_end(zoom, goal)), if starts { 0.0 } else { since });
        }
    }

    /// No blending from an earlier zoom: the game's as it is.
    fn cut_zoom(&mut self, zoom: f32) {
        self.zoom = [zoom as f64; 3];
        self.zoom_game = zoom;
        self.zoom_goal = zoom;
        self.zoom_move = None;
        self.zoom_done = 1.0;
        self.pan = None;
    }

    /// Before a drawing at tick `tick`, with the game's camera at `now` and its zoom `zoom`:
    /// the ticks since the last drawing taken in, or a cut. `goal`: where the zoom goes; `eased`:
    /// it and a DOLLY that zooms are shown eased.
    fn advance(&mut self, tick: u32, now: (i32, i32), zoom: f32, goal: f32, glide: Option<(f64, f64)>, dolly_on: bool, eased: bool) {
        // A DOLLY that started since the last drawing (its progress starts at 0 again, or it goes
        // elsewhere). One that is done at once is a cut (its script's time is 0).
        let progress = CAMERA_DOLLY.progress().get();
        let way = [CAMERA_DOLLY.start_x().get(), CAMERA_DOLLY.start_y().get(), CAMERA_DOLLY.goal_x().get(), CAMERA_DOLLY.goal_y().get()];
        let started = dolly_on && !self.dolly || progress < self.dolly_progress || way != self.dolly_way;
        self.dolly_way = way;
        if started && !dolly_on && progress >= 1.0 {
            self.cut_next = true;
        }
        // One dropped on the way: its cutscene ended first, and the game takes the camera on.
        let dropped = self.dolly && !dolly_on && progress < 1.0;
        self.dolly_progress = progress;
        match self.tick.map(|last| tick.wrapping_sub(last)) {
            Some(0) if now == self.game && zoom == self.zoom_game => {}
            Some(1) => {
                self.step_zoom_and_way(zoom, goal, eased, started && dolly_on, dropped, dolly_on);
                self.step(now, glide, dolly_on);
            }
            // Several ticks at once (a slow frame): the axes carry on at their speed through the
            // ticks missed, and the last one is shown as it is.
            Some(ticks) if ticks <= GAP && ticks > 1 => {
                self.step_zoom_and_way(zoom, goal, eased, started && dolly_on, dropped, dolly_on);
                self.zoom = [self.zoom[2]; 3];
                for axis in &mut self.axes {
                    axis.pos += axis.vel * (ticks - 1) as f64;
                }
                self.step(now, glide, dolly_on);
                self.hold();
            }
            // The first drawing, a long gap, or the camera or the zoom changed without a tick.
            _ => {
                self.cut_zoom(zoom);
                self.cut(now);
            }
        }
        // A cut in either the position or the zoom, or another map, is a cut in both: the battle's
        // end showed the location's first frame at the battle's zoom (1.36 for a 640 map zoomed to
        // fit at 854, widescreen.rs) blending to 1.0, as the camera jumped.
        let map = (CAMERA.map_width().get(), CAMERA.map_height().get());
        let jump = (now.0 - self.game.0).abs() > JUMP || (now.1 - self.game.1).abs() > JUMP;
        if self.tick.is_some() && (std::mem::take(&mut self.cut_next) || jump || (self.zoom[2] - self.zoom[1]).abs() > ZOOM_JUMP || map != self.map) {
            self.cut(now);
            self.cut_zoom(zoom);
        }
        self.tick = Some(tick);
        self.game = now;
        self.dolly = dolly_on;
        self.map = map;
    }

    /// The location's drawing at fraction `f` between the last two ticks: the zoom and the
    /// camera set to the blend (on the whole pixel below it if `smooth`, else the nearest).
    /// Returns the position between pixels, and the world's shift by the rest (`smooth`).
    fn show(&mut self, now: (i32, i32), zoom: f32, f: f32, smooth: bool) -> ((f64, f64), Option<[f32; 2]>) {
        // The zoom: `location_frame` gives it to the camera's scale and the projection divides
        // by it, so the background and the characters follow.
        let zoom_shown = ease(self.zoom[0], self.zoom[1], self.zoom[2], f as f64) as f32;
        if zoom_shown != zoom {
            ZOOM.set(zoom_shown);
            self.zoom_shown = Some(zoom_shown);
        }
        let mut exact = blend(self.before, self.previous, self.current, f as f64);
        if CAMERA_UNCLAMPED.get() == 0 {
            exact = within(exact, zoom_shown as f64, !smooth);
            if smooth && zoom_shown > 1.0 {
                // The whole pixel below may lie outside the game's range, itself whole pixels.
                self.unclamped = Some(CAMERA_UNCLAMPED.get());
                CAMERA_UNCLAMPED.set(1);
            }
        }
        let (shown, shift) = if smooth {
            let shown = (exact.0.floor() as i32, exact.1.floor() as i32);
            let rest = ((exact.0 - shown.0 as f64) as f32, (exact.1 - shown.1 as f64) as f32);
            (shown, Some([-rest.0 * zoom_shown, -rest.1 * zoom_shown]))
        } else {
            ((exact.0.round() as i32, exact.1.round() as i32), None)
        };
        if shown != now {
            set_camera(shown);
            self.shown = Some(shown);
        }
        (exact, shift)
    }
}

thread_local! {
    static TRACK: Cell<Track> = Cell::new(Track::default());
    /// Where a glide's tick meant to put the camera (`meant`), until the next drawing.
    static GLIDE: Cell<Option<(f64, f64)>> = const { Cell::new(None) };
    static START: std::time::Instant = std::time::Instant::now();
}

fn camera() -> (i32, i32) {
    (CAMERA.x().get(), CAMERA.y().get())
}

fn set_camera((x, y): (i32, i32)) {
    CAMERA.x().set(x);
    CAMERA.y().set(y);
}

/// The game's fraction of a tick, in [0, 1] (1 if not a number).
fn clamped(fraction: f32) -> f32 {
    if fraction.is_finite() { fraction.clamp(0.0, 1.0) } else { 1.0 }
}

/// The camera at `f` of the way from the tick before the last (`previous`) to the last
/// (`current`), with `before` the tick before those: see `ease`.
fn blend(before: (f64, f64), previous: (f64, f64), current: (f64, f64), f: f64) -> (f64, f64) {
    (ease(before.0, previous.0, current.0, f), ease(before.1, previous.1, current.1, f))
}

/// One axis from `p1` to `p2` (the last two ticks) at `f`, with the speed carried on from the
/// tick before (`p0`): a cubic Hermite curve with the last step as the speed at each tick, so
/// the speed changes smoothly (along straight lines it changes once a tick: a slowing move goes
/// 17, 16 | 14, 13 | 11, 10 pixels a frame). The start speed is limited to the same direction
/// and three times the step (Fritsch and Carlson's bound), so the curve never overshoots or
/// turns back: a steady move stays a straight line, one starting from rest eases in, a stop
/// stops. Worked out as `p1` plus the way from it, so an axis that stands is exactly `p1`: the
/// curve's weights of `p1` and `p2` add up to 1 only nearly, and a whole pixel such as -62
/// came out as -62.00000000000001, drawn at -63 moved by almost a pixel; at the edge of the
/// camera's range the game then clamps it back to -62 while the world keeps the shift, so the
/// still background jumped by a pixel on some frames.
fn ease(p0: f64, p1: f64, p2: f64, f: f64) -> f64 {
    let step = p2 - p1;
    let speed = p1 - p0;
    let m = if speed * step <= 0.0 { 0.0 } else if speed.abs() > 3.0 * step.abs() { 3.0 * step } else { speed };
    let (f2, f3) = (f * f, f * f * f);
    p1 + (f3 - 2.0 * f2 + f) * m + (3.0 * f2 - 2.0 * f3) * step + (f3 - f2) * step
}

/// The position a mover meant, if it lies on the camera's pixel `n` (as `_ftol` truncates it,
/// give or take EXACT_SLACK, then kept on that pixel). At 0 and below, where truncation goes
/// the other way, none (the camera is pinned there).
fn exact_if((x, y): (f64, f64), n: (i32, i32)) -> Option<(f64, f64)> {
    let on = |v: f64, n: i32| {
        let n = n as f64;
        (v > n - EXACT_SLACK && v < n + 1.0 + EXACT_SLACK).then(|| v.clamp(n, n + 1.0 - EXACT_SLACK))
    };
    Some((on(x, n.0)?, on(y, n.1)?))
}

/// Where a DOLLY's move meant the camera at this tick (as `zoom_step` works it out), if one ran.
fn dolly_exact(ran: bool, n: (i32, i32)) -> Option<(f64, f64)> {
    if !ran {
        return None;
    }
    let p = CAMERA_DOLLY.progress().get() as f64;
    let at = |start: i32, goal: i32| start as f64 * (1.0 - p) + goal as f64 * p;
    exact_if((at(CAMERA_DOLLY.start_x().get(), CAMERA_DOLLY.goal_x().get()), at(CAMERA_DOLLY.start_y().get(), CAMERA_DOLLY.goal_y().get())), n)
}

/// Where the DOLLY under way will leave the camera, the game's zoom being `zoom` on its way to
/// `goal`: its goal, put on the map as the zoom at its end allows (the zoom's own end while it
/// goes on until then, critical_hit_camera.rs).
fn dolly_end(zoom: f32, goal: f32) -> (f64, f64) {
    let ticks = ((1.0 - CAMERA_DOLLY.progress().get()) / CAMERA_DOLLY.step().get().max(1e-3)).ceil();
    let change = ZOOM_STEP.get().abs() * ticks;
    let end = if crate::game::battle::critical_hit_camera::follows_zoom() { goal } else { zoom + (goal - zoom).clamp(-change, change) };
    within((CAMERA_DOLLY.goal_x().get() as f64, CAMERA_DOLLY.goal_y().get() as f64), end as f64, false)
}

/// A position on whole pixels.
fn whole((x, y): (f64, f64)) -> (i32, i32) {
    (x as i32, y as i32)
}

/// Position `at` kept in the range the camera may be in at `zoom`: `camera_update_view`'s clamp
/// before its truncations, so that the picture's edge stays on the map's while the zoom changes;
/// `whole`: with them, for a drawing on whole pixels, which the game's clamp must not move.
pub fn within((x, y): (f64, f64), zoom: f64, whole: bool) -> (f64, f64) {
    let below = if CAMERA_BELOW_MAP_ON.get() {
        if whole {
            (CAMERA_BELOW_MAP.get() as f64 / zoom).trunc()
        } else {
            crate::game::widescreen::below_map_exact() / zoom
        }
    } else {
        0.0
    };
    let (w, h) = (CAMERA.view_width().get(), CAMERA.view_height().get());
    (axis_within(x, w, CAMERA.map_width().get() as f64, zoom, whole), axis_within(y, h, CAMERA.map_height().get() as f64 + below, zoom, whole))
}

/// `within` on one axis: a view `view` pixels long (unzoomed) of a map `map` pixels long.
fn axis_within(at: f64, view: i32, map: f64, zoom: f64, whole: bool) -> f64 {
    let half = (view / 2) as f64;
    let off = half - half / zoom;
    let off = if whole { off.trunc() } else { off };
    // As the game: a view longer than the map starts at its beginning.
    at.min(map - view as f64 + off).max(-off)
}

/// Replacement hook for `camera_glide_update`: moves a glide made in the other look
/// (`widescreen::glide_tick`), notes where this tick puts the camera (the game's formula, before
/// its truncation), then runs the original. walk_camera.rs is told where it goes; while it moves
/// the camera for a walk, an older glide runs out without moving it.
pub fn glide_update(this: CameraGlide) -> Flow {
    crate::game::widescreen::glide_tick(this);
    let p = this.progress().get();
    let ends = p + this.step().get() > 1.0;
    let (gx, gy) = (this.goal_x().get() as f64, this.goal_y().get() as f64);
    crate::game::battle::walk_camera::glides(this, (!ends).then_some((gx, gy)));
    if crate::game::battle::walk_camera::goes() {
        let at = (CAMERA.x().get(), CAMERA.y().get());
        bridge::camera::camera_glide_update::original(this);
        bridge::camera::camera_move_to::original(CAMERA, at.0, at.1);
        return Flow::Done(());
    }
    let at = if ends {
        (gx, gy)
    } else {
        let s = (p as f64 * std::f64::consts::FRAC_PI_2).sin();
        let (sx, sy) = (this.start_x().get() as f64, this.start_y().get() as f64);
        (sx + (gx - sx) * s, sy + (gy - sy) * s)
    };
    meant(at);
    Flow::RunOriginal
}

/// A glide's tick (the game's, or camera_return.rs's) puts the camera at `at`, between whole
/// pixels, before the truncation.
pub fn meant(at: (f64, f64)) {
    GLIDE.with(|g| g.set(Some(at)));
}

/// Whether the camera at `n` is at the edge of the range `camera_update_view` clamps it to
/// (or at 0 and below, where truncation goes the other way), per axis. The range is worked out
/// as that function's clamp appears to (not checked against the game: an edge one pixel off
/// would only show the edge pixel half a pixel moved).
fn pinned(n: (i32, i32)) -> (bool, bool) {
    if CAMERA_UNCLAMPED.get() != 0 {
        return (n.0 <= 0, n.1 <= 0);
    }
    let (left, top) = (CAMERA.clip_left().get(), CAMERA.clip_top().get());
    let below = if CAMERA_BELOW_MAP_ON.get() { (CAMERA_BELOW_MAP.get() as f64 / CAMERA.scale().get() as f64) as i32 } else { 0 };
    let right = CAMERA.map_width().get() - CAMERA.view_width().get() + left;
    let bottom = below + CAMERA.map_height().get() - CAMERA.view_height().get() + top;
    (n.0 <= 0 || n.0 >= right, n.1 <= 0 || n.1 >= bottom)
}

/// F1 (original_look.rs, `switch`): while the window fades to the original's look (`on`), a
/// still camera goes onto the game's whole pixel, where the original draws it: left up to a
/// pixel off it (`Axis`), the scenery and the characters moved by that much (about 5 screen
/// pixels in full screen on a Retina display) as the original's picture faded in over them.
pub fn settle_for_original(on: bool) {
    TRACK.with(|c| c.set(Track { settle: on, ..c.get() }));
}

/// Back from the original's look in the window (original_look.rs, `switch`): the next drawing
/// starts on the game's whole pixel, where the original's last picture showed the camera.
pub fn cut_next_drawing() {
    TRACK.with(|c| c.set(Track { cut_next: true, ..c.get() }));
}

/// Before `draw_screen`'s original runs: sets the camera to the blended position, and the
/// other features between ticks.
pub fn before_draw() {
    let s = crate::state();
    let mut t = TRACK.with(Cell::get);
    t.draws += 1;
    t.shown = None;
    t.zoom_shown = None;
    t.unclamped = None;
    let tick = TICKS.get();
    let now = camera();
    let zoom = ZOOM.get();
    t.advance(tick, now, zoom, ZOOM_TARGET.get(), GLIDE.with(Cell::take), dolly_moves(), !s.even_zoom);
    let fraction = TICK_FRACTION.get();
    let screen = CURRENT_SCREEN.get();
    let location = screen == SCREEN_LOCATION;
    let (exact, shift) = if !s.tick_camera && location {
        // On the Direct3D path the game draws at its whole pixel and the world is moved by the
        // rest (render/renderer.rs, `set_world_shift`); else rounded.
        let smooth = s.ddraw.metal.is_some() && !s.whole_pixel_camera && !crate::render::empty_locks::ORIGINAL_LOCKS.load(Ordering::Relaxed);
        t.show(now, zoom, clamped(fraction), smooth)
    } else {
        ((now.0 as f64, now.1 as f64), None)
    };
    if let Some(r) = s.ddraw.metal.as_mut() {
        r.set_world_shift(shift);
    }
    if let Some((first, last)) = s.log_objects.filter(|_| location) {
        if (first..=last).contains(&t.draws) {
            crate::testing::studies::log_objects(t.draws, tick);
        }
    }
    if s.log_camera {
        let ms = START.with(|s| s.elapsed().as_secs_f64() * 1000.0);
        let shown = t.shown.unwrap_or(now);
        // The camera's visible size and the map's size, which camera_move_to clamps the
        // position to (widescreen study), and the refresh's time (frame_time.rs).
        let (view_w, view_h) = (CAMERA.view_width().get(), CAMERA.view_height().get());
        let (map_w, map_h) = (CAMERA.map_width().get(), CAMERA.map_height().get());
        eprintln!(
            "gorky17: camera: draw {} ms {ms:.1} screen {screen} tick {tick} fraction {fraction:.3} camera {},{} shown {},{} zoom {zoom:.4} shown {:.4} view {view_w}x{view_h} map {map_w}x{map_h} exact {:.3},{:.3} {} refresh {:.1}",
            t.draws, now.0, now.1, shown.0, shown.1, t.zoom_shown.unwrap_or(zoom), exact.0, exact.1, t.source, s.frame_at.map_or(-1.0, |a| a.as_secs_f64() * 1000.0)
        );
    }
    if location {
        // The characters between ticks too (characters.rs).
        crate::game::motion::characters::before_draw(tick, fraction, !s.tick_characters);
        crate::game::motion::effects::before_draw(tick, fraction, !s.tick_effects);
        // The facing arrows' pulse by game time, not by frame (facing_arrows.rs).
        if !s.frame_arrows {
            crate::game::motion::facing_arrows::before_draw(tick, fraction);
        }
        // The side popups' and the level-up screen's slide (popup_slide.rs).
        if !s.original_popup_slide {
            crate::game::motion::popup_slide::before_draw(fraction);
        }
    }
    // The screen shake by game time, on top of the position shown (screen_shake.rs).
    if !s.frame_shake {
        crate::game::motion::screen_shake::before_draw(tick, fraction, location);
    }
    // With the camera in its place for the drawing.
    if location {
        crate::render::motion_blur::before_draw(tick, fraction, shift);
    }
    TRACK.with(|c| c.set(t));
}

/// After `draw_screen`'s original: the tick's position back, with its projection.
pub fn after_draw() {
    crate::game::motion::characters::after_draw();
    crate::game::motion::effects::after_draw();
    crate::game::motion::popup_slide::after_draw();
    let mut t = TRACK.with(Cell::get);
    // The shake's offset off first, so the position below is the one this file showed.
    let mut rebuild = crate::game::motion::screen_shake::after_draw();
    if let Some(unclamped) = t.unclamped.take() {
        CAMERA_UNCLAMPED.set(unclamped);
    }
    if let Some(shown) = t.zoom_shown.take() {
        if ZOOM.get() == shown {
            // The tick's zoom back, into the camera's scale too (without clamping its position).
            ZOOM.set(t.zoom_game);
            camera_set_scale(CAMERA, t.zoom_game, 0);
            rebuild = true;
        } else {
            t.cut_zoom(ZOOM.get());
        }
    }
    if let Some(shown) = t.shown.take() {
        if camera() == shown {
            set_camera(t.game);
            rebuild = true;
        } else {
            // The drawing moved the camera itself: keep that, and start again from it.
            t.game = camera();
            t.cut(t.game);
        }
    }
    if let Some(r) = crate::state().ddraw.metal.as_mut() {
        r.set_world_shift(None);
    }
    if rebuild {
        camera_build_projection();
    }
    TRACK.with(|c| c.set(t));
}

#[cfg(test)]
mod tests {
    use super::{Axis, EXACT_SLACK, Pan, Track, axis_within, blend, clamped, ease, exact_if, gently};

    #[test]
    fn blends_between_pixels() {
        // A steady move: a straight line.
        assert_eq!(blend((995.0, 54.0), (1000.0, 50.0), (1005.0, 50.0), 0.0), (1000.0, 50.0));
        assert_eq!(blend((995.0, 54.0), (1000.0, 50.0), (1005.0, 46.0), 0.5), (1002.5, 48.0));
        assert_eq!(blend((995.0, 50.0), (1000.0, 50.0), (1005.0, 50.0), 1.0), (1005.0, 50.0));
        assert_eq!((clamped(7.0), clamped(-1.0), clamped(f32::NAN)), (1.0, 0.0, 1.0));
    }

    #[test]
    fn a_standing_axis_is_exactly_its_pixel() {
        // At every fraction (the curve's weights put -62 at -62.00000000000001 at 3.6% of them).
        for q in 0..=1000 {
            let f = q as f64 / 1000.0;
            for p in [-62.0, -38.0, -107.0, 0.0, 549.0, 7.984] {
                assert_eq!(ease(p, p, p, f), p, "{p} at {f}");
                // A move that has just stopped there, too.
                assert_eq!(ease(p - 3.0, p, p, f), p, "{p} stopped, at {f}");
            }
        }
        assert_eq!(ease(-62.0, -62.0, -62.0, 0.00004f32 as f64), -62.0);
    }

    #[test]
    fn an_exact_position_lies_on_the_camera_s_pixel() {
        assert_eq!(exact_if((500.25, 10.75), (500, 10)), Some((500.25, 10.75)));
        // Truncated the other way by the game's arithmetic: kept on the camera's pixel.
        assert_eq!(exact_if((499.9999, 11.0), (500, 10)), Some((500.0, 11.0 - EXACT_SLACK)));
        // Elsewhere, or at 0 and below: none.
        assert_eq!(exact_if((501.5, 10.5), (500, 10)), None);
        assert_eq!(exact_if((-0.5, 10.5), (0, 10)), None);
    }

    #[test]
    fn the_speed_changes_smoothly_and_never_turns_back() {
        // A move slowing down by a fifth a tick, drawn at two frames a tick: every frame's step
        // is forward, and the steps change by at most half as much as along straight lines
        // (which keep the step for a tick, then drop it by a fifth).
        let ticks: Vec<f64> = (0..14).map(|k| 100.0 * (1.0 - 0.8f64.powi(k))).collect();
        let change = |eased: bool| {
            let xs: Vec<f64> = (2..ticks.len())
                .flat_map(|k| (1..=2).map(move |q| (k, q as f64 / 2.0)))
                .map(|(k, f)| if eased { ease(ticks[k - 2], ticks[k - 1], ticks[k], f) } else { ticks[k - 1] + (ticks[k] - ticks[k - 1]) * f })
                .collect();
            let steps: Vec<f64> = xs.windows(2).map(|w| w[1] - w[0]).collect();
            assert!(steps.iter().all(|&s| s > 0.0), "forward: {steps:?}");
            steps.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f64::max)
        };
        assert!(change(true) <= 0.5 * change(false) + 1e-9, "{} against {}", change(true), change(false));
        // A stop, a sudden slow-down and a turn stay within the last step.
        assert_eq!(ease(0.0, 10.0, 10.0, 0.5), 10.0);
        for q in 0..=8 {
            let f = q as f64 / 8.0;
            assert!((10.0..=11.0).contains(&ease(0.0, 10.0, 11.0, f)), "slow-down at {f}");
            assert!((8.0..=10.0).contains(&ease(0.0, 10.0, 8.0, f)), "turn at {f}");
        }
    }

    /// A move of `speed` pixels a tick from 5000 for 150 ticks, truncated as the movers do, with
    /// 20 still ticks before and 60 after: the meant positions and the tracker's.
    fn track(speed: f64) -> (Vec<f64>, Vec<f64>) {
        let meant: Vec<f64> = (0..230).map(|k| 5000.0 + speed * (k as f64 - 20.0).clamp(0.0, 150.0)).collect();
        let mut axis = Axis::at(5000);
        let mut last = 5000;
        let tracked = meant
            .iter()
            .map(|&m| {
                let n = m as i32;
                axis.tick(n, last, false, None, false);
                last = n;
                assert!(axis.pos >= n as f64 && axis.pos < n as f64 + 1.0, "{} outside pixel {n}", axis.pos);
                axis.pos
            })
            .collect();
        (meant, tracked)
    }

    #[test]
    fn slow_moves_go_at_an_even_speed() {
        // Whole pixels go 0 or 1 a tick (0.7 off the speed); the tracker stays within 0.15 of it
        // once it has caught up (a second in).
        for speed in [0.2, 0.3, 0.5, 0.89, 1.67] {
            let (_, tracked) = track(speed);
            for k in 60..165 {
                let step = tracked[k + 1] - tracked[k];
                assert!((step - speed).abs() < 0.15, "speed {speed}: step {step} at tick {k}");
            }
        }
    }

    #[test]
    fn a_camera_never_moves_back_or_on_its_own() {
        // Slow moves, and whole pixels a tick (edge scrolling), either way: still before the
        // move, never a step back during it or after its last pixel, and still once it has
        // ended (else the picture creeps up to a pixel off and back after the camera stopped).
        for speed in [0.2, 0.3, 0.89, 1.67, 23.0, -0.3, -0.89, -1.67, -23.0] {
            let (_, tracked) = track(speed);
            assert!(tracked[..=20].iter().all(|&x| x == 5000.0), "speed {speed}: moved before: {:?}", &tracked[..=20]);
            for k in 20..229 {
                let step = tracked[k + 1] - tracked[k];
                assert!(step * speed >= 0.0, "speed {speed}: step {step} back at tick {k}");
            }
            assert!(tracked[200..].iter().all(|&x| x == tracked[229]), "speed {speed}: moved after: {:?}", &tracked[200..]);
        }
    }

    #[test]
    fn an_exact_move_ends_where_it_was_meant() {
        let mut axis = Axis::at(500);
        for k in 1..=100 {
            let x = 500.0 + 0.3 * k as f64;
            axis.tick(x as i32, (x - 0.3) as i32, false, Some(x), false);
            assert_eq!(axis.pos, x);
        }
        for _ in 0..20 {
            axis.tick(530, 530, false, None, false);
            assert_eq!(axis.pos, 530.0);
        }
    }

    /// The zooms shown after each tick of a move from `from` to `to` in `ticks` even steps, as
    /// `zoom_step` makes them, with 3 still ticks after it.
    fn zooms(t: &mut Track, from: f32, to: f32, ticks: usize) -> Vec<f64> {
        let step = (to - from) / ticks as f32;
        (1..=ticks + 3)
            .map(|k| {
                let z = from + step * k as f32;
                t.step_zoom(if k >= ticks { to } else { z }, to, true);
                t.zoom[2]
            })
            .collect()
    }

    #[test]
    fn a_zoom_starts_and_stops_gently_in_the_same_time() {
        let mut t = Track::default();
        t.cut_zoom(1.0);
        let shown = zooms(&mut t, 1.0, 1.5, 15);
        let steps: Vec<f64> = std::iter::once(1.0).chain(shown.iter().copied()).collect::<Vec<_>>().windows(2).map(|w| w[1] - w[0]).collect();
        assert!(steps[..15].iter().all(|&s| s > 0.0), "forward: {steps:?}");
        assert!(steps[0] < 0.25 * steps[7] && steps[14] < 0.25 * steps[7], "gentle ends: {steps:?}");
        assert_eq!(shown[14..], [1.5; 4]);
        // Turned back halfway: on from the zoom shown, no jump.
        let mut t = Track::default();
        t.cut_zoom(1.0);
        t.step_zoom(1.1, 1.5, true);
        t.step_zoom(1.2, 1.5, true);
        let turned = t.zoom[2];
        let back = zooms(&mut t, 1.2, 1.0, 6);
        assert!(back[0] < turned && turned - back[0] < 0.05, "{turned} to {back:?}");
        assert_eq!(back[5..], [1.0; 4]);
        // Not eased: the game's.
        t.step_zoom(1.1, 1.5, false);
        assert_eq!(t.zoom[2] as f32, 1.1);
        assert_eq!((gently(0.0), gently(0.5), gently(1.0)), (0.0, 0.5, 1.0));
    }

    #[test]
    fn a_zoom_out_at_the_map_s_edge_goes_straight_to_its_end() {
        // The first cutscene at 854: from 1237 at 1.5 toward 1225, but the map lets the unzoomed
        // view go to 1146 only.
        let edge = |at: f64, zoom: f64| axis_within(at, 854, 2000.0, zoom, false);
        let to = edge(1225.0, 1.0);
        assert_eq!(to, 1146.0);
        let pan = Pan { lag: (1237.0 - to, 0.0), since: 0.0, dolly: Some((to, 0.0)), held: (1237.0, 0.0), game: (1237, 0) };
        let mut last = 1237.0;
        for k in 0..=100 {
            let done = k as f64 / 100.0;
            let x = pan.at((to, 0.0), done).0;
            // Never at the edge on the way, and as far on as the zoom.
            assert_eq!(edge(x, 1.5 - 0.5 * done), x, "at {done}");
            assert!(x <= last && (x - (1237.0 - 91.0 * done)).abs() < 1e-9);
            last = x;
        }
        assert_eq!(last, 1146.0);
    }

    #[test]
    fn the_view_stays_on_the_map_at_any_zoom() {
        // Unzoomed, 0 to the map's length less the view's; zoomed, as much more at both ends as
        // the zoom cuts off the view.
        assert_eq!((axis_within(-5.0, 854, 2000.0, 1.0, false), axis_within(1200.0, 854, 2000.0, 1.0, false)), (0.0, 1146.0));
        assert_eq!((axis_within(-300.0, 640, 2000.0, 2.0, false), axis_within(1600.0, 640, 2000.0, 2.0, false)), (-160.0, 1520.0));
        assert_eq!(axis_within(-40.0, 640, 2000.0, 2.0, false), -40.0);
        // On whole pixels, the game's truncated range.
        assert_eq!(axis_within(-300.0, 854, 2000.0, 1.5, true), -142.0);
        // A map shorter than the view: its beginning.
        assert_eq!(axis_within(20.0, 480, 400.0, 1.0, false), 0.0);
    }

    #[test]
    fn at_the_map_edge_the_whole_pixel() {
        let mut axis = Axis::at(500);
        axis.tick(501, 500, false, None, false);
        axis.tick(502, 501, true, None, false);
        assert_eq!(axis.pos, 502.0);
    }

    #[test]
    fn a_still_camera_settles_onto_its_pixel_for_the_original_look() {
        // A scroll of whole pixels a tick that stops: the tracker rests ahead of the pixel.
        let mut axis = Axis::at(500);
        for n in 501..=520 {
            axis.tick(n, n - 1, false, None, false);
        }
        for _ in 0..30 {
            axis.tick(520, 520, false, None, false);
        }
        assert!(axis.pos > 520.5, "{}", axis.pos);
        // The fade to the original's look: onto the whole pixel within 10 ticks, never past it.
        let mut last = axis.pos;
        for _ in 0..10 {
            axis.tick(520, 520, false, None, true);
            assert!(axis.pos <= last && axis.pos >= 520.0);
            last = axis.pos;
        }
        assert_eq!(axis.pos, 520.0);
    }
}

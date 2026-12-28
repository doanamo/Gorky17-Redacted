//! ground.rs: where the pixels of a location's painted background lie in the location, from its
//! depth picture: for what lies on the ground or moves over it (the clouds' shadows, clouds.rs;
//! the ground mist, mist.rs).
//!
//! **How** (`Runtime/Light.md`, "Cloud shadows"): a battle's picture is in perspective, and its
//! depths lie on a line with the distance, so the flat ground, most of the picture, gives the
//! camera (`fit`); a walking map's depths are heights over a flat map. Nothing in the game's data
//! says which a background is, nor the camera's pitch or a map's scale of heights: `PLACES` lists
//! them, from the backgrounds' `.cfg` files. The shaders' `location_place` takes a pixel to its
//! place with these numbers, and `Ground::place` does the same here.

use std::cell::RefCell;
use std::rc::Rc;

use crate::render::background_plane::{map_for_light, map_part};
use crate::render::zoom::View;

/// How a location's depths give places in it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    /// A battle: in perspective (`fit`), the camera looking down by this many degrees (from its
    /// place and target in the location's .cfg, `PITCH` where it has none: the ground alone
    /// doesn't tell it from the focal length).
    Battle(f32),
    /// A walking map (and one battle): heights, a vertical wall rising this many map pixels for each of the depth
    /// picture's steps.
    Walk(f32),
}

/// The pitch of a battle's camera where it is not known: about the others' mean.
const PITCH: f32 = 34.0;

/// The locations' backgrounds by name, with the numbers of
/// `Tools/Analysis/Scripts/BackgroundDepths.py`; three battles have no `.cfg` and take `PITCH`.
const PLACES: &[(&str, Kind)] = &[
    ("01__port_barge", Kind::Battle(48.0)),
    ("01__port_bulldozer", Kind::Battle(PITCH)),
    ("01__port_bulldozer2", Kind::Battle(29.2)),
    ("01__port_castlegate", Kind::Battle(PITCH)),
    ("01__port_citadel", Kind::Battle(39.2)),
    ("01__port_courtyard", Kind::Battle(31.4)),
    ("01__port_heavy", Kind::Walk(1.67)),
    ("01__port_park", Kind::Battle(26.0)),
    ("01__port_silos", Kind::Battle(37.1)),
    ("01__port_store", Kind::Battle(40.0)),
    ("01__port_trabant", Kind::Battle(PITCH)),
    ("01__port_truck", Kind::Battle(34.6)),
    ("01_port", Kind::Walk(1.56)),
    ("01_port_chief", Kind::Battle(8.2)),
    ("01_port_silos", Kind::Battle(26.0)),
    ("02__sewers_shogoth", Kind::Battle(37.4)),
    ("02_serwers", Kind::Walk(1.25)),
    ("03__museum_child", Kind::Battle(16.2)),
    ("03__museum_chopper", Kind::Battle(39.5)),
    ("03__museum_corner", Kind::Battle(47.3)),
    ("03__museum_fatman", Kind::Battle(25.0)),
    ("03__museum_guard", Kind::Battle(35.9)),
    ("03__museum_lumber", Kind::Battle(36.0)),
    ("03__museum_medusa'sdeath", Kind::Battle(25.7)),
    ("03__museum_monitor", Kind::Battle(44.6)),
    ("03__museum_monuments", Kind::Battle(37.0)),
    ("03__museum_orangecard", Kind::Battle(30.6)),
    ("03__museum_osdn", Kind::Battle(30.6)),
    ("03__museum_redcard", Kind::Battle(41.8)),
    ("03__museum_stairs", Kind::Battle(53.6)),
    ("03__museum_stinger", Kind::Battle(35.7)),
    ("03_museum", Kind::Walk(3.59)),
    ("03_museum_forgotten", Kind::Walk(2.70)),
    ("03_museum_observator", Kind::Walk(2.0)),
    ("03_museum_oldship", Kind::Walk(2.06)),
    ("04__city_backofvideoshop", Kind::Battle(37.8)),
    ("04__city_crossing", Kind::Battle(41.2)),
    ("04__city_factoryentrance", Kind::Battle(35.5)),
    ("04__city_highway", Kind::Battle(32.0)),
    ("04__city_hotelentrance", Kind::Battle(36.0)),
    ("04__city_hotelroof", Kind::Battle(27.9)),
    ("04__city_mfd", Kind::Battle(33.0)),
    ("04__city_passing", Kind::Battle(23.5)),
    ("04__city_streentotenenment", Kind::Battle(21.0)),
    ("04__city_trapatthetruck", Kind::Battle(29.4)),
    ("04__elevator_messiah", Kind::Battle(18.7)),
    ("04_city", Kind::Walk(3.10)),
    ("05__lab_generatorentrance", Kind::Battle(37.8)),
    ("05__lab_group3", Kind::Battle(34.0)),
    ("05__lab_incubus", Kind::Battle(36.0)),
    ("05__lab_lamare", Kind::Battle(44.2)),
    ("05__lab_rightlowercorner", Kind::Battle(36.0)),
    ("05__lab_thelastbattle", Kind::Battle(44.2)),
    ("05_laboratory", Kind::Walk(2.34)),
    ("05_laboratory_duty", Kind::Battle(20.6)),
    ("05_laboratory_reactor", Kind::Battle(51.4)),
];

/// The walking maps' camera looks down by 30 degrees (every such map's .cfg).
const WALK_PITCH: f32 = std::f32::consts::FRAC_PI_6;

/// The ground of a battle's picture: Z = `z0` + `height` / (sin + y cos), y the way down from the
/// picture's middle over the focal length `focal` (map pixels).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Ground {
    pub z0: f32,
    pub height: f32,
    pub focal: f32,
    pub pitch: f32,
    /// A walking map instead: how many map pixels a wall rises for a Z of 1.
    pub rise: f32,
}


/// The ground of the map the game holds now, with the map's key and size: worked out once per map.
#[derive(Clone, Copy, Debug)]
pub struct Found {
    pub key: u64,
    pub size: [f32; 2],
    pub ground: Ground,
    /// The Z between two neighbouring values of its depth picture.
    pub step: f32,
}

thread_local! {
    /// The background loaded now, if `PLACES` has it, and its ground once asked for.
    static NOW: RefCell<(Option<(&'static str, Kind)>, Option<Found>)> = const { RefCell::new((None, None)) };
}

/// A location's background was loaded (background_plane.rs).
pub fn background_loaded(name: &[u8]) {
    let place = PLACES.iter().find(|(n, _)| n.as_bytes().eq_ignore_ascii_case(name)).copied();
    NOW.with_borrow_mut(|now| *now = (place, None));
    FLOORS.with_borrow_mut(|f| *f = None);
}

/// A walking map's floors: for each map pixel the depth of the floor that what it shows stands
/// on (Runtime/Mist.md, "Where it lies"). A map's level ground lies at several depths (a hall and
/// its gallery, a quay and a walkway over it), and a wall's or a pillar's depths say how high over
/// its own floor it is only once that floor is known.
pub struct Floors {
    pub key: u64,
    pub width: usize,
    pub height: usize,
    pub depths: Vec<u16>,
}

impl Floors {
    /// The floor's depth at a map point (the nearest inside the map).
    pub fn at(&self, [x, y]: [f32; 2]) -> f32 {
        let (x, y) = ((x.max(0.0) as usize).min(self.width - 1), (y.max(0.0) as usize).min(self.height - 1));
        self.depths[y * self.width + x] as f32 / 65535.0
    }

    /// `ground` with the floor at a map point as its ground.
    pub fn ground(&self, ground: Ground, at: [f32; 2]) -> Ground {
        Ground { z0: self.at(at), ..ground }
    }
}

thread_local! {
    /// The floors of the map with this key, once asked for; None inside where it has none.
    static FLOORS: RefCell<Option<(u64, Option<Rc<Floors>>)>> = const { RefCell::new(None) };
}

/// How many depths a map's floors have at most, and how many of the depth picture's steps over a floor and
/// under it still lie on it (a slab, a kerb, a yard a little higher than the street, whose own depths too few
/// walk squares show to make a floor). Less under it: ground between two floors, a little under the higher,
/// stands on the lower.
const MOST_FLOORS: usize = 12;
const ON_FLOOR: f32 = 4.5;
const UNDER_FLOOR: f32 = 2.5;
/// How many of those steps the floor rises or falls from one walk square to the next at most.
const NEXT_SQUARE: f32 = 4.0;

/// The floors of the walking map the game holds now; None in a battle and where the game has no
/// walk grid to tell them by.
pub fn floors() -> Option<Rc<Floors>> {
    let found = now()?;
    if let Some((_, floors)) = FLOORS.with_borrow(|f| f.clone()).filter(|f| f.0 == found.key) {
        return floors;
    }
    let made = (found.ground.walk() && bridge::battle::BATTLE_RUNNING.get() == 0).then(|| {
        let started = std::time::Instant::now();
        let (width, height) = (found.size[0] as usize, found.size[1] as usize);
        let (_, depths) = map_part([0, 0, width, height]);
        let levels = walked(width, height, &depths, found.step);
        let floors = (!levels.is_empty()).then(|| floors_of(width, height, &depths, &levels, found.ground.rise / 65535.0, ON_FLOOR * found.step * 65535.0, UNDER_FLOOR * found.step * 65535.0));
        if crate::state().log_shadow {
            eprintln!("gorky17: ground: floors at {:?}, found in {:.1} ms", levels.iter().map(|&l| l as f32 / 65535.0).collect::<Vec<_>>(), started.elapsed().as_secs_f32() * 1000.0);
        }
        floors.map(|depths| Rc::new(Floors { key: found.key, width, height, depths }))
    }).flatten();
    FLOORS.with_borrow_mut(|f| *f = Some((found.key, made.clone())));
    made
}

/// The depths of the ground the game lets its characters walk on, the highest floor first: what
/// the map shows at the open squares of its walk grids. A square behind a wall or under a roof
/// shows that instead (a third of a hall's lie behind its arches, a street's behind its houses),
/// so the squares are gone through from the commonest depth on, square to open neighbour: one
/// that shows its neighbour's floor or deeper is seen, and its own depth is its floor (ground may
/// slope, or step down); one that shows something nearer is hidden and has its neighbour's. A
/// floor reached only by a step up from the commonest is taken for a roof.
fn walked(width: usize, height: usize, depths: &[u16], step: f32) -> Vec<u16> {
    use bridge::characters::{WALK_CELL_OPEN, WALK_SQUARE, walk_grids};
    let size = WALK_SQUARE.get();
    if !(1..=256).contains(&size) {
        return Vec::new();
    }
    let mut counts: std::collections::HashMap<u16, u32> = std::collections::HashMap::new();
    for grid in walk_grids() {
        let (columns, rows) = grid.size();
        if columns <= 0 || rows <= 0 || columns as usize > width / size as usize + 2 || rows as usize > height / size as usize + 2 {
            continue;
        }
        // What each open square shows; None for a closed one and one off the map.
        let shown: Vec<Option<u16>> = (0..rows).flat_map(|row| (0..columns).map(move |column| (column, row))).map(|(column, row)| {
            let open = grid.cell(column, row).is_some_and(|c| c.get() & WALK_CELL_OPEN == WALK_CELL_OPEN);
            let (x, y) = ((column * size + size / 2) as usize, (row * size + size / 2) as usize);
            (open && x < width && y < height).then(|| depths[y * width + x]).filter(|&d| d != u16::MAX)
        }).collect();
        open_floors(columns as usize, &shown, NEXT_SQUARE * step * 65535.0).into_iter().for_each(|d| *counts.entry(d).or_default() += 1);
    }
    let all: u32 = counts.values().sum();
    let mut levels: Vec<(u16, u32)> = counts.into_iter().filter(|&(_, n)| n >= (all / 100).max(3)).collect();
    levels.sort_by_key(|&(depth, n)| (std::cmp::Reverse(n), depth));
    levels.truncate(MOST_FLOORS);
    let mut levels: Vec<u16> = levels.into_iter().map(|l| l.0).collect();
    levels.sort_unstable();
    levels
}

/// The floors' depths at a walk grid's squares that show their floor (`walked`): `shown` is what
/// each open square shows, `columns` a row, and squares no more than `near` nearer than a
/// neighbour's floor show their own.
fn open_floors(columns: usize, shown: &[Option<u16>], near: f32) -> Vec<u16> {
    let mut counts: std::collections::HashMap<u16, u32> = std::collections::HashMap::new();
    shown.iter().flatten().for_each(|&d| *counts.entry(d).or_default() += 1);
    let Some(commonest) = counts.into_iter().max_by_key(|&(depth, n)| (n, depth)).map(|c| c.0) else { return Vec::new() };
    let mut floor: Vec<Option<u16>> = vec![None; shown.len()];
    let mut seen = Vec::new();
    let mut next = std::collections::VecDeque::new();
    // From every square at the commonest depth: the grid may be in parts.
    for (i, _) in shown.iter().enumerate().filter(|s| *s.1 == Some(commonest)) {
        floor[i] = Some(commonest);
        seen.push(commonest);
        next.push_back(i);
    }
    while let Some(i) = next.pop_front() {
        let here = floor[i].expect("set when queued");
        let (x, y) = (i % columns, i / columns);
        let around = [(x > 0).then(|| i - 1), (x + 1 < columns).then(|| i + 1), (y > 0).then(|| i - columns), (i + columns < shown.len()).then(|| i + columns)];
        for j in around.into_iter().flatten() {
            let Some(shows) = shown[j].filter(|_| floor[j].is_none()) else { continue };
            // Nothing hides a floor from behind: what is shown deeper than the neighbour's floor is
            // a lower floor (a room cut open in a terrace, a step down at its door).
            let is_floor = shows as f32 - here as f32 >= -near;
            floor[j] = Some(if is_floor { shows } else { here });
            if is_floor {
                seen.push(shows);
            }
            next.push_back(j);
        }
    }
    seen
}

/// For each pixel of a map of heights the depth of the floor under it: of `levels` (the highest
/// first) the first not above it that the picture shows at its foot. A point `d` nearer than a
/// floor is `d * rise` pixels up the picture from its foot. A wall passes every height on its way
/// down, so the picture has the floor's depth at that foot whether the floor is there or not: it
/// is the floor only if the picture is no deeper a few pixels further down, where a wall has left
/// that depth (a pillar that rises from the hall past the gallery stands on the hall). `near`: how
/// much nearer than a floor still lies on it, `under`: how much deeper. A floor's last few pixels before its rim
/// pass for a wall, and what has its foot hidden stands on the lowest floor.
fn floors_of(width: usize, height: usize, depths: &[u16], levels: &[u16], rise: f32, near: f32, under: f32) -> Vec<u16> {
    let lowest = *levels.last().expect("a floor");
    let mut floors = vec![lowest; width * height];
    for y in 0..height {
        for x in 0..width {
            let depth = depths[y * width + x];
            if depth == u16::MAX {
                continue;
            }
            // Whether `level` is there at the foot of this point, `over` above it.
            let on = |level: u16, over: f32| {
                let foot = y + (over.max(0.0) * rise).round() as usize;
                foot >= height || {
                    let off = level as f32 - depths[foot * width + x] as f32;
                    let further = foot + ((near + off) * rise).ceil().max(0.0) as usize + 2;
                    off.abs() <= near && (further >= height || depths[further * width + x] == u16::MAX || depths[further * width + x] as f32 <= level as f32 + near)
                }
            };
            // The floor it lies on: the nearest in depth (ground that slopes a little has a floor
            // at every step). Else the first below it that it stands on.
            let over = |level: u16| level as f32 - depth as f32;
            let lies = levels.iter().copied().filter(|&l| (-under..=near).contains(&over(l)) && on(l, over(l))).min_by(|&a, &b| over(a).abs().total_cmp(&over(b).abs()));
            if let Some(level) = lies.or_else(|| levels.iter().copied().find(|&l| over(l) > near && on(l, over(l)))) {
                floors[y * width + x] = level;
            }
        }
    }
    floors
}

/// The loaded background's name as `PLACES` has it.
#[cfg(test)]
pub fn name() -> Option<&'static str> {
    NOW.with_borrow(|now| now.0.map(|p| p.0))
}

/// The ground of the map the game holds now; None for a background `PLACES` doesn't have.
pub fn now() -> Option<Found> {
    let (key, width, height) = map_for_light()?;
    NOW.with_borrow_mut(|now| {
        let (name, kind) = now.0?;
        if now.1.is_none_or(|f| f.key != key) {
            let started = std::time::Instant::now();
            // Some 6000 points over the map, a row at a time: a large map's copy is tens of megabytes.
            let every = (width * height / 6000).isqrt().max(1);
            let mut depths = Vec::new();
            for y in (0..height).step_by(every) {
                let (_, z) = map_part([0, y, width, y + 1]);
                depths.extend((0..width).step_by(every).map(|x| ([x as f32, y as f32], z[x])).filter(|&(_, z)| z != u16::MAX));
            }
            let step = depth_step(&depths);
            let (ground, on) = match kind {
                Kind::Battle(pitch) => fit(&depths, [width as f32, height as f32], step, pitch.to_radians()),
                Kind::Walk(rise) => (Ground { z0: 0.5, rise: rise / step, pitch: WALK_PITCH, ..Ground::default() }, 1.0),
            };
            if crate::state().log_shadow {
                eprintln!("gorky17: ground: {name} {ground:?} on the ground {on:.2} depth step {step:.6}, found in {:.1} ms", started.elapsed().as_secs_f32() * 1000.0);
            }
            now.1 = Some(Found { key, size: [width as f32, height as f32], ground, step });
        }
        now.1
    })
}

impl Ground {
    /// A walking map's, not a picture in perspective.
    pub fn walk(&self) -> bool {
        self.rise > 0.0
    }

    /// The width of a 640-pixel picture at the ground, in the units of `place`: what the patterns
    /// over a location are counted in.
    pub fn unit(&self) -> f32 {
        if self.walk() { 640.0 } else { 640.0 / self.focal.max(1.0) * self.height / self.pitch.sin().max(0.1) }
    }

    /// How high `pixels` game pixels of something upright in the picture's middle reach, in the
    /// units of `place`.
    pub fn tall(&self, pixels: f32) -> f32 {
        if self.walk() { pixels / self.pitch.cos() } else { pixels * self.height / (self.pitch.sin().max(0.1) * self.focal.max(1.0) * self.pitch.cos()) }
    }

    /// How much higher a point one step of the depth picture nearer lies.
    pub fn step_up(&self, step: f32) -> f32 {
        if self.walk() { step * self.rise / self.pitch.cos() } else { step * self.pitch.sin() }
    }

    /// The place in the location of what is seen at screen point `at` (game pixels) with depth `z`,
    /// on a map `size` large: across and away over the ground, and its height over it (the
    /// shaders' `location_place`).
    pub fn place(&self, view: View, size: [f32; 2], at: [f32; 2], z: f32) -> [f32; 3] {
        self.place_on_map(size, view.map_point(at), z)
    }

    /// The same of what the map shows at its point `[x, y]`.
    pub fn place_on_map(&self, size: [f32; 2], [x, y]: [f32; 2], z: f32) -> [f32; 3] {
        if self.walk() {
            let risen = (self.z0 - z) * self.rise;
            return [x, -(y + risen) / self.pitch.sin(), risen / self.pitch.cos()];
        }
        let (sin, cos) = self.pitch.sin_cos();
        let p = [(x - 0.5 * size[0]) / self.focal, (y - 0.5 * size[1]) / self.focal];
        let away = (z - self.z0).max(1e-4);
        [p[0] * away, away * (cos - p[1] * sin), self.height - away * (sin + p[1] * cos)]
    }

    /// Where a place in the location is on the map, and its depth there (`place_on_map` the other way), in
    /// a battle; None in a walk, and for what lies behind the camera.
    pub fn on_map(&self, size: [f32; 2], [x, y, up]: [f32; 3]) -> Option<([f32; 2], f32)> {
        let (sin, cos) = self.pitch.sin_cos();
        let below = self.height - up;
        let away = y * cos + below * sin;
        if self.walk() || !(away > 1e-4) {
            return None;
        }
        Some(([x / away * self.focal + 0.5 * size[0], (below * cos - y * sin) / away * self.focal + 0.5 * size[1]], self.z0 + away))
    }

    /// The depth the ground has where it is seen at screen point `at` (game pixels).
    pub fn depth(&self, view: View, size: [f32; 2], at: [f32; 2]) -> f32 {
        if self.walk() {
            return self.z0;
        }
        let y = (view.map_point(at)[1] - 0.5 * size[1]) / self.focal;
        self.z0 + self.height / (self.pitch.sin() + y * self.pitch.cos()).max(1e-3)
    }

    /// The place on the ground of what is seen at map point `at`, as if nothing stood before it.
    pub fn on_ground(&self, size: [f32; 2], at: [f32; 2]) -> [f32; 2] {
        let z = if self.walk() { self.z0 } else { self.z0 + self.height / (self.pitch.sin() + (at[1] - 0.5 * size[1]) / self.focal * self.pitch.cos()).max(1e-3) };
        let [x, y, _] = self.place_on_map(size, at, z);
        [x, y]
    }

    /// The ground `up` higher (in the units of `place`), as the ground of the same picture.
    pub fn raised(&self, up: f32) -> Ground {
        if self.walk() { Ground { z0: self.z0 - up * self.pitch.cos() / self.rise, ..*self } } else { Ground { height: self.height - up, ..*self } }
    }

    /// The map point of the ground under `place` (its first two numbers).
    pub fn below(&self, size: [f32; 2], place: [f32; 2]) -> [f32; 2] {
        if self.walk() {
            return [place[0], -place[1] * self.pitch.sin()];
        }
        let (sin, cos) = self.pitch.sin_cos();
        let r = place[1] / self.height;
        let y = (cos - r * sin) / (r * cos + sin).max(1e-3);
        [place[0] * (sin + y * cos) / self.height * self.focal + 0.5 * size[0], y * self.focal + 0.5 * size[1]]
    }
}

/// The Z between two neighbouring values of the depth picture, which has 8 bits.
fn depth_step(depths: &[([f32; 2], u16)]) -> f32 {
    let mut values: Vec<u16> = depths.iter().map(|d| d.1).collect();
    values.sort_unstable();
    values.dedup();
    let gaps: Vec<f32> = values.windows(2).map(|w| (w[1] - w[0]) as f32).filter(|&g| g > 8.0).collect();
    let least = gaps.iter().copied().fold(f32::MAX, f32::min);
    let (sum, n) = gaps.iter().filter(|&&g| g < least * 1.5).fold((0.0, 0.0), |(s, n), g| (s + g, n + 1.0));
    if n > 0.0 { sum / n / 65535.0 } else { 1.0 / 256.0 }
}

/// The ground of a picture in perspective, and the share of the points on it: for each focal
/// length the ground's Z lies on a line with 1 / (sin + y cos), so two points give one, and
/// the line with the most points within a depth step wins.
fn fit(depths: &[([f32; 2], u16)], size: [f32; 2], step: f32, pitch: f32) -> (Ground, f32) {
    // The top of a picture is walls and what lies far away.
    let points: Vec<(f32, f32)> = depths.iter().filter(|(p, _)| p[1] > size[1] / 6.0).map(|&(p, z)| (p[1] - size[1] / 2.0, z as f32 / 65535.0)).collect();
    let mut best = (Ground { z0: 0.0, height: 0.5, focal: size[0] * 2.0, pitch, rise: 0.0 }, 0);
    if points.len() < 16 {
        return (best.0, 0.0);
    }
    let mut seed = 1u32;
    let mut pick = || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 8) as usize % points.len()
    };
    let mut line = vec![0.0f32; points.len()];
    // Up to a picture seen from so far that it is hardly in perspective.
    for focal in (0..16).map(|i| 0.6 * 1.17f32.powi(i) * size[0]) {
        line.iter_mut().zip(&points).for_each(|(u, p)| *u = 1.0 / (pitch.sin() + p.0 / focal * pitch.cos()));
        if line.iter().any(|&u| u <= 0.0) {
            continue;
        }
        for _ in 0..80 {
            let (a, b) = (pick(), pick());
            if (line[a] - line[b]).abs() < 0.03 {
                continue;
            }
            let height = (points[a].1 - points[b].1) / (line[a] - line[b]);
            if height <= 0.0 {
                continue;
            }
            let z0 = points[a].1 - height * line[a];
            let on = line.iter().zip(&points).filter(|(u, p)| (z0 + height * **u - p.1).abs() < 1.2 * step).count();
            if on > best.1 {
                best = (Ground { z0, height, focal, pitch, rise: 0.0 }, on);
            }
        }
    }
    (best.0, best.1 as f32 / points.len() as f32)
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_roof_over_walk_squares_is_no_floor() {
        // A row of squares: a floor that slopes down a little, a roof before four of them, the
        // floor again, a lower floor, and a closed square.
        let shown = [Some(5000), Some(5000), Some(5000), Some(5000), Some(5000), Some(5100), Some(1000), Some(1000), Some(1000), Some(1000), Some(5200), Some(9000), Some(9000), None, Some(1000)];
        let mut floors = open_floors(shown.len(), &shown, 250.0);
        floors.sort_unstable();
        assert_eq!(floors, [5000, 5000, 5000, 5000, 5000, 5100, 5200, 9000, 9000]);
    }

    #[test]
    fn a_pillar_stands_on_the_hall_and_a_railing_on_the_gallery() {
        // One column, a step of the depths 100 and a wall rising 2 pixels a step: a gallery (depth
        // 1000) over rows 20..40, the hall (3000, 40 pixels below it) from row 40 on.
        let (rise, near) = (2.0 / 100.0, 250.0);
        let mut depths = vec![u16::MAX; 100];
        (20..40).for_each(|y| depths[y] = 1000);
        (40..100).for_each(|y| depths[y] = 3000);
        // A railing on the gallery, 10 pixels high, its foot at row 30.
        (20..30).for_each(|y| depths[y] = 1000 - (30 - y as u16) * 50);
        let floors = floors_of(1, 100, &depths, &[1000, 3000], rise, near, near);
        // But for its rim, which passes for a wall.
        assert!((20..33).all(|y| floors[y] == 1000) && floors[39] == 3000, "{:?}", &floors[20..40]);
        assert!((40..100).all(|y| floors[y] == 3000));
        // A pillar from the hall's row 90 up past the gallery's height, before the gallery.
        (35..90).for_each(|y| depths[y] = 3000 - (90 - y as u16) * 50);
        let floors = floors_of(1, 100, &depths, &[1000, 3000], rise, near, near);
        assert!((35..100).all(|y| floors[y] == 3000), "{:?}", &floors[35..100]);
        // A pit under the hall has the hall's floor too.
        depths[95] = 9000;
        assert_eq!(floors_of(1, 100, &depths, &[1000, 3000], rise, near, near)[95], 3000);
    }

    #[test]
    fn a_yard_a_little_over_the_street_lies_on_it() {
        // One column, a step of the depths 100: a yard (depth 2600, no floor of its own) over rows
        // 10..50, four steps over the street (3000) below it, and ground four steps under the
        // street (3400) from row 80 on, over a lower floor (3800).
        let (rise, near, under) = (2.0 / 100.0, 450.0, 250.0);
        let mut depths = vec![3000; 100];
        (10..50).for_each(|y| depths[y] = 2600);
        (80..100).for_each(|y| depths[y] = 3400);
        let floors = floors_of(1, 100, &depths, &[3000, 3800], rise, near, under);
        assert!((10..80).all(|y| floors[y] == 3000), "{:?}", &floors[10..80]);
        // Ground that far under a floor stands on the one below.
        assert!((80..100).all(|y| floors[y] == 3800), "{:?}", &floors[80..100]);
    }

    #[test]
    fn the_ground_is_found_among_other_things() {
        let true_one = Ground { z0: 0.2, height: 0.3, focal: 1500.0, pitch: 37f32.to_radians(), rise: 0.0 };
        let size = [1000.0, 800.0];
        let depths: Vec<_> = (0..5000)
            .map(|i| {
                let p = [(i % 100) as f32 * 10.0, (i / 100) as f32 * 16.0];
                let ground = true_one.z0 + true_one.height / (true_one.pitch.sin() + (p[1] - 400.0) / 1500.0 * true_one.pitch.cos());
                // A wall over the left third.
                let z = if p[0] < 300.0 { 0.55 } else { ground };
                (p, ((z * 256.0).round() * 255.0) as u16)
            })
            .collect();
        let (found, on) = fit(&depths, size, depth_step(&depths), true_one.pitch);
        assert!(on > 0.6, "{found:?} {on}");
        for y in [-250.0, 0.0, 350.0] {
            let z = |g: &Ground| g.z0 + g.height / (g.pitch.sin() + y / g.focal * g.pitch.cos());
            assert!((z(&found) - z(&true_one)).abs() < 0.01, "{found:?} at {y}");
        }
    }


    #[test]
    fn no_location_is_listed_twice() {
        for (i, (name, _)) in PLACES.iter().enumerate() {
            assert!(PLACES[i + 1..].iter().all(|(n, _)| n != name), "{name}");
        }
    }

    #[test]
    fn a_place_on_the_ground_is_found_again() {
        let view = View { camera: [40, 10], centre: [320.0, 240.0], zoom: 1.0 };
        let size = [800.0, 600.0];
        for ground in [Ground { z0: 0.1, height: 0.3, focal: 1500.0, pitch: 0.6, rise: 0.0 }, Ground { z0: 0.5, rise: 400.0, pitch: WALK_PITCH, ..Ground::default() }] {
            // A point of the ground itself, and one straight above it.
            let at = [200.0, 300.0];
            let [x, y] = view.map_point(at);
            let z = if ground.walk() { ground.z0 } else { ground.z0 + ground.height / (ground.pitch.sin() + (y - 300.0) / ground.focal * ground.pitch.cos()) };
            let place = ground.place(view, size, at, z);
            assert!(place[2].abs() < 1e-4, "{place:?}");
            let below = ground.below(size, [place[0], place[1]]);
            assert!((below[0] - x).abs() < 0.01 && (below[1] - y).abs() < 0.01, "{below:?}");
        }
    }
}

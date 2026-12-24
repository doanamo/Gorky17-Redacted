//! party_level.rs: companions follow the leader up and down between a location's levels.
//!
//! **The original** (`Runtime/Widescreen.md`, "The party on two levels"): a location with two levels has a
//! walk grid for each, and a character changes grids only by stepping into one of the
//! location's change regions. The party's walk picks the companions' squares on the leader's
//! grid, then sends each there on its own: a companion left on the other level walks to the
//! place below (or above) the leader and stays on its level.
//!
//! **The hooks** (hooks.rs): `test_actor_map_change` tells the regions and the grid each leads
//! to. After the party's walk (`walk_to_point`), a companion on another grid than the leader is
//! sent to the change region with the shortest way over both grids instead, and once there
//! (`character_update`) on to its square. Off: `--no-party-follows-levels`.

use std::cell::RefCell;
use std::collections::VecDeque;

use bridge::characters::{Character, WALK_CELL_OPEN, WALK_SQUARE, WalkGrid, WalkLink, WalkRegion, character_walk_to, walk_to_point};
use bridge::heroes::ACTIVE_HERO;
use bridge::script::ScriptArgs;

/// The angle that asks a walk for no turn at its end (-1.0).
const NO_TURN: u32 = 0xbf80_0000;
/// How many ticks a companion standing at the end of its way waits for the location's script to
/// change its grid.
const PATIENCE: u32 = 30;
/// How far from a blocked target the game's own path takes an open square instead.
const NEAR: i32 = 5;
/// More objects than any location holds.
const MOST_OBJECTS: usize = 100_000;

type Square = (i32, i32);

/// A companion on its way to a change region.
struct Follower {
    character: Character,
    /// The grid it changes to, and its target there (map pixels).
    area: u32,
    target: Square,
    /// The ticks it has stood still.
    idle: u32,
}

#[derive(Default)]
struct State {
    /// The location's change regions: name and the grid each leads to.
    changes: Vec<(Vec<u8>, u32)>,
    followers: Vec<Follower>,
    /// While the party's walk runs: the walks held back (character, target in map pixels).
    held: Option<Vec<(Character, Square)>>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::default();
}

/// A location starts: its regions are its own.
pub fn location_started() {
    STATE.with(|s| *s.borrow_mut() = State::default());
}

/// The script command TestActorMapChange(region, grid), which locations run on every update.
pub fn change_tested(args: ScriptArgs) {
    let (Some(name), Some(area)) = (args.arg(0).string(), args.arg(1).integer()) else { return };
    let name = name.to_bytes();
    STATE.with(|s| {
        let changes = &mut s.borrow_mut().changes;
        if !changes.iter().any(|c| c.0 == name && c.1 == area) {
            changes.push((name, area));
        }
    });
}

/// A walk is ordered (`character_walk_path`): true when it is held back, as the party's walk
/// sends a companion on another grid than the leader (once started, it would refuse the way
/// round). Any other, such as a script's, replaces a follower's way.
pub fn walk_held(this: Character, x: i32, y: i32) -> bool {
    let away = ACTIVE_HERO.get().is_some_and(|h| h.character().walk_area().get() != this.walk_area().get());
    STATE.with(|s| {
        let s = &mut *s.borrow_mut();
        s.followers.retain(|f| f.character != this);
        match &mut s.held {
            Some(held) if away => {
                held.push((this, (x, y)));
                true
            }
            _ => false,
        }
    })
}

/// The party's walk to a map point: the original's, then the companions on another level.
pub fn party_walk(x: i32, y: i32, angle: u32) -> u32 {
    if !crate::state().party_follows_levels {
        return walk_to_point::original(x, y, angle);
    }
    STATE.with(|s| s.borrow_mut().held = Some(Vec::new()));
    let walks = walk_to_point::original(x, y, angle);
    let held = STATE.with(|s| s.borrow_mut().held.take()).unwrap_or_default();
    if walks == 0 {
        return walks;
    }
    STATE.with(|s| s.borrow_mut().followers.clear());
    let Some(leader) = ACTIVE_HERO.get().map(|h| h.character()) else { return walks };
    let area = leader.walk_area().get();
    for hero in bridge::world::objects(MOST_OBJECTS).filter_map(|o| o.as_hero()) {
        let this = hero.character();
        let in_party = hero.object().enabled().get() != 0 && hero.party_flag().get().is_some_and(|f| f.get() == 0);
        if !in_party || this == leader || this.walk_area().get() == area {
            continue;
        }
        // The square the original chose on the leader's grid; one it left standing, as near
        // enough on the map, goes to the place above or below it, or to the leader's target.
        let ordered = held.iter().rev().find(|o| o.0 == this).map(|o| o.1);
        let targets = [ordered.or_else(|| this.map_point()), Some((x, y))];
        let sent = targets.into_iter().flatten().any(|target| {
            if let Some(way) = way_between(this, leader, target)
                && character_walk_to(this, way.0, way.1, NO_TURN, 0) != 0
            {
                eprintln!("gorky17: party levels: {} walks by {},{} to grid {area}", hero.name_text(), way.0, way.1);
                STATE.with(|s| s.borrow_mut().followers.push(Follower { character: this, area, target, idle: 0 }));
                return true;
            }
            false
        });
        // No way to the leader's level: the original's walk.
        if !sent && let Some((x, y)) = ordered {
            character_walk_to(this, x, y, NO_TURN, 0);
        }
    }
    walks
}

/// A character's tick: a follower whose grid has changed goes on to its target.
pub fn character_tick(this: Character) {
    let Some((area, target)) = STATE.with(|s| s.borrow().followers.iter().find(|f| f.character == this).map(|f| (f.area, f.target))) else {
        return;
    };
    if this.walk_area().get() == area {
        // Refused while its square is blocked on the new grid: again once its step is done. The
        // order ends its following (`walk_held`), so a refused one is put back.
        if character_walk_to(this, target.0, target.1, NO_TURN, 0) != 0 {
            return;
        }
        STATE.with(|s| {
            let followers = &mut s.borrow_mut().followers;
            if !followers.iter().any(|f| f.character == this) {
                followers.push(Follower { character: this, area, target, idle: 0 });
            }
        });
    }
    let stands = this.stands();
    STATE.with(|s| {
        s.borrow_mut().followers.retain_mut(|f| {
            if f.character == this && stands {
                f.idle += 1;
            }
            f.character != this || f.idle < PATIENCE
        });
    });
}

/// The map point in a change region by which `this` gets to `target` on the leader's grid with
/// the fewest squares; None when no region leads there.
fn way_between(this: Character, leader: Character, target: Square) -> Option<Square> {
    let size = WALK_SQUARE.get();
    if size <= 0 {
        return None;
    }
    let (own, other, area) = (Squares::of(this.walk_grid()?), Squares::of(leader.walk_grid()?), leader.walk_area().get());
    let at = this.map_point()?;
    let there = other.open_near((target.0 / size, target.1 / size))?;
    let (from, to) = (own.distances((at.0 / size, at.1 / size)), other.distances(there));
    let names = STATE.with(|s| s.borrow().changes.iter().filter(|c| c.1 == area).map(|c| c.0.clone()).collect::<Vec<_>>());
    let regions: Vec<_> = names.iter().filter_map(|name| WalkRegion::find(name)).collect();
    // A walk ends up to a step short of its point, so a square at a region's edge can leave it
    // outside: one with its neighbours in the region too comes first, however far.
    let mut best: Option<((bool, u32), Square)> = None;
    for (i, (a, b)) in from.iter().zip(&to).enumerate() {
        let (Some(a), Some(b)) = (a, b) else { continue };
        let (x, y) = own.middle(i, size);
        let better = |rank| best.is_none_or(|(least, _)| rank < least);
        if !better((false, a + b)) {
            continue;
        }
        let Some(region) = regions.iter().find(|r| r.contains(x, y)) else { continue };
        let inside = [(-size, 0), (size, 0), (0, -size), (0, size)].iter().all(|(dx, dy)| region.contains(x + dx, y + dy));
        if better((!inside, a + b)) {
            best = Some(((!inside, a + b), (x, y)));
        }
    }
    best.map(|(_, point)| point)
}

/// A walk grid's open squares and links (ladders, stairs), without its border.
struct Squares {
    columns: i32,
    rows: i32,
    open: Vec<bool>,
    links: Vec<(Square, Square)>,
}

impl Squares {
    fn of(grid: WalkGrid) -> Squares {
        let (columns, rows) = grid.size();
        let mut open = Vec::with_capacity((columns * rows) as usize);
        for y in 0..rows {
            open.extend((0..columns).map(|x| grid.cell(x, y).is_some_and(|c| c.get() & WALK_CELL_OPEN == WALK_CELL_OPEN)));
        }
        let links = bridge::characters::walk_links().filter(|l| l.enabled().get() != 0).map(WalkLink::ends).collect();
        Squares { columns, rows, open, links }
    }

    fn index(&self, (x, y): Square) -> Option<usize> {
        ((0..self.columns).contains(&x) && (0..self.rows).contains(&y)).then(|| (y * self.columns + x) as usize)
    }

    fn is_open(&self, square: Square) -> bool {
        self.index(square).is_some_and(|i| self.open[i])
    }

    /// The middle of the square with this index, in map pixels.
    fn middle(&self, index: usize, size: i32) -> Square {
        let (x, y) = (index as i32 % self.columns, index as i32 / self.columns);
        (x * size + size / 2, y * size + size / 2)
    }

    /// The open square nearest to one, as the game's path takes it.
    fn open_near(&self, (x, y): Square) -> Option<Square> {
        let around = (-NEAR..=NEAR).flat_map(|dy| (-NEAR..=NEAR).map(move |dx| (dx, dy)));
        around.filter(|(dx, dy)| self.is_open((x + dx, y + dy))).min_by_key(|(dx, dy)| dx * dx + dy * dy).map(|(dx, dy)| (x + dx, y + dy))
    }

    /// The fewest squares from `start` to each square, over the eight neighbours and the links,
    /// as the game's path goes; None where it can't.
    fn distances(&self, start: Square) -> Vec<Option<u32>> {
        let mut distances = vec![None; self.open.len()];
        let mut next = VecDeque::new();
        if let Some(i) = self.index(start).filter(|&i| self.open[i]) {
            distances[i] = Some(0);
            next.push_back((start, 0));
        }
        while let Some(((x, y), steps)) = next.pop_front() {
            let neighbours = (-1..=1).flat_map(|dy| (-1..=1).map(move |dx| (x + dx, y + dy)));
            let links = self.links.iter().filter_map(|&(a, b)| if a == (x, y) { Some(b) } else { (b == (x, y)).then_some(a) });
            for square in neighbours.chain(links) {
                if let Some(i) = self.index(square).filter(|&i| self.open[i] && distances[i].is_none()) {
                    distances[i] = Some(steps + 1);
                    next.push_back((square, steps + 1));
                }
            }
        }
        distances
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn squares(rows: &[&str], links: Vec<(Square, Square)>) -> Squares {
        let open = rows.iter().flat_map(|r| r.bytes().map(|b| b == b'#')).collect();
        Squares { columns: rows[0].len() as i32, rows: rows.len() as i32, open, links }
    }

    #[test]
    fn distances_go_round_walls_and_over_links() {
        let walled = squares(&["#.#", "#.#", "###"], Vec::new());
        assert_eq!(walled.distances((0, 0))[2], Some(4));
        let split = ["#.#", "#.#"];
        assert_eq!(squares(&split, Vec::new()).distances((0, 0))[2], None);
        assert_eq!(squares(&split, vec![((2, 1), (0, 1))]).distances((0, 0))[2], Some(3));
        assert!(walled.distances((1, 0)).iter().all(Option::is_none));
    }

    #[test]
    fn a_blocked_target_takes_the_nearest_open_square() {
        let grid = squares(&["#..", "..#"], Vec::new());
        assert_eq!(grid.open_near((2, 0)), Some((2, 1)));
        assert_eq!(grid.open_near((0, 0)), Some((0, 0)));
        assert_eq!(squares(&["..."], Vec::new()).open_near((0, 0)), None);
    }
}

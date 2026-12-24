//! walk_corners.rs: a walk round a blocked corner no longer gets stuck.
//!
//! **The original** (`Runtime/Widescreen.md`, "Walking round blocked corners"): a walk step that would enter
//! a blocked square goes along its edge instead, into the open square beside it nearer to the
//! step's point: left or right, else above or below. For a point in the square's lower half it
//! looks at the square above and then moves to the one below, so an open square below is missed
//! unless the one above is open too, and the step is refused on every tick until the walk ends.
//!
//! **The hook** (around `character_walk_step`, hooks.rs): when the next step leads into the lower
//! half of a blocked square with the one below open, the square above counts as open during the
//! original's step, so its look finds the way it then takes. Off: `--no-fix-corner-walking`.

use bridge::characters::{Character, WALK_CELL_OPEN, WALK_SQUARE, character_walk_step};

/// One tick of the character's walk step.
pub fn step(this: Character) -> u32 {
    let Some((above, flags)) = misread_square(this) else {
        return character_walk_step::original(this);
    };
    above.set(flags | WALK_CELL_OPEN);
    let done = character_walk_step::original(this);
    above.set(flags);
    done
}

/// The blocked square the original would look at instead of the open one below the next step's
/// square, and its flags; None when the step doesn't go wrong.
fn misread_square(this: Character) -> Option<(bridge::Var<u32>, u32)> {
    if !crate::state().fix_corner_walking {
        return None;
    }
    let (grid, size) = (this.walk_grid()?, WALK_SQUARE.get());
    let (x, y) = this.next_walk_point()?;
    if size <= 0 || x < 0 || y < 0 || !lower_half(y, size) {
        return None;
    }
    let (column, row) = (x / size, y / size);
    let open = |flags: u32| flags & WALK_CELL_OPEN == WALK_CELL_OPEN;
    let above = grid.cell(column, row - 1)?;
    let flags = above.get();
    (!open(grid.cell(column, row)?.get()) && open(grid.cell(column, row + 1)?.get()) && !open(flags)).then_some((above, flags))
}

/// Whether a map row lies in its square's lower half, as the original splits it.
fn lower_half(y: i32, size: i32) -> bool {
    y % size >= size / 2
}

//! flame.rs: the flame over a burning character doesn't burn on the characters in front of it.
//!
//! **The original:** a burning character's status draw (`character_status_draw`, f_004dc700) lays
//! the "Flame" sprite over it: one upright quad as large as its screen rectangle, all of it at the
//! nearest depth of its model, so the flame covers the whole body. Where the body reaches past
//! another character (an arm, a claw), the quad stands in the middle of that character: what is
//! nearer than the claw's tip hides the flame and the rest burns, cut off along a hard line.
//! No other single depth is right: farther back, the burning body's own limbs stick out of the flame.
//!
//! **How:** the flame's draw is marked (`draw`), and at each of its pixels the renderer looks up which
//! body is nearest there, in the texture the rim light uses (`Renderer::draw_outlines`, kept up for
//! this also without a rim light), and `sides` says what becomes of the flame on each body:
//! - on a fighter or obstacle standing in front of the burning one (lower on the map, by the
//!   feet): none, faded over the outline's pixel;
//! - on the burning one and those behind it: all of it, whatever their depths;
//! - elsewhere (scenery, animated scenery, items): by the quad's depth, as the original.
//!
//! Metal only, not in the original's look. A body fading out isn't in the texture and meets the
//! flame as in the original. `--no-flame-behind-characters` turns this off (the original).

use bridge::characters::Character;
use bridge::world::WorldObject;
use std::cell::Cell;

thread_local! {
    /// The character whose status is drawn (`status`).
    static OWNER: Cell<Option<Character>> = const { Cell::new(None) };
    /// The burning character while its flame's quad is drawn (`draw`).
    static BURNING: Cell<Option<Character>> = const { Cell::new(None) };
}

/// Around a character's status draw: whose flame it may draw.
pub fn status<R>(this: Character, draw: impl FnOnce() -> R) -> R {
    OWNER.set(Some(this));
    let result = draw();
    OWNER.set(None);
    result
}

/// For the hook on `draw_sprite` at `FLAME_SPRITE`: the game's draw with the flame marked.
pub fn draw(original: impl FnOnce()) {
    BURNING.set(OWNER.get().filter(|_| crate::state().flame_behind_characters && !crate::render::original_look::drawing()));
    original();
    BURNING.set(None);
}

/// For the renderer, at every draw: the character whose flame it is.
pub fn burning() -> Option<Character> {
    BURNING.get()
}

/// The bodies (by their place in `bodies`, the first 64) the flame leaves out and those it covers
/// whatever their depth, as bits; None when the burning one is not among them (fading out).
pub fn sides(burning: Character, bodies: &[WorldObject]) -> Option<[u64; 2]> {
    let own = bodies.iter().take(64).position(|&b| b == burning.object())?;
    let row = burning.ground_row()?;
    let rows: Vec<Option<f32>> = bodies.iter().take(64).map(|b| b.as_character().filter(|_| !b.is_actor())?.ground_row()).collect();
    Some(split(own, row, &rows))
}

/// `sides` from the bodies' places down the map (None: left to its depth).
fn split(own: usize, row: f32, rows: &[Option<f32>]) -> [u64; 2] {
    let mut bits = [0, 1 << own];
    for (i, r) in rows.iter().enumerate().filter(|&(i, _)| i != own) {
        if let Some(r) = r {
            bits[if *r > row { 0 } else { 1 }] |= 1 << i;
        }
    }
    bits
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn those_in_front_are_left_out_and_those_behind_covered() {
        let rows = [Some(300.0), Some(200.0), None, Some(250.0), Some(400.0)];
        assert_eq!(split(3, 250.0, &rows), [0b10001, 0b01010]);
    }

    #[test]
    fn the_burning_one_is_covered_even_without_a_place() {
        assert_eq!(split(1, 250.0, &[None, None]), [0, 0b10]);
    }
}

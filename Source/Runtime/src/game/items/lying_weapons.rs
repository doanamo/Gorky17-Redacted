//! lying_weapons.rs: a gun left in a location lies on its side.
//!
//! **The original:** `item_draw` (f_004adb20) places an item's model by a point and one angle, round the
//! vertical. A gun's model is made as it is held, so the Shotgun on the port's walkway stood on the edge
//! of its stock, its flat sides upright.
//!
//! **How:** a model has a turn and an offset of its own, which `object_draw` applies before the item's
//! place and angle. For the item's draw the gun is rolled a quarter round its barrel there and lowered
//! onto what it stood on, then both are put back: the same model is drawn in a hero's hands.
//! `--no-lying-weapons` turns this off (the original), and F1's original look draws the original's.

use bridge::items::{Item, item_draw};

/// A weapon that lies in a location.
struct Lying {
    /// Its model's name.
    model: &'static str,
    /// How far it is rolled round its barrel (the model's z axis).
    roll: f32,
    /// How far up it is moved then, in the model's units.
    lift: f32,
}

/// The Shotgun: the trigger guard towards the viewer, the side under it at the height of the walkway's
/// boards, where Ovitz's feet stand (its stock's edge stood there).
const LYING: [Lying; 1] = [Lying { model: "pumpaction", roll: -std::f32::consts::FRAC_PI_2, lift: -0.8 }];

/// From the hook on `item_draw`: draws `item` as the game does, a gun among `LYING` on its side.
pub fn draw(item: Item) {
    let lying = (crate::state().lying_weapons && !crate::render::original_look::drawing()).then(|| item.model().get_checked()).flatten();
    let found = lying.and_then(|model| {
        let name = model.name().to_string_lossy().to_ascii_lowercase();
        LYING.iter().find(|l| name.starts_with(l.model)).map(|l| (model, l))
    });
    let Some((model, lying)) = found else { return item_draw::original(item) };
    let (turn, up) = (model.turned_z(), model.offset().y());
    let before = (turn.get(), up.get());
    turn.set(before.0 + lying.roll);
    up.set(before.1 + lying.lift);
    item_draw::original(item);
    turn.set(before.0);
    up.set(before.1);
}

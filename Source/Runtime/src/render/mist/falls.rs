//! falls.rs: a dying body that hits the ground blows the ground mist away from under it.
//!
//! **When** (`Runtime/Mist.md`, "Falling bodies"): the game knows no such moment, but the death
//! animations play a sound on the frame the body lands (`FALL_SOUNDS`), and `character_tick` (from
//! the hook on `character_update`) waits for that frame. Four that land without such a sound have
//! their frame in `SILENT`; a body that never lands (it hangs on, sags on its legs or crawled all
//! along) moves nothing.
//!
//! **Where:** under the body as it lies at that moment, which is up to a square beside where it
//! stood: its triangles, gathered for the shadow map, give its middle, its length and its width over
//! the ground (`Lying`), and three gusts along it the shape of the mist it throws aside.

use std::cell::RefCell;

use bridge::characters::{ACTION_PLAY_THROUGH, ACTION_START_FADE, Character};
use bridge::models::{Animation, AnimationSound};
use bridge::world::WorldObject;

use super::flow::Gust;
use crate::render::ground::Found;
use crate::render::shadows::{map, penumbra};
use crate::render::zoom::View;

/// The sounds of a body landing, as parts of their files' names: "upadek.wav" (Polish: a fall),
/// "ha_fall.wav" (the heavy ones'), "gufall.wav" and "st_fall.wav".
const FALL_SOUNDS: [&str; 2] = ["upadek", "fall"];

/// The models whose bodies land without a sound for it, and at which frame of their death
/// (measured: where the body's mean height stops dropping). The Incubus lands on its knees.
const SILENT: [(&[u8], i32); 4] = [(b"lucy", 66), (b"needle", 70), (b"sister", 17), (b"incubus", 48)];

/// How much of the mist under it a landing body takes away, how much of that stays away as long
/// as a trodden path, and how much it stirs (1: as a grenade).
const CLEARS: f32 = 0.95;
const LASTS: f32 = 0.5;
const STIRS: f32 = 0.9;
/// How far beyond the body's own width it reaches (it hides what is less), and the least and the most it reaches
/// (a walking map's pixels over the ground).
const BEYOND: f32 = 22.0;
const REACH: (f32, f32) = (26.0, 55.0);

#[derive(Default)]
struct State {
    /// The bodies that have landed, until they are gone or die anew (a battle loaded again).
    landed: Vec<WorldObject>,
    /// Those of them whose gusts are still to come, at the frame's mist.
    new: Vec<WorldObject>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

/// A new location: nobody has fallen there.
pub fn new_location() {
    STATE.take();
}

/// A character's tick, before the game's (which plays the sounds of the frame it is at): notes a
/// dying one whose body lands now.
pub fn character_tick(this: Character) {
    if this.away().get() == 0 || !super::here() {
        return;
    }
    // Its death (`character_die`): the animation, the wait for its end, a wait, the fade.
    let dying = this.action().get_checked().is_some_and(|step| step.kind().get() == ACTION_PLAY_THROUGH) && this.queued(this.queue_read().get() + 2).kind().get() == ACTION_START_FADE;
    if !dying {
        return;
    }
    let player = this.animation();
    let Some(animation) = player.animation().get() else { return };
    let Some(lands) = landing(this, animation) else { return };
    let object = this.object();
    let down = player.frame().get() >= lands;
    STATE.with_borrow_mut(|s| {
        let known = s.landed.contains(&object);
        if !down && known {
            s.landed.retain(|o| *o != object);
        } else if down && !known {
            s.landed.push(object);
            s.new.push(object);
        }
    });
}

/// The frame (of the model's whole set, as the player counts) at which a dying character's body lands.
fn landing(this: Character, animation: Animation) -> Option<i32> {
    let count = animation.sound_count().get().clamp(0, 64) as u32;
    let sounds = animation.sounds().get();
    let sound = |i: u32| -> Option<AnimationSound> { Some(sounds?.sound(i)) };
    if let Some(sound) = (0..count).filter_map(sound).find(|s| is_fall(&s.name().to_bytes())) {
        return Some(sound.frame().get());
    }
    let model = this.model().get()?.name();
    SILENT.iter().find(|(name, _)| model.eq_ignore_ascii_case(name)).map(|(_, frame)| animation.first_frame().get() + frame)
}

fn is_fall(name: &[u8]) -> bool {
    let name = String::from_utf8_lossy(name).to_ascii_lowercase();
    FALL_SOUNDS.iter().any(|part| name.contains(part))
}

/// The gusts of the bodies that landed since the last frame, in the fluid's own lengths (as
/// `attacks::gusts`). A body that is not drawn (off the screen, or without soft shadows) moves nothing.
pub fn gusts(found: Found, view: View, larger: f32, flat: f32) -> Vec<Gust> {
    let new = STATE.with_borrow_mut(|s| std::mem::take(&mut s.new));
    if new.is_empty() {
        return Vec::new();
    }
    let bodies = penumbra::bodies();
    let ground = found.ground;
    let place = |p: [f32; 3]| {
        let [x, y, z] = map::to_picture(p);
        ground.place(view, found.size, [x, y], z)
    };
    new.into_iter().flat_map(|object| {
        let Some((_, [feet, _])) = bodies.iter().find(|b| b.0 == object) else { return Vec::new() };
        // A character's depths are a little off the ground's: its body is placed by how far it lies
        // from its feet, whose place on the ground the picture tells.
        let [x, y, _] = map::to_picture(*feet);
        let (stands, off) = (ground.on_ground(found.size, view.map_point([x, y])), place(*feet));
        let points: Vec<[f32; 2]> = map::corners_of(object).into_iter().map(|p| {
            let p = place(p);
            let at = ground.below(found.size, [stands[0] + p[0] - off[0], stands[1] + p[1] - off[1]]);
            [at[0] / larger, at[1] / larger / flat]
        }).collect();
        let Some(lying) = Lying::of(&points) else { return Vec::new() };
        if crate::state().ground_mist_debug == 9 {
            eprintln!("gorky17: mist: {} falls to the ground at map {:.0}, {:.0}, {:.0} long and {:.0} wide", object.name_text(), lying.middle[0] * larger, lying.middle[1] * larger * flat, 2.0 * lying.half[0], 2.0 * lying.half[1]);
        }
        lying.gusts(flat)
    }).collect()
}

/// How a body lies on the ground (a walking map's pixels over the ground).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Lying {
    middle: [f32; 2],
    /// The way it lies along (a length of 1), and half its length and its width.
    along: [f32; 2],
    half: [f32; 2],
}

impl Lying {
    /// From its parts' places: along the way they spread most.
    fn of(points: &[[f32; 2]]) -> Option<Lying> {
        if points.len() < 3 || points.iter().flatten().any(|v| !v.is_finite()) {
            return None;
        }
        let n = points.len() as f32;
        let mean = |f: &dyn Fn(&[f32; 2]) -> f32| points.iter().map(f).sum::<f32>() / n;
        let middle = [mean(&|p| p[0]), mean(&|p| p[1])];
        let (xx, yy) = (mean(&|p| (p[0] - middle[0]).powi(2)), mean(&|p| (p[1] - middle[1]).powi(2)));
        let xy = mean(&|p| (p[0] - middle[0]) * (p[1] - middle[1]));
        let angle = 0.5 * (2.0 * xy).atan2(xx - yy);
        let (mid, off) = (0.5 * (xx + yy), (0.25 * (xx - yy).powi(2) + xy * xy).sqrt());
        // An even bar's half length is the square root of 3 times its standard deviation.
        let half = [mid + off, mid - off].map(|variance| (3.0 * variance.max(0.0)).sqrt());
        Some(Lying { middle, along: [angle.cos(), angle.sin()], half })
    }

    /// One gust under its middle and one under each end, each blown on outward along it.
    fn gusts(&self, flat: f32) -> Vec<Gust> {
        let reach = (self.half[1] + BEYOND).clamp(REACH.0, REACH.1);
        let out = (self.half[0] - 0.5 * self.half[1]).clamp(0.0, 2.0 * REACH.1);
        [-1.0f32, 0.0, 1.0].map(|end| Gust {
            at: [self.middle[0] + self.along[0] * end * out, (self.middle[1] + self.along[1] * end * out) * flat],
            toward: [self.along[0] * end, self.along[1] * end],
            reach,
            clears: CLEARS,
            lasts: LASTS,
            throws: 26.0 * STIRS,
            whirls: 150.0 * STIRS,
            churns: 1.3 * STIRS,
            jet: 60.0,
            adds: 0.0,
        }).to_vec()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sounds_of_a_fall_are_told_from_steps_and_cries() {
        for name in ["UPADEK.WAV", "ha_fall.wav", "gufall.wav", "st_fall.wav"] {
            assert!(is_fall(name.as_bytes()), "{name}");
        }
        for name in ["natod2.wav", "ne_krok1l.wav", "guservo1.wav", "cr_death4.wav", ""] {
            assert!(!is_fall(name.as_bytes()), "{name}");
        }
    }

    #[test]
    fn a_body_blows_the_mist_along_its_length() {
        // A bar 60 long and 12 wide around (100, 50), lying at 30 degrees.
        let (sin, cos) = 30f32.to_radians().sin_cos();
        let points: Vec<[f32; 2]> = (0..=60).flat_map(|i| (0..=12).map(move |j| (i as f32 - 30.0, j as f32 - 6.0))).map(|(a, b)| [100.0 + a * cos - b * sin, 50.0 + a * sin + b * cos]).collect();
        let lying = Lying::of(&points).unwrap();
        assert!((lying.middle[0] - 100.0).abs() < 0.1 && (lying.middle[1] - 50.0).abs() < 0.1);
        assert!((lying.along[0] - cos).abs() < 0.01 && (lying.along[1] - sin).abs() < 0.01);
        assert!((lying.half[0] - 30.0).abs() < 1.0 && (lying.half[1] - 6.0).abs() < 1.0, "{lying:?}");
        let gusts = lying.gusts(0.5);
        assert_eq!(gusts.len(), 3);
        // The far end's, flattened as the picture is, blows on outward.
        assert!((gusts[2].at[1] - 0.5 * (50.0 + 27.0 * sin)).abs() < 1.0);
        assert!(gusts[2].toward[0] > 0.8 && gusts[0].toward[0] < -0.8);
        assert_eq!(Lying::of(&[]), None);
    }
}

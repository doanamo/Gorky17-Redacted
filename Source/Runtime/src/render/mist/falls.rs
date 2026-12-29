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
use super::girth::Girths;
use crate::render::ground::Found;
use crate::render::shadows::{map, penumbra};
use crate::render::zoom::View;

/// The sounds of a body landing, as parts of their files' names: "upadek.wav" (Polish: a fall),
/// "ha_fall.wav" (the heavy ones'), "gufall.wav" and "st_fall.wav".
const FALL_SOUNDS: [&str; 2] = ["upadek", "fall"];

/// The models whose bodies land without a sound for it, and at which frame of their death
/// (measured: where the body's mean height stops dropping). The Incubus lands on its knees.
const SILENT: [(&[u8], i32); 4] = [(b"lucy", 66), (b"needle", 70), (b"sister", 17), (b"incubus", 48)];

/// How much of the mist under it a landing body leaves there, on one of the battle's squares (a
/// larger one's share is this to the power of its size: `WIDER`), and how much of what it
/// takes stays away as long as a trodden path.
const LEAVES: f32 = 0.55;
const LASTS: f32 = 0.5;
/// How far a body on one square throws the wisps, how fast the whirls it leaves turn, how much it
/// churns the mist up and how fast it blows it on past its ends (as `Gust`'s), each times its size:
/// a heavy push, with little of a blast's whirls.
const THROWS: f32 = 8.0;
const WHIRLS: f32 = 26.0;
const CHURNS: f32 = 0.35;
const JET: f32 = 20.0;
/// How long the push takes, swelling and dying down (seconds): all at once it looks like a blast.
const TAKES: f32 = 0.4;
/// How far a body on one square reaches, times its size (a walking map's pixels over the ground):
/// past its own width, as it hides what is cleared under it.
const REACH: f32 = 17.0;
/// How much larger a body counts for each square more its unit's side is long: less than a square, as
/// it does not fill them. One smaller than a man counts for as much less as it is smaller
/// (`Girths::smaller`).
const WIDER: f32 = 0.7;

#[derive(Default)]
struct State {
    /// The bodies that have landed, until they are gone or die anew (a battle loaded again).
    landed: Vec<WorldObject>,
    /// Those of them whose gusts are still to come, at the frame's mist.
    new: Vec<WorldObject>,
    /// The pushes under way.
    pushes: Vec<Push>,
}

/// A landed body's push: its gusts, when it began (the mist's seconds) and how much of it is done, 0 to 1.
struct Push {
    gusts: Vec<Gust>,
    began: f64,
    done: f32,
}

impl Push {
    /// The part of it due since the last frame.
    fn part(&mut self, seconds: f64) -> Vec<Gust> {
        let t = ((seconds - self.began) as f32 / TAKES).clamp(0.0, 1.0);
        let part = (t * t * (3.0 - 2.0 * t) - self.done).max(0.0);
        self.done += part;
        if part == 0.0 {
            return Vec::new();
        }
        // What is taken is a share of what is left, so the parts multiply up to the whole.
        let share = |g: &Gust| Gust { clears: 1.0 - (1.0 - g.clears).powf(part), throws: g.throws * part, whirls: g.whirls * part, churns: g.churns * part, jet: g.jet * part, ..*g };
        self.gusts.iter().map(share).collect()
    }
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

/// This frame's part of the gusts of the bodies that have landed, in the fluid's own lengths (as
/// `attacks::gusts`). A body that is not drawn (off the screen, or with neither real nor soft
/// shadows) moves nothing.
pub fn gusts(found: Found, view: View, seconds: f64, larger: f32, flat: f32, girths: &Girths) -> Vec<Gust> {
    let new = STATE.with_borrow_mut(|s| std::mem::take(&mut s.new));
    let new = if new.is_empty() { Vec::new() } else { pushes(new, found, view, seconds, larger, flat, girths) };
    STATE.with_borrow_mut(|s| {
        s.pushes.extend(new);
        let parts = s.pushes.iter_mut().flat_map(|p| p.part(seconds)).collect();
        s.pushes.retain(|p| p.done < 1.0);
        parts
    })
}

/// The pushes of the bodies that landed since the last frame.
fn pushes(new: Vec<WorldObject>, found: Found, view: View, seconds: f64, larger: f32, flat: f32, girths: &Girths) -> Vec<Push> {
    let bodies = penumbra::bodies();
    let ground = found.ground;
    let place = |p: [f32; 3]| {
        let [x, y, z] = map::to_picture(p);
        ground.place(view, found.size, [x, y], z)
    };
    new.into_iter().filter_map(|object| {
        let (_, [feet, _]) = bodies.iter().find(|b| b.0 == object)?;
        // A character's depths are a little off the ground's: its body is placed by how far it lies
        // from its feet, whose place on the ground the picture tells.
        let [x, y, _] = map::to_picture(*feet);
        let (stands, off) = (ground.on_ground(found.size, view.map_point([x, y])), place(*feet));
        let points: Vec<[f32; 2]> = map::corners_of(object).into_iter().map(|p| {
            let p = place(p);
            let at = ground.below(found.size, [stands[0] + p[0] - off[0], stands[1] + p[1] - off[1]]);
            [at[0] / larger, at[1] / larger / flat]
        }).collect();
        let lying = Lying::of(&points)?;
        let size = (1.0 + WIDER * (super::side(object) - 1.0)) * girths.smaller(object);
        if crate::state().ground_mist_debug == 9 {
            eprintln!("gorky17: mist: {} falls to the ground at map {:.0}, {:.0}, {:.0} long and {:.0} wide, of size {size:.2}", object.name_text(), lying.middle[0] * larger, lying.middle[1] * larger * flat, 2.0 * lying.half[0], 2.0 * lying.half[1]);
        }
        Some(Push { gusts: lying.gusts(size, flat), began: seconds, done: 0.0 })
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
    /// `size`: how many times as wide as a man's its unit's place is (`WIDER`).
    fn gusts(&self, size: f32, flat: f32) -> Vec<Gust> {
        let reach = REACH * size;
        let out = (self.half[0] - 0.5 * self.half[1]).clamp(0.0, 2.0 * reach);
        [-1.0f32, 0.0, 1.0].map(|end| Gust {
            at: [self.middle[0] + self.along[0] * end * out, (self.middle[1] + self.along[1] * end * out) * flat],
            toward: [self.along[0] * end, self.along[1] * end],
            reach,
            clears: 1.0 - LEAVES.powf(size),
            lasts: LASTS,
            throws: THROWS * size,
            whirls: WHIRLS * size,
            churns: CHURNS * size,
            jet: JET * size,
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
        let gusts = lying.gusts(1.0, 0.5);
        assert_eq!(gusts.len(), 3);
        // The far end's, flattened as the picture is, blows on outward.
        assert!((gusts[2].at[1] - 0.5 * (50.0 + 27.0 * sin)).abs() < 1.0);
        assert!(gusts[2].toward[0] > 0.8 && gusts[0].toward[0] < -0.8);
        // A unit on 2 x 2 squares moves more of the mist, and further around.
        let large = lying.gusts(1.7, 0.5);
        assert!(large[1].reach > 1.5 * gusts[1].reach && large[1].throws > 1.5 * gusts[1].throws && large[1].clears > gusts[1].clears);
        assert_eq!(Lying::of(&[]), None);
    }

    #[test]
    fn a_push_comes_bit_by_bit_and_adds_up_to_the_whole() {
        for rate in [10, 60, 120] {
            let gust = Gust { clears: 0.8, throws: THROWS, ..Gust::default() };
            let mut push = Push { gusts: vec![gust], began: 5.0, done: 0.0 };
            let parts: Vec<Gust> = (0..=rate).flat_map(|i| push.part(5.0 + i as f64 / rate as f64)).collect();
            assert!(parts.len() > 2 && parts.iter().all(|g| g.throws < 0.8 * THROWS), "{rate}");
            assert!((parts.iter().map(|g| g.throws).sum::<f32>() - THROWS).abs() < 0.01);
            assert!((1.0 - parts.iter().map(|g| 1.0 - g.clears).product::<f32>() - 0.8).abs() < 0.01);
            assert!(push.done >= 1.0 && push.part(7.0).is_empty(), "{rate}");
        }
    }
}

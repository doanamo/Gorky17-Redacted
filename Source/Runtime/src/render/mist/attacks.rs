//! attacks.rs: how each weapon and each enemy's attack moves the ground mist.
//!
//! **How** (`Runtime/Mist.md`, "Attacks"): every attack's effect starts in the game's
//! `attack_effect_start` (a shot, a launch, a blow, a blast going off), with the weapon and the
//! attacker's and the target's tiles. The weapon's class (`Item::attack_kind`, the template's
//! classType: `Tools/Analysis/Scripts/AttackKinds.py` lists them) picks its row of `EFFECTS`:
//! what happens to the mist at the attacker (a muzzle's blast, blown toward the target), along
//! the way (a beam, a flame's stream) and at the target (a bullet's strike, a blow, a blast),
//! how often that repeats (a burst, a stream) and how long what is thrown or launched is on its
//! way. Each is a `Gust` of the fluid (flow.rs); mist.rs keeps the times.

use super::flow::Gust;

/// What moves the mist at one place: how far around (a walking map's pixels over the ground), how
/// much of the mist it takes away at its middle, how much of that stays away for long (a fire's
/// heat) or is back within seconds (a shot's blast), how much it throws the wisps about and
/// whirls and churns them (0 none, 1 as a grenade), how fast it blows along the attack's way
/// (pixels a second), and how much mist it adds.
#[derive(Clone, Copy)]
struct Puff {
    reach: f32,
    clears: f32,
    lasts: f32,
    stirs: f32,
    jet: f32,
    adds: f32,
}

const fn puff(reach: f32, clears: f32, lasts: f32, stirs: f32, jet: f32) -> Option<Puff> {
    Some(Puff { reach, clears, lasts, stirs, jet, adds: 0.0 })
}

/// An attack's effect on the mist: at the attacker, along the way to the target, at the target;
/// how many times the shot comes and how far apart (seconds: a burst of bullets, a stream of
/// flame); and how long what it throws or launches is on its way to the target (seconds; 0: the
/// strike comes with the shot).
#[derive(Clone, Copy)]
struct Effect {
    muzzle: Option<Puff>,
    way: Option<Puff>,
    strike: Option<Puff>,
    shots: (u32, f32),
    flight: f32,
    /// What it leaves along its way while it flies (a rocket's exhaust), one after another as it
    /// passes; and what goes out around its strike beyond that (a great blast's wave).
    trail: Option<Puff>,
    wave: Option<Puff>,
}

/// Which part of an attack: what happens at the attacker and along the way, or at the target.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Part {
    Shot,
    Strike,
    /// What is left at this share of the way to the target by what flies there.
    Trail(f32),
}

// At the attacker: a gun's blast at its muzzle, blown toward the target and back within seconds. It
// reaches wide and stirs the mist plainly, but takes only part of it away.
const PISTOL_SHOT: Option<Puff> = puff(15.0, 0.2, 0.1, 0.85, 150.0);
const RIFLE_SHOT: Option<Puff> = puff(22.0, 0.25, 0.1, 0.85, 180.0);
const BURST_SHOT: Option<Puff> = puff(22.0, 0.25, 0.15, 1.0, 190.0);
// Where a burst's bullets land, one after another.
const BURST_STRIKE: Option<Puff> = puff(13.0, 0.2, 0.1, 0.8, 80.0);
const SHOTGUN_SHOT: Option<Puff> = puff(30.0, 0.3, 0.15, 1.1, 220.0);
const HEAVY_SHOT: Option<Puff> = puff(27.0, 0.28, 0.15, 1.0, 200.0);
const DART_SHOT: Option<Puff> = puff(11.0, 0.12, 0.0, 0.6, 110.0);
// What leaves a launcher's barrel: a small puff there; a rocket's, blown back from it.
const LAUNCH: Option<Puff> = puff(16.0, 0.2, 0.1, 0.55, 90.0);
const BACKBLAST: Option<Puff> = puff(24.0, 0.3, 0.1, 0.8, -140.0);
const ENERGY_SHOT: Option<Puff> = puff(16.0, 0.55, 0.3, 0.35, 110.0);
const FLAME_SHOT: Option<Puff> = puff(13.0, 0.6, 0.6, 0.3, 80.0);
const COLD_SHOT: Option<Puff> = Some(Puff { reach: 12.0, clears: 0.0, lasts: 0.0, stirs: 0.3, jet: 70.0, adds: 0.3 });
// At the target: what a bullet, a blade, a claw or a bolt does where it lands.
const BULLET: Option<Puff> = puff(11.0, 0.2, 0.1, 0.65, 70.0);
const BUCKSHOT: Option<Puff> = puff(19.0, 0.25, 0.15, 0.7, 90.0);
const DART: Option<Puff> = puff(8.0, 0.12, 0.0, 0.4, 40.0);
const BLOW: Option<Puff> = puff(11.0, 0.3, 0.05, 0.3, 55.0);
const HEAVY_BLOW: Option<Puff> = puff(16.0, 0.45, 0.1, 0.45, 75.0);
const SPLASH: Option<Puff> = puff(13.0, 0.3, 0.1, 0.3, 0.0);
const SHOCK: Option<Puff> = puff(11.0, 0.35, 0.1, 0.4, 0.0);
const BOLT: Option<Puff> = puff(26.0, 0.85, 0.4, 0.6, 0.0);
// Blasts, which empty their middle into a ring; fire keeps the mist away long.
const SMALL_BLAST: Option<Puff> = puff(32.0, 0.85, 0.5, 0.7, 0.0);
const BLAST: Option<Puff> = puff(50.0, 1.0, 0.6, 1.0, 0.0);
const BIG_BLAST: Option<Puff> = puff(66.0, 1.0, 0.7, 1.3, 0.0);
const STUN_BLAST: Option<Puff> = puff(44.0, 0.7, 0.05, 1.2, 0.0);
const FIRE: Option<Puff> = puff(30.0, 0.9, 1.0, 0.5, 0.0);
const BIG_FIRE: Option<Puff> = puff(46.0, 1.0, 1.0, 0.8, 0.0);
const STRIKE_FROM_ABOVE: Option<Puff> = puff(58.0, 1.0, 0.8, 1.2, 0.0);
// The guided missile's, the largest of all by far.
// It stirs no more than a grenade's does: over that width more wound the whole battle's mist up for half a minute.
const MISSILE_BLAST: Option<Puff> = puff(165.0, 1.0, 0.9, 0.9, 0.0);
// A rocket's exhaust along its way: a narrow lane stirred and blown after it, back within seconds.
const ROCKET_TRAIL: Option<Puff> = puff(10.0, 0.25, 0.1, 0.55, 110.0);
// Around the guided missile's blast, far beyond what it clears: the mist is stirred, none taken.
const MISSILE_WAVE: Option<Puff> = puff(330.0, 0.0, 0.0, 0.6, 0.0);
// What makes mist instead: liquid nitrogen's cold, a gas grenade's cloud.
const COLD: Option<Puff> = Some(Puff { reach: 28.0, clears: 0.0, lasts: 0.0, stirs: 0.6, jet: 0.0, adds: 0.9 });
const GAS: Option<Puff> = Some(Puff { reach: 34.0, clears: 0.25, lasts: 0.2, stirs: 0.7, jet: 0.0, adds: 0.45 });
// Along the way: a beam's or a flame's lane through the mist.
const BEAM: Option<Puff> = puff(9.0, 0.6, 0.4, 0.2, 60.0);
const FLAME: Option<Puff> = puff(12.0, 0.8, 0.9, 0.3, 60.0);
const COLD_STREAM: Option<Puff> = Some(Puff { reach: 10.0, clears: 0.0, lasts: 0.0, stirs: 0.3, jet: 50.0, adds: 0.4 });

const fn effect(muzzle: Option<Puff>, way: Option<Puff>, strike: Option<Puff>) -> Effect {
    Effect { muzzle, way, strike, shots: (1, 0.0), flight: 0.0, trail: None, wave: None }
}

/// The same for what is thrown or launched: `flight` seconds on its way.
const fn flown(muzzle: Option<Puff>, strike: Option<Puff>, flight: f32) -> Effect {
    Effect { muzzle, way: None, strike, shots: (1, 0.0), flight, trail: None, wave: None }
}

/// The same for a rocket: it leaves a trail along its way, and a great one a `wave` around its strike.
const fn rocket(muzzle: Option<Puff>, strike: Option<Puff>, flight: f32, wave: Option<Puff>) -> Effect {
    Effect { muzzle, way: None, strike, shots: (1, 0.0), flight, trail: ROCKET_TRAIL, wave }
}

/// What falls from the sky: nothing at the attacker and no trail over the ground, a strike after
/// `flight` seconds and a `wave` around it.
const fn fallen(strike: Option<Puff>, flight: f32, wave: Option<Puff>) -> Effect {
    Effect { muzzle: None, way: None, strike, shots: (1, 0.0), flight, trail: None, wave }
}

/// The same for what comes `count` times, `every` seconds: each time all of it.
const fn repeated(muzzle: Option<Puff>, way: Option<Puff>, strike: Option<Puff>, count: u32, every: f32) -> Effect {
    Effect { muzzle, way, strike, shots: (count, every), flight: 0.0, trail: None, wave: None }
}

/// The attacks by class, with their templates' names. What is thrown or launched lands after its
/// flight, or when the game says so, if it does (`weapon_hit`: mist.rs).
const EFFECTS: &[(i32, Effect)] = &[
    // The heroes' weapons.
    (1, effect(PISTOL_SHOT, None, BULLET)),             // cw_pistol.s
    (2, effect(RIFLE_SHOT, None, BULLET)),              // cw_riffle.s
    (3, flown(DART_SHOT, DART, 0.15)),                   // cw_dartgun.s
    (4, repeated(FLAME_SHOT, FLAME, FIRE, 10, 0.16)),    // cw_flame_thrower.s: while the flame blazes
    (5, rocket(BACKBLAST, BIG_BLAST, 0.65, None)),       // cw_rocket_launcher.s
    (6, effect(ENERGY_SHOT, BEAM, BOLT)),               // cw_ion_rifle.s
    (7, effect(ENERGY_SHOT, BEAM, BOLT)),               // cw_blaster.s, wp_c_nato_cpt.ss
    (8, flown(None, STRIKE_FROM_ABOVE, 0.3)),            // cw_energy_beam.s, cw_lighting_strike.s, cw_missile.s
    (MISSILE, fallen(MISSILE_BLAST, 1.2, MISSILE_WAVE)), // cw_missile.s: 1.17 s on its way in the first battle
    (9, effect(None, None, BIG_BLAST)),                 // cw_time_bomb.s, wp_timebomb_explode.s: when it goes off
    (10, effect(None, None, BLOW)),                     // cw_axe.s, cw_baseball.s, cw_bayonet.s, cw_crowbar.s
    (11, flown(None, BLAST, 0.9)),                       // cw_grenade.s
    (12, flown(None, DART, 0.4)),                        // cw_knife_throwing.s
    (13, repeated(BURST_SHOT, None, BURST_STRIKE, 12, 0.14)), // cw_chaingun.s: its burst, from the muzzle's flash on
    (14, effect(SHOTGUN_SHOT, None, BUCKSHOT)),         // cw_shotgun.s
    (15, flown(None, BIG_FIRE, 0.9)),                    // cw_molotov.s
    (16, flown(LAUNCH, BIG_FIRE, 0.87)),                 // cw_napalm_launcher.s
    (BARREL, effect(None, None, BIG_BLAST)),            // wp_barrel_explode.ss
    (18, effect(None, None, DART)),                     // cw_actracting_device.s
    (19, effect(COLD_SHOT, COLD_STREAM, COLD)),         // cw_nitrogen_thrower.s
    (20, flown(None, SPLASH, 0.9)),                      // cw_gasoline.s, cw_vodka.s
    (21, effect(None, None, FIRE)),                     // cw_matches.s
    (22, flown(None, STUN_BLAST, 0.9)),                  // cw_bomb_stun.s
    (23, flown(None, GAS, 0.9)),                         // cw_gas_grenade.s
    (24, effect(None, None, SHOCK)),                    // cw_shocker.s
    // The enemies' guns (`GUN_ATTACK_KINDS`) and what else they fire.
    (102, effect(RIFLE_SHOT, None, BULLET)),            // wp_garcialong.ss
    (105, rocket(LAUNCH, SMALL_BLAST, 0.5, None)),       // wp_jetelmer_short.ss: rockets from the body
    (106, rocket(LAUNCH, SMALL_BLAST, 0.7, None)),       // wp_jetelmer_long.ss
    (113, effect(RIFLE_SHOT, None, BULLET)),            // wp_fanglong.ss
    (119, effect(RIFLE_SHOT, None, BULLET)),            // wp_lucylong.ss
    (122, effect(PISTOL_SHOT, None, BULLET)),           // wp_sisterofmercy.ss
    (126, effect(PISTOL_SHOT, None, BULLET)),           // wp_c_kozov.ss, wp_c_lamare.ss
    (127, effect(RIFLE_SHOT, None, BULLET)),            // wp_c_nato.ss, wp_c_specnaz.ss
    (1001, rocket(LAUNCH, BLAST, 0.5, None)),            // wp_smokeridergun.ss: a rocket, half a second on its way
    (1007, effect(HEAVY_SHOT, None, BUCKSHOT)),         // wp_fatmanlong.ss
    (1008, effect(None, None, BLAST)),                  // wp_incubus.ss: its blast, when it goes off
    (1009, effect(HEAVY_SHOT, None, BUCKSHOT)),         // wp_cripple.ss
    (1010, effect(RIFLE_SHOT, None, BULLET)),           // wp_puppet.ss
    (1016, flown(DART_SHOT, DART, 0.15)),                // wp_schizo1.ss: a tranquilliser
    (1017, effect(None, None, GAS)),                    // wp_schizo2.ss: gas
    (1018, effect(RIFLE_SHOT, None, BULLET)),           // wp_schizo3.ss: a rifle
    // The large enemies' blows.
    (1002, effect(None, None, HEAVY_BLOW)),             // wp_grandma_mad.ss
    (1004, effect(None, None, HEAVY_BLOW)),             // wp_stingershort.ss
    (1006, effect(None, None, HEAVY_BLOW)),             // wp_fatmanshort.ss
    (1014, effect(None, None, HEAVY_BLOW)),             // wp_judgeshort.ss
    (1019, effect(None, None, HEAVY_BLOW)),             // wp_messiahleft.ss
    (1020, effect(None, None, HEAVY_BLOW)),             // wp_messiahright.ss
];

/// The classes that fire with powder, whose muzzles flash (render/effect_lights.rs): not the darts, the beams and the streams.
const GUNS: &[i32] = &[1, 2, 5, 13, 14, 16, 102, 105, 106, 113, 119, 122, 126, 127, 1001, 1007, 1009, 1010, 1018];

/// The flash of an attack of class `kind` at its muzzle, if it has one: how large its blast is there (as a `Puff`'s
/// reach), how many shots it is and how far apart (seconds).
pub fn flash(kind: i32) -> Option<(f32, (u32, f32))> {
    let e = row(kind);
    GUNS.contains(&kind).then_some(e.muzzle).flatten().map(|p| (p.reach, e.shots))
}

/// The barrel's blast.
pub const BARREL: i32 = 17;

/// The guided missile's row: it shares its class (8) with the Energy Generator and the
/// Thunderbolt, and is told from them by its kind number (`Item::kind_number`, the template's
/// `type`: 13, theirs 11).
pub const MISSILE: i32 = -8;

/// The class an attack with a weapon of class `class` and kind number `kind_number` has here.
pub fn class_of(class: i32, kind_number: u32) -> i32 {
    if class == 8 && kind_number == 13 { MISSILE } else { class }
}

/// Every other attack: a blow of claws, teeth or a blade where it lands (most enemies), or from
/// further than a tile away something that strikes there.
const OTHER: Effect = effect(None, None, BLOW);

fn row(kind: i32) -> Effect {
    EFFECTS.iter().find(|(k, _)| *k == kind).map_or(OTHER, |(_, e)| *e)
}

/// The parts of an attack of class `kind` from the map point `from` to `to` (as `gusts` takes
/// them), each with when it comes, in seconds after the attack's effect starts, and whether it
/// waits for what is on its way to the target: such a part comes at the game's word that it has
/// landed, if that is sooner.
pub fn parts(kind: i32, from: [f32; 2], to: [f32; 2], larger: f32, flat: f32) -> Vec<(Part, f32, bool)> {
    let e = row(kind);
    let shots = (0..e.shots.0.max(1)).map(|i| i as f32 * e.shots.1);
    let mut parts: Vec<(Part, f32, bool)> = shots.clone().map(|t| (Part::Shot, t, false)).collect();
    if e.flight > 0.0 {
        let far = ((to[0] - from[0]) / larger).hypot((to[1] - from[1]) / larger / flat);
        // A rocket's flight is as long as its way; what is thrown takes its row's time. The strike
        // waits for the game's word that it has landed, and comes by itself only well after the
        // flight should be over (a class whose hit the game never tells of).
        let flight = if e.trail.is_some() { far / ROCKET_PACE } else { e.flight };
        if let Some(p) = e.trail {
            // One for each of its reaches along the way, past the muzzle and short of the target.
            let count = (((far - 2.0 * MUZZLE) / p.reach).floor().max(0.0) as usize).min(LANE);
            parts.extend((1..=count).map(|i| (MUZZLE + i as f32 * p.reach) / far).map(|share| (Part::Trail(share), flight * share, false)));
        }
        parts.push((Part::Strike, flight.max(e.flight) * LATE + 0.2, true));
    } else {
        parts.extend(shots.map(|t| (Part::Strike, t, false)));
    }
    parts
}

/// The gusts of one `part` of an attack of class `kind` from the map point `from` to `to`, in the
/// fluid's own lengths: `larger` times a walking map's, and `flat` times shorter away from the camera.
pub fn gusts(kind: i32, part: Part, from: [f32; 2], to: [f32; 2], larger: f32, flat: f32) -> Vec<Gust> {
    let effect = row(kind);
    // Over the ground, in a walking map's pixels.
    let ground = |p: [f32; 2]| [p[0] / larger, p[1] / larger / flat];
    let (a, b) = (ground(from), ground(to));
    let far = (b[0] - a[0]).hypot(b[1] - a[1]);
    let toward = if far > 1e-3 { [(b[0] - a[0]) / far, (b[1] - a[1]) / far] } else { [0.0; 2] };
    let gust = |p: Puff, at: [f32; 2]| Gust {
        at: [at[0], at[1] * flat],
        toward,
        reach: p.reach,
        clears: p.clears,
        lasts: p.lasts,
        throws: 26.0 * p.stirs,
        whirls: 150.0 * p.stirs,
        churns: 1.3 * p.stirs,
        jet: p.jet,
        adds: p.adds,
    };
    let along = |share: f32| [a[0] + (b[0] - a[0]) * share, a[1] + (b[1] - a[1]) * share];
    let mut gusts = Vec::new();
    match part {
        Part::Strike => {
            gusts.extend(effect.strike.into_iter().chain(effect.wave).map(|p| gust(p, b)));
            return gusts;
        }
        Part::Trail(share) => {
            gusts.extend(effect.trail.map(|p| gust(p, along(share))));
            return gusts;
        }
        Part::Shot => {}
    }
    if let Some(p) = effect.muzzle {
        // A little before the attacker, where the muzzle is.
        gusts.push(gust(p, along((MUZZLE / far.max(MUZZLE)).min(0.5))));
    }
    if let Some(p) = effect.way {
        // One after another from past the muzzle to short of the target.
        let count = ((far - 2.0 * MUZZLE) / p.reach).floor().max(0.0) as usize;
        gusts.extend((1..=count.min(LANE)).map(|i| gust(p, along((MUZZLE + i as f32 * p.reach) / far))));
    }
    gusts
}

/// How fast a rocket flies (a walking map's pixels over the ground a second: 156 in 0.65 s and 103
/// in 0.5 s in two battles), and how many times its flight a strike waits for its landing at most.
const ROCKET_PACE: f32 = 220.0;
const LATE: f32 = 1.6;
/// How far before the attacker's middle a muzzle is, and the most gusts along a beam's way.
const MUZZLE: f32 = 14.0;
const LANE: usize = 24;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_attack_moves_the_mist_where_it_should() {
        let at = |kind: i32, part: Part| gusts(kind, part, [100.0, 200.0], [300.0, 200.0], 1.0, 0.5);
        // A rifle: at the muzzle, blown toward the target, and where the bullet lands, at once.
        let (shot, strike) = (at(2, Part::Shot), at(2, Part::Strike));
        assert!(shot.len() == 1 && shot[0].at[0] > 100.0 && shot[0].at[0] < 130.0 && shot[0].jet > 0.0 && shot[0].toward == [1.0, 0.0]);
        assert_eq!(strike[0].at, [300.0, 200.0]);
        let plan = |kind: i32| parts(kind, [100.0, 200.0], [300.0, 200.0], 1.0, 0.5);
        assert_eq!(plan(2), vec![(Part::Shot, 0.0, false), (Part::Strike, 0.0, false)]);
        // The pistol and the dart gun: smaller than the rifle's, but they stir the mist plainly.
        for kind in [1, 3] {
            let small = at(kind, Part::Shot);
            assert!(small[0].reach < shot[0].reach && small[0].whirls > 80.0 && small[0].jet > 100.0, "{kind}");
        }
        // A grenade: only where it lands, after its flight, larger and longer than a bullet's strike.
        let grenade = at(11, Part::Strike);
        assert!(at(11, Part::Shot).is_empty() && grenade[0].reach > 2.0 * strike[0].reach && grenade[0].clears > 2.0 * shot[0].clears && grenade[0].lasts > strike[0].lasts);
        assert!(plan(11).iter().any(|&(part, after, waits)| part == Part::Strike && waits && after > 0.5));
        // What is launched leaves a puff at its barrel; a rocket's is blown back.
        assert!(at(16, Part::Shot)[0].reach < shot[0].reach && at(5, Part::Shot)[0].jet < 0.0);
        // The Uzi's burst and the flame thrower's stream come again and again; the stream is a
        // lane all the way, which stays.
        let shots = |kind: i32| plan(kind).into_iter().filter(|p| p.0 == Part::Shot).map(|p| p.1).collect::<Vec<f32>>();
        assert!(shots(13).len() >= 10 && shots(13).last().copied().unwrap_or(0.0) > 1.4 && shots(4).len() >= 8);
        let flame = at(4, Part::Shot);
        assert!(flame.len() > 8 && flame.iter().all(|g| g.at[0] >= 100.0 && g.at[0] <= 300.0 && g.lasts >= 0.6));
        // Liquid nitrogen makes mist and takes none.
        assert!(at(19, Part::Shot).iter().chain(&at(19, Part::Strike)).all(|g| g.adds > 0.0 && g.clears == 0.0));
        // The guided missile's blast is the largest by far; the two weapons of its class keep theirs.
        let missile = at(class_of(8, 13), Part::Strike);
        assert!(missile[0].reach >= 2.5 * EFFECTS.iter().filter(|(k, _)| *k != MISSILE).filter_map(|(_, e)| e.strike).map(|p| p.reach).fold(0.0, f32::max));
        assert!(at(class_of(8, 11), Part::Strike)[0].reach < 0.5 * missile[0].reach);
        // A rocket leaves a trail along its way, each part as it passes, before it lands.
        let trail: Vec<(f32, f32)> = plan(1001).into_iter().filter_map(|(part, after, _)| if let Part::Trail(share) = part { Some((share, after)) } else { None }).collect();
        assert!(trail.len() >= 8 && trail.windows(2).all(|w| w[0].0 < w[1].0 && w[0].1 < w[1].1) && trail.iter().all(|t| t.0 > 0.0 && t.0 < 1.0 && t.1 < 1.0), "{trail:?}");
        // Twice as far away it is twice as long on its way, and the strike waits for its landing.
        let far_off = parts(1001, [100.0, 200.0], [500.0, 200.0], 1.0, 0.5);
        let lands = |plan: &[(Part, f32, bool)]| plan.iter().find(|p| p.0 == Part::Strike).map(|p| (p.1, p.2)).unwrap_or((0.0, false));
        assert!(lands(&far_off).1 && lands(&far_off).0 > 1.9 * lands(&plan(1001)).0 - 0.3 && lands(&plan(1001)).0 > 200.0 / ROCKET_PACE);
        let passed = at(1001, Part::Trail(0.5));
        assert!(passed.len() == 1 && (passed[0].at[0] - 200.0).abs() < 0.01 && passed[0].jet > 0.0);
        assert!(plan(11).iter().all(|p| !matches!(p.0, Part::Trail(_))));
        // The guided missile falls from the sky: no trail over the ground, nothing at the attacker.
        assert!(plan(MISSILE).iter().all(|p| p.0 == Part::Strike || (p.0 == Part::Shot && at(MISSILE, Part::Shot).is_empty())) && plan(MISSILE).iter().any(|p| p.0 == Part::Strike && p.2));
        // The missile's blast has a wave around it that takes no mist and reaches twice as far.
        assert!(missile.len() == 2 && missile[1].clears == 0.0 && missile[1].reach >= 2.0 * missile[0].reach && missile[1].whirls > 0.0);
        // Every gun flashes, the shotgun's more than the pistol's, the Uzi's again and again; a dart gun's and a blow don't.
        assert!(GUNS.iter().all(|&k| flash(k).is_some_and(|f| f.0 > 0.0)) && flash(3).is_none() && flash(10).is_none() && flash(4).is_none());
        assert!(flash(14).map(|f| f.0) > flash(1).map(|f| f.0) && flash(13).is_some_and(|f| f.1.0 > 5));
        // An attack with no row of its own is a blow where it lands.
        assert!(at(109, Part::Shot).is_empty() && at(109, Part::Strike).len() == 1);
        // No class twice, and every row does something.
        for (i, (kind, e)) in EFFECTS.iter().enumerate() {
            assert!(EFFECTS[i + 1..].iter().all(|(k, _)| k != kind), "{kind} twice");
            assert!(e.muzzle.is_some() || e.way.is_some() || e.strike.is_some(), "{kind}");
        }
        // In a battle's larger picture the same attack reaches as far on the fluid's own grid.
        let battle = gusts(2, Part::Strike, [180.0, 360.0], [540.0, 360.0], 1.8, 0.5);
        assert!((battle[0].at[0] - 300.0).abs() < 0.01 && battle[0].reach == strike[0].reach);
    }
}

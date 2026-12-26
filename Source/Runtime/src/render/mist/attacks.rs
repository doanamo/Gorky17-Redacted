//! attacks.rs: how each weapon and each enemy's attack moves the ground mist.
//!
//! **How** (`Runtime/Mist.md`, "Attacks"): every impact of an attack goes through the game's
//! `weapon_hit` (guns at the shot, what is thrown or launched on arrival, blasts when they go
//! off), with the weapon and the attacker's and the target's tiles. The weapon's class
//! (`Item::attack_kind`, the template's classType: `Tools/Analysis/Scripts/AttackKinds.py` lists
//! them) picks its row of `EFFECTS`: what happens to the mist at the attacker (a muzzle's blast,
//! blown toward the target), along the way (a beam, a flame's stream) and at the target (a
//! bullet's strike, a blow, a blast). Each is a `Gust` of the fluid (flow.rs).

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

/// An attack's effect on the mist: at the attacker, along the way to the target, at the target.
#[derive(Clone, Copy)]
struct Effect {
    muzzle: Option<Puff>,
    way: Option<Puff>,
    strike: Option<Puff>,
}

// At the attacker: a gun's blast at its muzzle, blown toward the target and back within seconds. It
// reaches wide and stirs the mist plainly, but takes only part of it away.
const PISTOL_SHOT: Option<Puff> = puff(26.0, 0.2, 0.1, 0.7, 150.0);
const RIFLE_SHOT: Option<Puff> = puff(34.0, 0.25, 0.1, 0.85, 200.0);
const BURST_SHOT: Option<Puff> = puff(30.0, 0.2, 0.15, 0.75, 160.0);
const SHOTGUN_SHOT: Option<Puff> = puff(46.0, 0.3, 0.15, 1.1, 250.0);
const HEAVY_SHOT: Option<Puff> = puff(40.0, 0.28, 0.15, 1.0, 220.0);
const DART_SHOT: Option<Puff> = puff(8.0, 0.2, 0.0, 0.1, 45.0);
const ENERGY_SHOT: Option<Puff> = puff(16.0, 0.55, 0.3, 0.35, 110.0);
const FLAME_SHOT: Option<Puff> = puff(13.0, 0.6, 0.6, 0.3, 80.0);
const COLD_SHOT: Option<Puff> = Some(Puff { reach: 12.0, clears: 0.0, lasts: 0.0, stirs: 0.3, jet: 70.0, adds: 0.3 });
// At the target: what a bullet, a blade, a claw or a bolt does where it lands.
const BULLET: Option<Puff> = puff(16.0, 0.2, 0.1, 0.45, 60.0);
const BUCKSHOT: Option<Puff> = puff(28.0, 0.25, 0.15, 0.7, 90.0);
const DART: Option<Puff> = puff(5.0, 0.12, 0.0, 0.05, 15.0);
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
// What makes mist instead: liquid nitrogen's cold, a gas grenade's cloud.
const COLD: Option<Puff> = Some(Puff { reach: 28.0, clears: 0.0, lasts: 0.0, stirs: 0.6, jet: 0.0, adds: 0.9 });
const GAS: Option<Puff> = Some(Puff { reach: 34.0, clears: 0.25, lasts: 0.2, stirs: 0.7, jet: 0.0, adds: 0.45 });
// Along the way: a beam's or a flame's lane through the mist.
const BEAM: Option<Puff> = puff(9.0, 0.6, 0.4, 0.2, 60.0);
const FLAME: Option<Puff> = puff(12.0, 0.8, 0.9, 0.3, 60.0);
const COLD_STREAM: Option<Puff> = Some(Puff { reach: 10.0, clears: 0.0, lasts: 0.0, stirs: 0.3, jet: 50.0, adds: 0.4 });

const fn effect(muzzle: Option<Puff>, way: Option<Puff>, strike: Option<Puff>) -> Effect {
    Effect { muzzle, way, strike }
}

/// The attacks by class, with their templates' names. What is thrown or launched (a grenade, a
/// rocket, a knife) has no blast at the attacker: its impact comes when it lands, long after it
/// left the hand.
const EFFECTS: &[(i32, Effect)] = &[
    // The heroes' weapons.
    (1, effect(PISTOL_SHOT, None, BULLET)),             // cw_pistol.s
    (2, effect(RIFLE_SHOT, None, BULLET)),              // cw_riffle.s
    (3, effect(DART_SHOT, None, DART)),                 // cw_dartgun.s
    (4, effect(FLAME_SHOT, FLAME, FIRE)),               // cw_flame_thrower.s
    (5, effect(None, None, BIG_BLAST)),                 // cw_rocket_launcher.s
    (6, effect(ENERGY_SHOT, BEAM, BOLT)),               // cw_ion_rifle.s
    (7, effect(ENERGY_SHOT, BEAM, BOLT)),               // cw_blaster.s, wp_c_nato_cpt.ss
    (8, effect(None, None, STRIKE_FROM_ABOVE)),         // cw_energy_beam.s, cw_lighting_strike.s, cw_missile.s
    (9, effect(None, None, BIG_BLAST)),                 // cw_time_bomb.s, wp_timebomb_explode.s
    (10, effect(None, None, BLOW)),                     // cw_axe.s, cw_baseball.s, cw_bayonet.s, cw_crowbar.s
    (11, effect(None, None, BLAST)),                    // cw_grenade.s
    (12, effect(None, None, DART)),                     // cw_knife_throwing.s
    (13, effect(BURST_SHOT, None, BULLET)),             // cw_chaingun.s
    (14, effect(SHOTGUN_SHOT, None, BUCKSHOT)),         // cw_shotgun.s
    (15, effect(None, None, BIG_FIRE)),                 // cw_molotov.s
    (16, effect(None, None, BIG_FIRE)),                 // cw_napalm_launcher.s
    (17, effect(None, None, BIG_BLAST)),                // wp_barrel_explode.ss
    (18, effect(None, None, DART)),                     // cw_actracting_device.s
    (19, effect(COLD_SHOT, COLD_STREAM, COLD)),         // cw_nitrogen_thrower.s
    (20, effect(None, None, SPLASH)),                   // cw_gasoline.s, cw_vodka.s
    (21, effect(None, None, FIRE)),                     // cw_matches.s
    (22, effect(None, None, STUN_BLAST)),               // cw_bomb_stun.s
    (23, effect(None, None, GAS)),                      // cw_gas_grenade.s
    (24, effect(None, None, SHOCK)),                    // cw_shocker.s
    // The enemies' guns (`GUN_ATTACK_KINDS`) and what else they fire.
    (102, effect(RIFLE_SHOT, None, BULLET)),            // wp_garcialong.ss
    (105, effect(None, None, SMALL_BLAST)),             // wp_jetelmer_short.ss: rockets from the body
    (106, effect(None, None, SMALL_BLAST)),             // wp_jetelmer_long.ss
    (113, effect(RIFLE_SHOT, None, BULLET)),            // wp_fanglong.ss
    (119, effect(RIFLE_SHOT, None, BULLET)),            // wp_lucylong.ss
    (122, effect(PISTOL_SHOT, None, BULLET)),           // wp_sisterofmercy.ss
    (126, effect(PISTOL_SHOT, None, BULLET)),           // wp_c_kozov.ss, wp_c_lamare.ss
    (127, effect(RIFLE_SHOT, None, BULLET)),            // wp_c_nato.ss, wp_c_specnaz.ss
    (1001, effect(HEAVY_SHOT, None, BUCKSHOT)),         // wp_smokeridergun.ss
    (1007, effect(HEAVY_SHOT, None, BUCKSHOT)),         // wp_fatmanlong.ss
    (1008, effect(None, None, BLAST)),                  // wp_incubus.ss: its blast, when it goes off
    (1009, effect(HEAVY_SHOT, None, BUCKSHOT)),         // wp_cripple.ss
    (1010, effect(RIFLE_SHOT, None, BULLET)),           // wp_puppet.ss
    (1016, effect(DART_SHOT, None, DART)),              // wp_schizo1.ss: a tranquilliser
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

/// Every other attack: a blow of claws, teeth or a blade where it lands (most enemies), or from
/// further than a tile away something that strikes there.
const OTHER: Effect = effect(None, None, BLOW);

/// The gusts of one impact of an attack of class `kind` from the map point `from` to `to`, in the
/// fluid's own lengths: `larger` times a walking map's, and `flat` times shorter away from the camera.
pub fn gusts(kind: i32, from: [f32; 2], to: [f32; 2], larger: f32, flat: f32) -> Vec<Gust> {
    let effect = EFFECTS.iter().find(|(k, _)| *k == kind).map_or(OTHER, |(_, e)| *e);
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
    if let Some(p) = effect.muzzle {
        // A little before the attacker, where the muzzle is.
        gusts.push(gust(p, along((MUZZLE / far.max(MUZZLE)).min(0.5))));
    }
    if let Some(p) = effect.way {
        // One after another from past the muzzle to short of the target.
        let count = ((far - 2.0 * MUZZLE) / p.reach).floor().max(0.0) as usize;
        gusts.extend((1..=count.min(LANE)).map(|i| gust(p, along((MUZZLE + i as f32 * p.reach) / far))));
    }
    if let Some(p) = effect.strike {
        gusts.push(gust(p, b));
    }
    gusts
}

/// How far before the attacker's middle a muzzle is, and the most gusts along a beam's way.
const MUZZLE: f32 = 14.0;
const LANE: usize = 24;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_attack_moves_the_mist_where_it_should() {
        let at = |kind: i32| gusts(kind, [100.0, 200.0], [300.0, 200.0], 1.0, 0.5);
        // A rifle: at the muzzle, blown toward the target, and where the bullet lands.
        let rifle = at(2);
        assert_eq!(rifle.len(), 2);
        assert!(rifle[0].at[0] > 100.0 && rifle[0].at[0] < 130.0 && rifle[0].jet > 0.0 && rifle[0].toward == [1.0, 0.0]);
        assert_eq!(rifle[1].at, [300.0, 200.0]);
        // A grenade: only where it lands, larger and longer than a bullet's strike.
        let grenade = at(11);
        assert!(grenade.len() == 1 && grenade[0].reach > 2.0 * rifle[1].reach && grenade[0].clears > 2.0 * rifle[0].clears && grenade[0].lasts > rifle[1].lasts);
        // The flame thrower: a lane all the way, which stays.
        let flame = at(4);
        assert!(flame.len() > 8 && flame.iter().all(|g| g.at[0] >= 100.0 && g.at[0] <= 300.0 && g.lasts >= 0.6));
        // Liquid nitrogen makes mist and takes none.
        assert!(at(19).iter().all(|g| g.adds > 0.0 && g.clears == 0.0));
        // An attack with no row of its own is a blow where it lands.
        assert_eq!(at(109).len(), 1);
        // No class twice, and every row does something.
        for (i, (kind, e)) in EFFECTS.iter().enumerate() {
            assert!(EFFECTS[i + 1..].iter().all(|(k, _)| k != kind), "{kind} twice");
            assert!(e.muzzle.is_some() || e.way.is_some() || e.strike.is_some(), "{kind}");
        }
        // In a battle's larger picture the same attack reaches as far on the fluid's own grid.
        let battle = gusts(2, [180.0, 360.0], [540.0, 360.0], 1.8, 0.5);
        assert!((battle[1].at[0] - 300.0).abs() < 0.01 && battle[1].reach == rifle[1].reach);
    }
}

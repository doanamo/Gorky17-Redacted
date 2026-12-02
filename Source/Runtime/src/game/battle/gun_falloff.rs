//! gun_falloff.rs: the soldiers' guns lose strength with range as the heroes' do.
//!
//! **The original** (`DATAMINE.md`, "Reach"): a weapon's reach is a pattern of tile steps, each
//! with the share of the damage a hit there does, which the weapon's class writes. The heroes'
//! rifle and pistol hit at 100% up to 3 squares (range distance, the larger of the x and y steps),
//! then 75%, 50% and 25% at 4, 5 and 6. The soldiers' rifles (the Specnaz and the Nato soldiers)
//! and pistols (Kozov, Lamare) reach as far but hit at 100% all the way, so they outgun the heroes
//! beyond 3 squares, and the planner, which adds the distance to the heroes to an attack square's
//! score, keeps them at 6, where only the heroes' guns are weak.
//!
//! **The hook** (before `weapon_reach`, which the planner, the aim and the attack's roll all go
//! through): a soldier's gun (`SOLDIER_GUN_KINDS`) has the efficiencies of its pattern set to the
//! heroes' guns' by distance. The planner weighs an attack by its efficiency and the roll's
//! damage is that share of the base, so a soldier hits as hard as a hero with the same gun at the
//! same range, and comes nearer to hit at its best. Off: `--no-soldier-gun-falloff`.

use bridge::items::{Item, SOLDIER_GUN_KINDS};
use bridge::place;

/// The heroes' rifle and pistol efficiency (percent) at range distance 1, 2, ... (their reach
/// patterns; `ListEnemyReach.sh`); farther than the last, the last.
const HERO_GUN_FALLOFF: [u8; 6] = [100, 100, 100, 75, 50, 25];

/// The most reach steps a pattern is read for (the patterns seen have at most a few dozen).
const MOST_STEPS: i32 = 1000;

/// Before `weapon_reach`: a soldier's gun gets the heroes' guns' efficiencies by distance in its
/// reach pattern. The pattern stays changed, so only the first call for a weapon changes it.
pub fn reach(weapon: Item) {
    if !crate::state().soldier_gun_falloff {
        return;
    }
    let Some(kind) = weapon.attack_kind().get_checked() else { return };
    if !SOLDIER_GUN_KINDS.contains(&kind.get()) {
        return;
    }
    let mut changed = 0;
    for step in (0..weapon.reach_step_count().get().clamp(0, MOST_STEPS) as u32).map(|i| weapon.reach_step(i)) {
        if step.line().get() == -1 {
            continue;
        }
        let distance = (step.dx().get() as i32).abs().max((step.dy().get() as i32).abs());
        let efficiency = HERO_GUN_FALLOFF[(distance.max(1) as usize - 1).min(HERO_GUN_FALLOFF.len() - 1)];
        if step.efficiency().get() != efficiency {
            step.efficiency().set(efficiency);
            changed += 1;
        }
    }
    if changed > 0 {
        eprintln!(
            "gorky17: gun falloff: {} ({:x}, attack kind {}): {changed} reach steps set to the heroes' guns' efficiencies",
            weapon.object().name_text(),
            place(weapon),
            kind.get()
        );
    }
}

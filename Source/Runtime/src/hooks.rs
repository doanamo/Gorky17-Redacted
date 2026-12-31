//! The hooks: which runtime code runs when a game function starts (the functions declared with
//! `hook = replace` or `hook = entry` in the bridge; it checks at startup that every one has
//! exactly one hook here).
//!
//! A typed hook gets the function's arguments and answers with a `Flow`: `RunOriginal` lets the
//! game's code run, `Done(result)` returns from the game function. When several features want
//! the same function, its one hook here calls them in order.
//!
//! The bridge's `camera`, `console`, `effects` and `input` share their names with runtime modules,
//! so their functions are named with the `bridge::` path.

use crate::render::{self, depth_calibration, empty_locks, fonts, screen_copies, screen_copies::Tint, text_edges};
use crate::game::battle::{aim, aim_ahead, attack_camera, attack_cards, attack_preview, bare_screen, critical_hit_camera, death_wait, double_hit, empty_attack, enemy_ai, enemy_damage, enemy_health, enemy_moves, enemy_turn, fire_combo, flammable_fire, grandma_turn, guard_stance, gun_falloff, gun_height, hero_weapon_damage, hud_restore, immunity_messages, incubus_blast, pain_god_shrieks, panel_hero, portrait, status_label, stinger_sides, stun_gun_recharge, stun_resistance, stun_turns, time_bombs, turn_speed, unit_cards, uzi_burst, weapon_levels};
use crate::game::items::{bag_rows, bomb_damage, chest_take, count_dialog, dynamic_loot, empty_chests, gas_antidote, give_counts, inventory_close, item_badges, item_list, item_order, item_reuse, item_tooltip, party, spare_ammo, stun_guns, walk_heal};
use crate::game::menus::{battle_return, console, continue_game, loading, loading_fade, quick_save, resume_music, save_info, scroll_pan, soundtrack, version_label, video_skip};
use crate::game::motion::{area_markers, blood, camera, camera_return, claw_lift, effects, facing_arrows, popup_slide, screen_rects, shock_fade, square_marks, ui_mouse};
use crate::game::{idle_lines, marker_positions, party_level, restored_lines, span_patch, texts, walk_corners};
use crate::game::widescreen::{self, CopyUse, wide_menu};
use crate::platform::mac::cursor;
use crate::state;
use crate::testing::{battle_replay, dialogue_skip, script_events, studies};
use bridge::{
    Flow, battle, canvas, characters, chest, dialogue, fades, heroes, interface, inventory, items, location, menu, models, panel, program,
    renderer, script, shadows, software, sound, sprites, video, with_game_str, world,
};

/// A mesh part's faces: `--log-meshes` prints it, the smoothing and the scenery's light note the
/// part, the shadow maps take its faces. A smoothed part at the screen's edge is drawn by
/// `mesh_faces_a`, which does not cut its faces there (`render::models::uncut`).
fn mesh_faces(faces: Option<models::MeshFaces>, count: i32, callback: u32, function: &str) -> Flow {
    if render::enemy_pictures::recording() {
        render::models::note_part(faces, count);
        return Flow::RunOriginal;
    }
    studies::log_mesh(faces, count, function);
    render::models::note_part(faces, count);
    render::scenery_light::note_part(faces, count);
    render::fire::note_part(faces, count);
    render::blood::bodies::note_part(faces, count);
    render::shadows::map::mesh_faces(faces, count);
    if function == "mesh_faces_b" && render::models::uncut() {
        models::mesh_faces_a::original(faces, count, callback);
        return Flow::Done(());
    }
    Flow::RunOriginal
}

/// The tooltip: the quick save's toast, then the item tooltip (item_tooltip.rs) or the game's,
/// drawn over the bag's and the item list's pictures: its text is not kept inside them (fonts.rs).
fn tooltip() {
    quick_save::draw_toast();
    if bare_screen::mode_hidden() {
        return;
    }
    fonts::over_item_pictures(|| {
        if let Flow::RunOriginal = item_tooltip::draw() {
            interface::tooltip_draw::original();
        }
    });
}

/// The panel's drawing: the game's, then the heal button's face out of battle (walk_heal.rs).
fn panel_draw() {
    panel::battle_panel_draw::original();
    walk_heal::draw();
}

/// The panel's update: the game's, then the heal button's tooltip out of battle (walk_heal.rs).
fn panel_update() -> bool {
    let on_panel = battle::battle_panel_update::original();
    walk_heal::after_panel_update();
    on_panel
}

/// Puts every hook in place (once, at startup).
pub fn install() {
    bridge::install(vec![
        program::win_main::entry(win_main_started),
        program::screen_update::replace(|| {
            scroll_pan::tick();
            widescreen::behind_inventory::tick(|| crate::render::original_look::tick(program::screen_update::original));
            Flow::Done(())
        }),
        panel::scroll_widget_update::replace(scroll_pan::widget_update),
        panel::scroll_widget_position::replace(|w| Flow::Done(bag_rows::position(w))),
        inventory::inventory_close::replace(inventory_close::close),
        // The item list and the inventory screen's bag ordered by group and damage (item_order.rs).
        inventory::inventory_bag_fill::replace(item_order::fill_bag),
        panel::item_list_fill_and_sort::replace(item_order::fill_item_list),
        chest::chest_window_open::replace(dynamic_loot::opened),
        chest::chest_take_items::replace(chest_take::take),
        items::item_draw::replace(empty_chests::draw),
        battle::enemy_turn_mode_update::replace(|_mode| {
            death_wait::release();
            enemy_turn::update()
        }),
        // The second search first (enemy_ai.rs), then the fire combo's changes end before the
        // attack is rolled (fire_combo.rs), then the game queues the plan (a lured enemy's ends
        // facing the Decoy, enemy_ai.rs), then the plan is noted for the enemies' moves at the
        // same time (enemy_moves.rs).
        battle::enemy_plan_commit::replace(|unit| {
            let lured = enemy_ai::lured(unit);
            let _ = enemy_ai::commit(unit);
            fire_combo::end_search();
            let first = enemy_moves::before_commit(unit);
            battle::enemy_plan_commit::original(unit);
            if lured {
                enemy_ai::lured_committed(unit);
            }
            battle_replay::enemy_committed(unit);
            enemy_moves::committed(unit, first);
            Flow::Done(())
        }),
        battle::enemy_turn_update::replace(enemy_moves::turn_update),
        battle::grandma_child_died::replace(grandma_turn::child_died),
        // The Decoy lures for one enemies' turn (enemy_ai.rs).
        battle::enemy_turn_end::entry(enemy_ai::decoy_expires),
        bridge::effects::disturb_update::replace(enemy_ai::rings_update),
        battle::enemy_turn_camera::replace(enemy_moves::camera),
        battle::battle_overlays_draw::replace(enemy_moves::overlays_draw),
        // In the original's look, the battle's squares in one steady pattern (original_look.rs).
        battle::battle_square_draw::replace(|x, y, red, green, blue, height, flag| {
            if bare_screen::hidden() {
                return Flow::Done(());
            }
            match crate::render::original_look::square_draw(x, y, red, green, blue, height, flag) {
                // Under the ground mist, but the player plans by them: seen through it (render/mist.rs).
                Flow::RunOriginal if crate::render::mist::here() => {
                    crate::render::mist::in_layer(crate::render::mist::Layer::Through, || battle::battle_square_draw::original(x, y, red, green, blue, height, flag));
                    Flow::Done(())
                }
                flow => flow,
            }
        }),
        bridge::software::set_stipple_opacity::replace(crate::render::original_look::stipple_opacity),
        battle::unit_busy::replace(enemy_moves::busy),
        battle::unit_action_start::replace(enemy_moves::action_start),
        // An enemy winding up its attack: its waits end by its hit, an enemy aiming ahead holds
        // its animation (aim_ahead.rs).
        // A dying body that hits the ground blows the mist from under it (mist/falls.rs).
        // A companion on its way to the leader's level goes on once there (party_level.rs).
        bridge::characters::character_update::replace(|this| {
            party_level::character_tick(this);
            crate::render::mist::falls::character_tick(this);
            guard_stance::character_tick(this);
            if let Flow::RunOriginal = crate::game::battle::walk_speed::character_update(this, aim_ahead::character_update) {
                bridge::characters::character_update::original(this);
            }
            crate::testing::studies::log_animation(this);
            Flow::Done(())
        }),
        // A hero on guard crouches down and stands up (guard_stance.rs); an idle animation the
        // model lacks gives way to one it has, and a turn's steps end with it (missing_idles.rs).
        bridge::characters::character_pick_animation::replace(|this| match guard_stance::pick(this) {
            Flow::RunOriginal => crate::game::motion::missing_idles::pick(this),
            done => done,
        }),
        bridge::characters::character_play_animation::replace(|this, name, backwards, times, silent| {
            crate::game::motion::missing_idles::play(this);
            guard_stance::play(this, name, backwards, times, silent)
        }),
        bridge::characters::walk_to_point::replace(|x, y, angle| Flow::Done(party_level::party_walk(x, y, angle))),
        bridge::script::test_actor_map_change::replace(|args| {
            party_level::change_tested(args);
            Flow::RunOriginal
        }),
        // A narrow map zoomed to fit a wide frame: the walk's path and steps in the 640 view
        // (widescreen.rs); the step round blocked corners (walk_corners.rs).
        bridge::characters::character_walk_path::replace(|this, a, b, c, d, e, f| {
            if party_level::walk_held(this, c as i32, d as i32) {
                return Flow::Done(1);
            }
            Flow::Done(widescreen::in_original_view(|| bridge::characters::character_walk_path::original(this, a, b, c, d, e, f)))
        }),
        bridge::characters::character_walk_step::replace(|this| {
            Flow::Done(widescreen::in_original_view(|| walk_corners::step(this)))
        }),
        // A hit is noted in the battle's replay with the health it left (battle_replay).
        battle::fighter_take_hit::replace(|this, damage, weapon, attacker| {
            if incubus_blast::spared(this, weapon, attacker) {
                return Flow::Done(0);
            }
            // The Uzi's burst hits once for each tile of a large enemy it covers (uzi_burst.rs).
            let damage = uzi_burst::damage(this, damage, weapon, attacker);
            let before = battle_replay::health(this);
            // A flammable fighter's armour doesn't stop fire (flammable_fire.rs).
            let result = flammable_fire::without_armour_immunity(this, || match enemy_moves::take_hit(this, damage, weapon, attacker) {
                Flow::Done(result) => result,
                Flow::RunOriginal => battle::fighter_take_hit::original(this, damage, weapon, attacker),
            });
            battle_replay::hit(this, damage, attacker, before);
            Flow::Done(result)
        }),
        // The heroes' actions, noted for the battle's replay where the game carries them out
        // (battle_replay).
        battle::hero_walk_to::replace(battle_replay::walk),
        battle::aim_mode_act::replace(battle_replay::aim_act),
        battle::aim_mode_cancel::replace(battle_replay::aim_cancel),
        battle::battle_use_healing_item::replace(battle_replay::use_item),
        battle::battle_push::replace(battle_replay::push),
        battle::fighter_face::replace(battle_replay::face),
        panel::defend_button::replace(battle_replay::defend),
        battle::end_turn_mode_enter::replace(battle_replay::end_turn),
        panel::level_up_accept::replace(battle_replay::level_up_accept),
        bridge::heroes::set_active_hero::replace(battle_replay::select),
        battle::end_turn_mode_update::replace(battle_replay::end_turn_update),
        location::change_location::replace(|name, a, b| {
            if let Flow::RunOriginal = battle_replay::location_changing(name, a, b) {
                location::change_location::original(name, a, b);
            }
            // The location's weapons are all there (hero_weapon_damage.rs, bomb_damage.rs).
            hero_weapon_damage::set_all();
            bomb_damage::set_all();
            Flow::Done(())
        }),
        // The r-files show the location's sprite pack: nothing copied into the cache (files.rs).
        location::location_data_load::replace(|_pack, cache_name, sprite_path, _, _, _| {
            dynamic_loot::location_loading(sprite_path);
            sprite_path.inspect(|path| render::upscale_model::soon::location(&path.to_string_lossy()));
            if let (Some(cache_name), Some(path)) = (cache_name, sprite_path) {
                let pack = crate::platform::files::SpritePack { cache_name: cache_name.to_bytes(), path: path.to_string_lossy() };
                state().files.show_sprite_pack(pack);
            }
            // The pack is mapped anew, where the freed view's address space put it: the camera
            // forgets its background, which a .bkg's pieces read in place from the old view, so
            // that loading the same background again reads it from the new one (Runtime/Direct3D.md, "The
            // location's background").
            bridge::camera::CAMERA.background_name().set(0);
            Flow::RunOriginal
        }),
        // The animations' calls apart in a battle (battle_replay), then the counter-attack roll
        // made ahead (enemy_moves.rs).
        bridge::crt::rand::replace(|| match battle_replay::rand() {
            Flow::RunOriginal => enemy_moves::rand(),
            done => done,
        }),
        bridge::program::start_ticks::entry(crate::render::caption::clock_started),
        location::level_init::entry(|| {
            party_level::location_started();
            enemy_health::level_made();
            double_hit::level_made();
            uzi_burst::level_made();
            time_bombs::level_made();
            stun_resistance::level_made();
        }),
        // Every attack moves the ground mist when its effect starts (render/mist/attacks.rs), but one that only
        // leaves a time bomb or a mine: that moves it when it goes off (`weapon_hit`, below).
        bridge::effects::attack_effect_start::replace(|attacker, effect| {
            if let Some(e) = effect {
                render::smoke_cloud::attack_starts((e.from_x().get(), e.from_y().get()), (e.to_x().get(), e.to_y().get()));
            }
            if let Some(e) = effect
                && bridge::effects::FLAME_EFFECTS.contains(&e.kind().get())
                && let Some(weapon) = e.weapon().get()
            {
                render::blast_fire::flame_starts(weapon, (e.from_x().get(), e.from_y().get()), (e.to_x().get(), e.to_y().get()));
            }
            if let Some(e) = effect
                && !bridge::effects::DELAYED_EFFECTS.contains(&e.kind().get())
                && let Some(kind) = e.weapon().get().and_then(crate::render::mist::attack_class)
            {
                let to = (e.to_x().get(), e.to_y().get());
                // An explosive barrel on the target's tile, which a hit sets off: the one obstacle with a single health point.
                let barrel = battle::GRID.get().and_then(|grid| grid.cell(to.0, to.1)).and_then(|cell| cell.unit).and_then(battle::Unit::of_obstacle).is_some_and(|unit| {
                    let c = unit.character();
                    c.max_health().get_checked().is_some_and(|m| m.get() == 1) && c.health().get_checked().is_some_and(|h| h.get() > 0)
                });
                render::effect_lights::shot(kind, attacker, (e.from_x().get(), e.from_y().get()), to);
                let hits = e.weapon().get().is_some_and(|w| w.rolled_damage().get() > 0);
                crate::render::mist::effect_started(kind, (e.from_x().get(), e.from_y().get()), to, barrel && hits);
            }
            Flow::RunOriginal
        }),
        battle::weapon_hit::replace(|weapon, attacker, x, y, to_x, to_y, apply| {
            // What was thrown or launched has landed: its strike in the ground mist comes now.
            if let Some(kind) = crate::render::mist::attack_class(weapon) {
                crate::render::mist::impact(kind, (x, y), (to_x, to_y));
            }
            render::blast_fire::hit(weapon, (x, y), (to_x, to_y));
            if apply != 0 && weapon.attack_kind().get_checked().is_some_and(|k| k.get() == bridge::items::NAPALM_KIND) {
                render::embers::napalm((to_x, to_y));
            }
            // The Uzi's burst counts each tile of a large enemy it covers (uzi_burst.rs).
            let burst = uzi_burst::begin(weapon, attacker, (x, y), (to_x, to_y));
            // Who is flammable now has no protection from this impact's fire (flammable_fire.rs).
            let result = flammable_fire::impact(|| match double_hit::hit(weapon, attacker, x, y, to_x, to_y, apply) {
                Flow::Done(result) => result,
                Flow::RunOriginal => battle::weapon_hit::original(weapon, attacker, x, y, to_x, to_y, apply),
            });
            if burst {
                uzi_burst::over();
            }
            Flow::Done(result)
        }),
        // The heroes' flame and Ion Rifle beam from the gun (gun_height.rs).
        bridge::effects::ion_beam_create::replace(gun_height::ion),
        bridge::effects::hand_stream_update::replace(gun_height::stream_tick),
        // Weapon levels past 10, each adding 1 damage (weapon_levels.rs).
        heroes::hero_weapon_hit::replace(|hero, item_id, unused| {
            // A burst's later hits are no further use (uzi_burst.rs).
            if uzi_burst::landing() { Flow::Done(0) } else { weapon_levels::hit(hero, item_id, unused) }
        }),
        battle::weapon_targets::replace(|weapon, x, y, to_x, to_y, units, count| uzi_burst::targets(weapon, (x, y), (to_x, to_y), units, count)),
        battle::weapon_attack_roll::replace(weapon_levels::roll),
        // One-turn stuns, then a stun an enemy has had resisted for the rest of the battle and
        // shown as that immunity (stun_turns.rs, stun_resistance.rs, immunity_messages.rs).
        // The longer recharge of the Stun Gun and of Medusa's stun attack (stun_gun_recharge.rs).
        bridge::items::stun_gun_fired::replace(stun_gun_recharge::fired),
        bridge::items::medusa_stun_fired::replace(stun_gun_recharge::medusa_fired),
        // A flammable fighter has no immunity to fire (flammable_fire.rs).
        heroes::fighter_start_state::replace(|target, kind, attacker| {
            Flow::Done(flammable_fire::start(target, kind, || match stun_turns::start(target, kind, attacker) {
                Flow::Done(started) => started,
                Flow::RunOriginal => heroes::fighter_start_state::original(target, kind, attacker),
            }))
        }),
        battle::bestiary_reveal::replace(|bestiary, unit, slot| match flammable_fire::immunity(unit, slot) {
            Flow::RunOriginal => immunity_messages::reveal(bestiary, unit, slot),
            done => done,
        }),
        battle::bestiary_known::replace(|bestiary, unit, slot| match flammable_fire::immunity(unit, slot) {
            Flow::RunOriginal => stun_resistance::known(bestiary, unit, slot),
            done => done,
        }),
        canvas::game_file_read_line::replace(texts::read_line),
        script::start_scriptlet::replace(restored_lines::scene_started),
        heroes::hero_apply_healing_item::replace(gas_antidote::apply),
        menu::load_game::replace(|path| {
            resume_music::game_started();
            let done = stun_guns::load(path);
            // The save's weapons are all there with their variables (hero_weapon_damage.rs, bomb_damage.rs).
            hero_weapon_damage::set_all();
            bomb_damage::set_all();
            done
        }),
        bridge::program::new_game_start::entry(resume_music::game_started),
        menu::save_game::replace(save_info::save),
        menu::capture_menu_thumbnail::replace(save_info::capture),
        // Around the others: it adds to what they leave of a chest's script.
        script::script_preprocess_file::replace(|file, found| {
            spare_ammo::preprocess(file, found, |file, found| match stun_guns::preprocess(file, found) {
                Flow::RunOriginal => match stinger_sides::preprocess(file, found) {
                    Flow::RunOriginal => enemy_damage::preprocess(file, found),
                    done => done,
                },
                done => done,
            })
        }),
        // Igniting attacks go for the flammable heroes (fire_combo.rs); the search keeps its
        // distances (enemy_ai.rs).
        battle::enemy_plan::replace(|unit| {
            enemy_ai::search(|| {
                if let Flow::RunOriginal = fire_combo::plan(unit) {
                    battle::enemy_plan::original(unit);
                }
            });
            attack_camera::planned(unit);
            Flow::Done(())
        }),
        // The soldiers' guns lose strength with range (gun_falloff.rs) and the Stinger's Long Attack
        // gets its blast in every direction (stinger_sides.rs), then the fire combo while an
        // enemy plans (fire_combo.rs). Its lines go on past the heroes' Time Bombs (time_bombs.rs).
        battle::weapon_reach::replace(|weapon, x, y, tiles, count, a, b| {
            gun_falloff::reach(weapon);
            stinger_sides::reach(weapon);
            Flow::Done(time_bombs::shot_over(a != 0, || match fire_combo::reach(weapon, x, y, tiles, count, a, b) {
                Flow::Done(result) => result,
                Flow::RunOriginal => battle::weapon_reach::original(weapon, x, y, tiles, count, a, b),
            }))
        }),
        // A hero's Time Bomb goes off when damaged (time_bombs.rs).
        bridge::effects::time_bomb_hit::replace(|bomb, damage, _, _, apply| {
            time_bombs::hit(bomb, damage, apply);
            Flow::RunOriginal
        }),
        battle::threat_at::replace(enemy_ai::threat),
        battle::path_distance::replace(enemy_ai::distance),
        // A click on the panel cancels the aim (aim.rs); one that would hit nothing does nothing.
        battle::aim_mode_update::replace(|mode| match aim::update(mode, &aim::AIM) {
            Flow::RunOriginal => empty_attack::update(mode),
            done => done,
        }),
        battle::aim_mode_draw::replace(attack_preview::aim_draw),
        // While an attack plays, its targets keep cards (attack_cards.rs).
        battle::attack_start::replace(attack_cards::start),
        location::location_mode_draw::replace(|| bare_screen::mode_draw(attack_cards::mode_draw)),
        battle::target_ground_mode_update::replace(|mode| aim::update(mode, &aim::TARGET_GROUND)),
        battle::facing_mode_update::replace(|mode| aim::update(mode, &aim::FACING)),
        battle::give_item_mode_update::replace(|mode| aim::update(mode, &aim::GIVE_ITEM)),
        battle::battle_give_item_mode_update::replace(|mode| aim::update(mode, &aim::BATTLE_GIVE_ITEM)),
        battle::battle_use_item_mode_update::replace(|mode| aim::update(mode, &aim::BATTLE_USE_ITEM)),
        battle::use_item_mode_update::replace(|mode| match aim::update(mode, &aim::USE_ITEM) {
            Flow::RunOriginal => item_reuse::update(mode),
            done => done,
        }),
        sprites::draw_sprite_frame::replace(|set, x, y, frame, part| {
            if state().trace_sprites {
                studies::trace_sprite(set, x, y, frame);
            }
            // The slot picture's frame moved (wide_menu.rs), then the panel's marks and the loading
            // spinner's note (they never take the call), the popups' portraits (render/portraits.rs), the
            // location captions
            // (render/caption.rs), the cursor, then the interface's other sprites.
            let moved = wide_menu::slot_picture_x(x);
            loading::drawn(set, moved, y, frame);
            if let Some(place) = portrait::strip_place(set, moved, y, frame, part) {
                portrait::bars(place);
                give_counts::panel(place);
            }
            if let done @ Flow::Done(()) = crate::render::portraits::draw_larger(set, moved, y, frame, part) {
                return done;
            }
            if let done @ Flow::Done(()) = crate::render::caption::draw(set, moved, y, frame, part) {
                return done;
            }
            match cursor::draw(set, moved, y, frame, part) {
                // The interface's other sprites, drawn again on the GPU (render/pictures.rs).
                Flow::RunOriginal if crate::render::pictures::draw_interface(set, moved, y, frame, part) => Flow::Done(()),
                Flow::RunOriginal if moved != x => {
                    sprites::draw_sprite_frame::original(set, moved, y, frame, part);
                    Flow::Done(())
                }
                flow => flow,
            }
        }),
        // The loading screen is 640 wide (widescreen.rs: the fade before it was wide).
        // The 3D fonts' fields, if not made yet, while the screen shows (text_edges.rs).
        location::start_loading_animation::replace(|| {
            widescreen::before_loading();
            widescreen::after_draw();
            text_edges::precache_fonts();
            loading::start()
        }),
        location::location_frame_thunk::replace(widescreen::location_frame_outside),
        // A location has loaded: the panel hidden with Space comes back (hud_restore.rs), and the
        // location fades in (loading_fade.rs).
        location::stop_loading_animation::replace(|| {
            hud_restore::restore("location loaded");
            loading_fade::loaded();
            battle_return::location_loaded();
            loading::stop()
        }),
        // The item list's update (item_list.rs) with the mouse in the panel's place (widescreen.rs).
        panel::item_list_update::replace(|this| {
            Flow::Done(widescreen::item_list_update(|| match item_list::update(this) {
                Flow::Done(result) => result,
                _ => panel::item_list_update::original(this),
            }))
        }),
        // The panel centred or scaled in a wide frame (widescreen.rs), with the heal button.
        panel::battle_panel_draw::replace(|| match widescreen::panel_draw(panel_draw) {
            Flow::RunOriginal => {
                panel_draw();
                Flow::Done(())
            }
            done => done,
        }),
        battle::battle_panel_update::replace(|| match widescreen::panel_update(panel_update) {
            Flow::RunOriginal => Flow::Done(panel_update()),
            done => done,
        }),
        // Out of battle the push button heals the party (walk_heal.rs).
        panel::panel_button_available::replace(walk_heal::available),
        battle::push_mode_enter::replace(walk_heal::enter),
        battle::panel_portrait_at_mouse::replace(|| widescreen::portrait_at_mouse(battle::panel_portrait_at_mouse::original)),
        panel::stats_popup_update::replace(popup_slide::update_stats),
        panel::weapon_skills_update::replace(popup_slide::update_weapon_skills),
        panel::stats_popup_draw::replace(widescreen::level_up_draw),
        panel::weapon_skills_draw::replace(|this| {
            fonts::over_item_pictures(|| panel::weapon_skills_draw::original(this));
            Flow::Done(())
        }),
        inventory::item_description_draw::replace(give_counts::inventory),
        inventory::count_dialog_update::replace(count_dialog::update),
        inventory::count_dialog_draw::replace(|this| {
            fonts::over_item_pictures(|| {
                if let Flow::RunOriginal = count_dialog::draw(this) {
                    inventory::count_dialog_draw::original(this);
                }
            });
            Flow::Done(())
        }),
        battle::game_over_start::replace(widescreen::game_over_start),
        battle::game_over_text_draw::replace(|this| widescreen::mode_text_draw(|| battle::game_over_text_draw::original(this))),
        battle::game_over_choices_draw::replace(|this| widescreen::mode_text_draw(|| battle::game_over_choices_draw::original(this))),
        battle::victory_draw::replace(|this| widescreen::mode_text_draw(|| battle::victory_draw::original(this))),
        canvas::draw_menu_text::replace(|this, x, y, text, scale, colour, flag| {
            if bare_screen::label_hidden() {
                return Flow::Done(());
            }
            blood::before_text();
            let moved = widescreen::game_over_text_x(x);
            let line = status_label::line_with_frozen(text);
            match line {
                None if moved == x => return Flow::RunOriginal,
                None => canvas::draw_menu_text::original(this, moved, y, text, scale, colour, flag),
                Some(line) => with_game_str(&line, |line| canvas::draw_menu_text::original(this, moved, y, line, scale, colour, flag)),
            }
            Flow::Done(())
        }),
        characters::character_status_draw::replace(|this| bare_screen::status_draw(|| {
            crate::render::flame::status(this, || match screen_rects::status(this, status_label::status_draw) {
                Flow::RunOriginal => Flow::Done(characters::character_status_draw::original(this)),
                done => done,
            })
        })),
        bridge::effects::burning_ground_draw::replace(render::ground_fire::draw),
        bridge::effects::hand_stream_draw::replace(render::flame_jet::draw),
        bridge::effects::hand_spray_draw::replace(render::flame_jet::draw_spray),
        bridge::effects::electric_current_draw::replace(render::lights::draw_current),
        bridge::effects::rocket_draw::replace(render::rocket_trail::draw),
        bridge::effects::sprite_effect_init::replace(|this, point, name, size, speed, red, green, blue| {
            let made = bridge::effects::sprite_effect_init::original(this, point, name, size, speed, red, green, blue);
            render::fire_burst::made(this, name);
            render::smoke_cloud::made(this, name, [red, green, blue]);
            render::embers::made(this, name);
            render::blast_fire::made(this, name);
            render::scorch::made(this, name);
            bridge::Flow::Done(made)
        }),
        bridge::effects::sprite_particle_draw::replace(|this| {
            render::embers::drawn(this);
            render::blast_fire::drawn(this);
            render::scorch::drawn(this);
            match render::smoke_cloud::draw(this) {
                Flow::RunOriginal => render::fire_burst::draw(this),
                done => done,
            }
        }),
        characters::character_draw::replace(|this| {
            render::enemy_pictures::before_draw(this);
            // The Medusa's jet of plasma instead of the flash on her mouth (render/plasma_jet.rs).
            render::plasma_jet::around(this, || match claw_lift::draw(this) {
                Flow::RunOriginal => shock_fade::draw(this),
                done => done,
            })
        }),
        characters::character_turn_step::replace(turn_speed::step),
        menu::menu_draw_items::replace(|| wide_menu::draw_wrapper(menu::menu_draw_items::original, false)),
        menu::menu_draw_shadows::replace(|| wide_menu::draw_wrapper(menu::menu_draw_shadows::original, false)),
        menu::menu_draw_title::replace(|| wide_menu::draw_wrapper(menu::menu_draw_title::original, false)),
        menu::menu_draw_software::replace(|| wide_menu::draw_wrapper(menu::menu_draw_software::original, true)),
        menu::main_menu_update::replace(|| match match console::start_level() { Flow::RunOriginal => battle_replay::menu(), done => done } {
            Flow::RunOriginal => {
                render::upscale_model::from_launch::menu(|| crate::platform::threads::sleep(10));
                scroll_pan::menu_update();
                wide_menu::update()
            }
            done => done,
        }),
        menu::menu_shadow_offset::replace(wide_menu::shadow_offset),
        canvas::blit_surface_rect::replace(wide_menu::slot_picture),
        sprites::draw_sprite::replace(|x, y, width, height, colour, u0, v0, u1, v1, flag| {
            if bridge::caller() == bridge::location::AREA_MARKER_SPRITE {
                area_markers::draw(x, y, width, || sprites::draw_sprite::original(x, y, width, height, colour, u0, v0, u1, v1, flag));
                return Flow::Done(());
            }
            if bridge::caller() == bridge::characters::FLAME_SPRITE {
                crate::render::flame::draw(|| sprites::draw_sprite::original(x, y, width, height, colour, u0, v0, u1, v1, flag));
                return Flow::Done(());
            }
            if version_label::capture((x, y, width, height, colour, u0, v0, u1, v1, flag)) {
                return Flow::Done(());
            }
            if bridge::caller() != menu::LOGO_SPRITES[2] {
                return wide_menu::draw_sprite(x, y, width, height, colour, u0, v0, u1, v1, flag);
            }
            if let Flow::RunOriginal = wide_menu::draw_sprite(x, y, width, height, colour, u0, v0, u1, v1, flag) {
                sprites::draw_sprite::original(x, y, width, height, colour, u0, v0, u1, v1, flag);
            }
            version_label::draw();
            Flow::Done(())
        }),
        sound::sound_place_volume_pan::replace(|place, volume, pan| {
            if let Flow::RunOriginal = widescreen::sound_centre(place, volume, pan) {
                sound::sound_place_volume_pan::original(place, volume, pan);
            }
            pain_god_shrieks::lower(place, volume);
            Flow::Done(())
        }),
        sound::sound_slot_play::replace(pain_god_shrieks::play),
        bridge::camera::camera_ease_to_point::replace(|first, second| {
            widescreen::camera_ease(|| bridge::camera::camera_ease_to_point::original(first, second))
        }),
        bridge::camera::camera_ease_between::replace(|character, second, third| {
            widescreen::camera_ease(|| bridge::camera::camera_ease_between::original(character, second, third))
        }),
        bridge::camera::camera_glide_init::replace(widescreen::camera_glide),
        bridge::camera::camera_glide_update::replace(camera::glide_update),
        bridge::camera::camera_move_to::replace(widescreen::camera_jump),
        bridge::camera::return_control::replace(camera_return::return_control),
        fades::screen_copy::replace(|| widescreen::without_mmx("screen_copy", CopyUse::Copy, fades::screen_copy::original)),
        // Back from a battle, the location fades in moving (battle_return.rs).
        fades::screen_copy_for_fade::replace(|which| {
            if bridge::caller() == fades::COPY_AFTER_BATTLE {
                battle_return::location_copied();
            }
            widescreen::without_mmx("screen_copy_for_fade", CopyUse::CopyForFade(which, Tint::Grey), || fades::screen_copy_for_fade::original(which))
        }),
        fades::screen_copy_for_red_fade::replace(|which| {
            widescreen::without_mmx("screen_copy_for_red_fade", CopyUse::CopyForFade(which, Tint::Red), || fades::screen_copy_for_red_fade::original(which))
        }),
        fades::screen_copy_fill::replace(screen_copies::filled),
        fades::screen_copy_free::entry(|| {
            battle_return::copies_freed();
            screen_copies::freed()
        }),
        location::stretch_row::replace(|_, from, _, step| screen_copies::row_stretched(from, step)),
        bridge::software::copy_pixels_16::replace(|_, _, count| screen_copies::row_copied(count)),
        fades::fade_draw::replace(|first, share| {
            loading_fade::game_fades();
            let share = battle_return::fade_share(share);
            let draw = || fades::fade_draw::original(first, share);
            Flow::Done(match widescreen::without_mmx("fade_draw", CopyUse::Fade { first, share }, draw) {
                Flow::Done(drawn) => drawn,
                Flow::RunOriginal => draw(),
            })
        }),
        panel::item_list_draw::replace(item_list::draw),
        // An item's picture in the inventory screen or the panel's weapon slot gets its badges.
        sprites::fit_sprite_in_rect::replace(|rect, sprite, frame| {
            sprites::fit_sprite_in_rect::original(rect, sprite, frame);
            item_badges::after_fit(rect, sprite);
            Flow::Done(())
        }),
        heroes::draw_portrait::replace(portrait::draw),
        sprites::sprite_shadow_draw::replace(render::pictures::shadow),
        bridge::effects::character_hit_blood::replace(blood::hit),
        bridge::effects::particle_hit_init::replace(blood::init),
        bridge::effects::particles_draw::replace(blood::draw),
        bridge::effects::smoke_trail_draw::replace(blood::draw_trail),
        battle::square_marks_draw::replace(|x, y| {
            square_marks::placed(x, y);
            if bare_screen::hidden() { Flow::Done(()) } else { Flow::RunOriginal }
        }),
        bridge::effects::walk_target_draw::replace(|_| if bare_screen::hidden() { Flow::Done(()) } else { Flow::RunOriginal }),
        bridge::effects::ground_disc_draw::replace(|_, _, _, _, _| crate::game::speaker_ring::draw()),
        // The developers' triangle on the floor: the flag that shows it also frees the camera from
        // the map's edges, which the smooth camera (zoomed) and the screen shake need.
        location::reference_triangle_draw::replace(|_| Flow::Done(())),
        location::active_area_refresh::replace(marker_positions::refresh),
        location::active_area_draw::replace(|_| if bare_screen::hidden() { Flow::Done(()) } else { Flow::RunOriginal }),
        battle::selection_marks_draw::replace(|| if bare_screen::hidden() { Flow::Done(()) } else { square_marks::draw() }),
        battle::square_frame_draw::replace(|_, _, _, _, _| if bare_screen::hidden() { Flow::Done(()) } else { Flow::RunOriginal }),
        battle::facing_arrows_draw::replace(|field_x, field_y| {
            if bare_screen::hidden() {
                return Flow::Done(());
            }
            facing_arrows::draw(field_x, field_y)
        }),
        battle::selection_brackets_draw::replace(screen_rects::brackets),
        sprites::sprite_draw_world::replace(effects::sprite),
        models::model_transform_matrix::replace(effects::model),
        models::set_model_transform::replace(|point, angle, scale| {
            if render::enemy_pictures::recording() { Flow::RunOriginal } else { effects::transform(point, angle, scale) }
        }),
        interface::item_tooltip_set::replace(item_tooltip::show),
        canvas::draw_menu_char::replace(text_edges::draw_char),
        canvas::glyph_blit::replace(fonts::blit),
        canvas::canvas_fill_rect::replace(crate::render::pictures::fill_rect),
        canvas::draw_text::replace(|font, x, y, text, colour, shadow| {
            match crate::game::speaker_name::draw(font, x, y, text, colour, shadow) {
                Flow::RunOriginal => item_badges::text(font, x, y, text, colour, shadow),
                done => done,
            }
        }),
        canvas::sprite_font_draw::replace(fonts::sprite_letter),
        canvas::menu_font_new::replace(text_edges::font_new),
        // Drawn after the panel: a hole in the scaled panel's layer where they draw (widescreen.rs).
        interface::tooltip_draw::replace(|| {
            widescreen::over_panel_with(tooltip).unwrap_or_else(tooltip);
            Flow::Done(())
        }),
        interface::cursor_text_draw::replace(|unit| {
            if bare_screen::hidden() || unit_cards::hover_info(unit) {
                return Flow::Done(());
            }
            match widescreen::over_panel_with(|| interface::cursor_text_draw::original(unit)) {
                Some(()) => Flow::Done(()),
                None => Flow::RunOriginal,
            }
        }),
        battle::battle_summary_start::replace(widescreen::battle_summary_start),
        battle::battle_summary_update::replace(|this| {
            widescreen::battle_summary_place(this);
            Flow::RunOriginal
        }),
        battle::battle_summary_draw::replace(|this| {
            widescreen::battle_summary_place(this);
            Flow::RunOriginal
        }),
        battle::message_draw::replace(|this| {
            if bare_screen::hidden() {
                return Flow::Done(());
            }
            widescreen::message_draw(this)
        }),
        canvas::screen_rect_draw::replace(widescreen::game_over_picture),
        // The heroes' idle lines in turn (idle_lines.rs).
        dialogue::walk_mode_idle_check::replace(idle_lines::check),
        dialogue::dialogue_tick::replace(dialogue_skip::tick),
        dialogue::dialogue_draw::replace(|this| widescreen::dialogue_draw(this, || dialogue::dialogue_draw::original(this))),
        dialogue::dialogue_box_draw::replace(|this| widescreen::dialogue_draw(this, || dialogue::dialogue_box_draw::original(this))),
        heroes::party_refresh::replace(party::refresh),
        world::world_object_remove::replace(party::removed),
        menu::build_main_menu::replace(continue_game::build_menu),
        menu::menu_refresh::replace(quick_save::refresh_menu),
        // The location's tick (zoom_step, the projection, actors): the base zoom first.
        location::debug_keys_update::replace(|| {
            widescreen::sync_zoom();
            battle_replay::tick();
            script_events::tick(battle_replay::takes_input());
            enemy_health::tick();
            double_hit::tick();
            uzi_burst::tick();
            time_bombs::tick();
            walk_heal::tick();
            quick_save::frame()
        }),
        // A battle or cutscene starting or ending shows the hidden panel (hud_restore.rs); the
        // blood is drawn under what came after it (blood.rs). The spinner held over the
        // first frames after loading (loading.rs) and the fades after them (loading_fade.rs, battle_return.rs).
        program::draw_screen::replace(|| {
            hud_restore::frame();
            blood::draw_order();
            loading::before_draw();
            loading_fade::before_draw();
            battle_return::before_draw();
            if let Flow::RunOriginal = ui_mouse::draw_screen() {
                program::draw_screen::original();
            }
            loading_fade::after_draw();
            loading::after_draw();
            Flow::Done(())
        }),
        bridge::camera::camera_load_background::replace(crate::render::background_plane::load),
        bridge::camera::camera_draw_depths::replace(crate::render::background_plane::draw_depths),
        bridge::location::background_sprite_draw_depths::replace(crate::render::sprite_depths::draw),
        renderer::lock_depths::replace(crate::render::background_plane::lock_depths),
        bridge::sprites::jpeg_start_decompress::replace(crate::render::full_colour::jpeg_started),
        bridge::camera::camera_update_view::replace(|this, clamp| widescreen::update_view(this, clamp as u8 != 0)),
        bridge::camera::zoom_to::replace(widescreen::zoom_to),
        bridge::camera::zoom_step::replace(critical_hit_camera::zoom_step),
        battle::screen_to_ground::replace(widescreen::screen_to_ground),
        models::set_view_frustum::replace(wide_menu::set_view_frustum),
        renderer::lock_render_target::replace(empty_locks::lock),
        // A toast held back while the game drew with the render target locked (quick_save.rs).
        renderer::unlock_render_target::replace(quick_save::unlocked),
        renderer::measure_zbuffer_depths::replace(depth_calibration::measure),
        // The original's look turns the frame's depths into the Software Renderer's (original_look.rs).
        renderer::unlock_depths::entry(crate::render::original_look::depths_written),
        renderer::texture_load::replace(crate::render::original_look::texture_load),
        renderer::renderer_is_software::replace(crate::render::original_look::renderer_is_software),
        shadows::shadow_project_caster::replace(|this, ground, first, second, min, max, object, model| {
            studies::log_shadow_caster(ground, min, max, object);
            render::shadows::penumbra::caster(this, ground, first, second, min, max, object, model)
        }),
        shadows::shadow_texture_upload::replace(render::shadows::penumbra::upload),
        models::object_draw::replace(|model, player, pose_box, flag, first, last| {
            if crate::testing::light_picture::skips_models() {
                models::object_draw::original(model, player, pose_box, flag, 1, 0); // from its second part to its first: none
                return Flow::Done(());
            }
            render::models::note_model(model, player);
            if render::enemy_pictures::recording() {
                return Flow::RunOriginal;
            }
            if render::plasma_jet::flash(model) {
                return Flow::Done(());
            }
            render::scenery_light::note_model(model);
            if matches!(render::whole_fade::draw(model, player, pose_box, flag, first, last), Flow::RunOriginal) {
                models::object_draw::original(model, player, pose_box, flag, first, last);
            }
            render::scenery_light::model_drawn();
            Flow::Done(())
        }),
        // A caster out of the view whose shadow is in it is drawn for the shadow map.
        models::box_in_view::replace(|min, max| render::shadows::map::keep_caster(models::box_in_view::original(min, max))),
        models::mesh_faces_a::replace(|faces, count, callback| mesh_faces(faces, count, callback, "mesh_faces_a")),
        models::mesh_faces_b::replace(|faces, count, callback| mesh_faces(faces, count, callback, "mesh_faces_b")),
        shadows::shadow_fill_casters::replace(render::shadows::map::skip_game_fill),
        software::patch_span_lit_ztest_stipple::replace(span_patch::patch),
        bridge::console::console_level::replace(console::level_command),
        bridge::console::console_keys_update::replace(console::keys_update),
        panel::panel_hero_changed::replace(panel_hero::hero_changed),
        // The cinematic's caption fades by the time since its video started (render/caption.rs).
        video::play_video_file::replace(|name, second, third, fourth| {
            loading::end("a video");
            render::upscale_model::video(true);
            crate::render::caption::video_started();
            let flow = video_skip::play_video_file(name, second, third, fourth);
            if let Flow::RunOriginal = flow {
                let skipped = video::play_video_file::original(name, second, third, fourth);
                crate::render::caption::video_ended();
                render::upscale_model::video(false);
                return Flow::Done(skipped);
            }
            crate::render::caption::video_ended();
            render::upscale_model::video(false);
            flow
        }),
        bridge::input::key_pressed::replace(video_skip::key_pressed),
        shadows::shadow_texture_create::replace(render::shadows::resolution::create),
        sound::load_music::replace(soundtrack::load_music),
        sound::music_track_exists::replace(resume_music::location_entered),
    ]);
}

/// `WinMain` has started: `--stop-at-winmain` ends the program here, with the heap's state.
fn win_main_started() {
    let s = state();
    if s.stop_at_winmain {
        let (blocks, bytes) = s.k32.heap.in_use();
        eprintln!("gorky17: heap at WinMain: {blocks} blocks in use, {bytes} bytes, {} warnings", s.k32.heap.warnings);
        eprintln!("gorky17: stopping at WinMain (--stop-at-winmain)");
        std::process::exit(0);
    }
}

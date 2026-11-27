//! The hooks: which runtime code runs when a game function starts (Source/Native/hooks.txt
//! lists the functions; the bridge checks at startup that every one has exactly one hook here).
//!
//! A typed hook gets the function's arguments and answers with a `Flow`: `RunOriginal` lets the
//! game's code run, `Done(result)` returns from the game function. When several features want
//! the same function, its one hook here calls them in order.
//!
//! The `raw::replace(area::name::FUNCTION, |c| …)` hooks belong to modules not yet ported to the
//! bridge's named items (Docs/TODO.md); they work on the registers and return true when they did
//! the function's work.
//!
//! The bridge's `camera`, `console`, `effects` and `input` share their names with runtime modules,
//! so their functions are named with the `bridge::` path.

use crate::*;
use bridge::{
    Flow, Hook, battle, canvas, chest, dialogue, fades, heroes, interface, inventory, location, menu, models, panel, program,
    raw, renderer, shadows, software, sound, sprites, video, world,
};

/// Puts every hook in place (once, at startup).
pub fn install() {
    bridge::install(vec![
        Hook::entry(program::win_main::FUNCTION, win_main_started),
        inventory::inventory_close::replace(inventory_close::close),
        chest::chest_take_items::replace(chest_take::take),
        battle::enemy_turn_mode_update::replace(|_mode| enemy_turn::update()),
        battle::aim_mode_update::replace(|mode| aim::update(mode, &aim::AIM)),
        battle::target_ground_mode_update::replace(|mode| aim::update(mode, &aim::TARGET_GROUND)),
        battle::step_mode_update::replace(|mode| aim::update(mode, &aim::STEP)),
        battle::give_item_mode_update::replace(|mode| aim::update(mode, &aim::GIVE_ITEM)),
        battle::battle_give_item_mode_update::replace(|mode| aim::update(mode, &aim::BATTLE_GIVE_ITEM)),
        battle::battle_use_item_mode_update::replace(|mode| aim::update(mode, &aim::BATTLE_USE_ITEM)),
        battle::use_item_mode_update::replace(|mode| {
            // The use mode's original, called by item_reuse.rs itself (aim.rs has already looked).
            if item_reuse::calling_original() {
                return Flow::RunOriginal;
            }
            match aim::update(mode, &aim::USE_ITEM) {
                Flow::RunOriginal => raw::legacy(item_reuse::update),
                done => done,
            }
        }),
        // The game's own cursor drawn by our call (widescreen.rs, draw_over_panel): as is.
        raw::replace(sprites::draw_sprite_frame::FUNCTION, |c| {
            let function = raw::address(sprites::draw_sprite_frame::FUNCTION);
            if widescreen::calling_original(function) {
                false
            } else {
                if state().trace_sprites {
                    studies::trace_sprite(c);
                }
                wide_menu::slot_picture(c) || portrait::bars(c) || cursor::draw_sprite_frame(c)
            }
        }),
        // The loading screen is 640 wide (widescreen.rs: the fade before it was wide).
        // The 3D fonts' fields, if not made yet, while the screen shows (text_edges.rs).
        raw::replace(location::start_loading_animation::FUNCTION, |c| {
            widescreen::before_loading(c);
            widescreen::after_draw();
            text_edges::precache_fonts(c);
            loading::start()
        }),
        raw::replace(location::location_frame_thunk::FUNCTION, |c| widescreen::location_frame_outside(c)),
        // A location has loaded: the panel hidden with Space comes back (hud_restore.rs).
        raw::replace(location::stop_loading_animation::FUNCTION, |_c| {
            hud_restore::restore("location loaded");
            loading::stop()
        }),
        raw::replace(panel::item_list_update::FUNCTION, |c| widescreen::interface(c, widescreen::ITEM_LIST_UPDATE) || item_list::update(c)),
        raw::replace(panel::battle_panel_draw::FUNCTION, |c| {
            let function = raw::address(panel::battle_panel_draw::FUNCTION);
            widescreen::interface(c, function)
        }),
        raw::replace(battle::battle_panel_update::FUNCTION, |c| {
            let function = raw::address(battle::battle_panel_update::FUNCTION);
            widescreen::interface(c, function)
        }),
        raw::replace(battle::panel_portrait_at_mouse::FUNCTION, |c| {
            let function = raw::address(battle::panel_portrait_at_mouse::FUNCTION);
            widescreen::interface(c, function)
        }),
        raw::replace(panel::stats_popup_update::FUNCTION, |c| {
            let function = raw::address(panel::stats_popup_update::FUNCTION);
            popup_slide::update(c, function)
        }),
        raw::replace(panel::weapon_skills_update::FUNCTION, |c| {
            let function = raw::address(panel::weapon_skills_update::FUNCTION);
            popup_slide::update(c, function)
        }),
        raw::replace(panel::stats_popup_draw::FUNCTION, |c| widescreen::level_up_draw(c)),
        raw::replace(battle::game_over_start::FUNCTION, |c| widescreen::game_over_start(c)),
        raw::replace(canvas::draw_menu_text::FUNCTION, |c| widescreen::game_over_text(c)),
        raw::replace(menu::menu_draw_items::FUNCTION, |c| {
            let function = raw::address(menu::menu_draw_items::FUNCTION);
            wide_menu::draw_wrapper(c, function)
        }),
        raw::replace(menu::menu_draw_shadows::FUNCTION, |c| {
            let function = raw::address(menu::menu_draw_shadows::FUNCTION);
            wide_menu::draw_wrapper(c, function)
        }),
        raw::replace(menu::menu_draw_title::FUNCTION, |c| {
            let function = raw::address(menu::menu_draw_title::FUNCTION);
            wide_menu::draw_wrapper(c, function)
        }),
        raw::replace(menu::menu_draw_software::FUNCTION, |c| {
            let function = raw::address(menu::menu_draw_software::FUNCTION);
            wide_menu::draw_wrapper(c, function)
        }),
        raw::replace(menu::main_menu_update::FUNCTION, |c| console::start_level(c) || wide_menu::update(c)),
        raw::replace(menu::menu_shadow_offset::FUNCTION, |c| wide_menu::shadow_offset(c)),
        raw::replace(canvas::blit_surface_rect::FUNCTION, |c| wide_menu::slot_picture(c)),
        raw::replace(sprites::draw_sprite::FUNCTION, |c| wide_menu::draw_sprite(c)),
        raw::replace(sound::sound_place_volume_pan::FUNCTION, |c| widescreen::sound_centre(c)),
        raw::replace(bridge::camera::camera_ease_to_point::FUNCTION, |c| {
            let function = raw::address(bridge::camera::camera_ease_to_point::FUNCTION);
            widescreen::camera_ease(c, function)
        }),
        raw::replace(bridge::camera::camera_ease_between::FUNCTION, |c| {
            let function = raw::address(bridge::camera::camera_ease_between::FUNCTION);
            widescreen::camera_ease(c, function)
        }),
        raw::replace(bridge::camera::camera_glide_init::FUNCTION, |c| {
            let function = raw::address(bridge::camera::camera_glide_init::FUNCTION);
            widescreen::camera_move(c, function)
        }),
        raw::replace(bridge::camera::camera_move_to::FUNCTION, |c| {
            let function = raw::address(bridge::camera::camera_move_to::FUNCTION);
            widescreen::camera_move(c, function)
        }),
        raw::replace(fades::screen_copy::FUNCTION, |c| {
            let function = raw::address(fades::screen_copy::FUNCTION);
            widescreen::without_mmx(c, function)
        }),
        raw::replace(fades::screen_copy_for_fade::FUNCTION, |c| {
            let function = raw::address(fades::screen_copy_for_fade::FUNCTION);
            widescreen::without_mmx(c, function)
        }),
        raw::replace(fades::screen_copy_for_fade_2::FUNCTION, |c| {
            let function = raw::address(fades::screen_copy_for_fade_2::FUNCTION);
            widescreen::without_mmx(c, function)
        }),
        raw::replace(fades::fade_draw::FUNCTION, |c| {
            let function = raw::address(fades::fade_draw::FUNCTION);
            widescreen::without_mmx(c, function)
        }),
        raw::replace(panel::item_list_draw::FUNCTION, |c| item_list::draw(c)),
        raw::replace(heroes::draw_portrait::FUNCTION, |c| portrait::draw(c)),
        raw::replace(sprites::sprite_shadow_draw::FUNCTION, |c| direct3d::shadow_drawn(c)),
        raw::replace(bridge::effects::particle_hit_init::FUNCTION, |c| blood::init(c)),
        raw::replace(bridge::effects::particles_update::FUNCTION, |c| {
            let function = raw::address(bridge::effects::particles_update::FUNCTION);
            blood::tick_or_draw(c, function)
        }),
        raw::replace(bridge::effects::particles_draw::FUNCTION, |c| {
            let function = raw::address(bridge::effects::particles_draw::FUNCTION);
            blood::tick_or_draw(c, function)
        }),
        raw::replace(battle::facing_arrows_draw::FUNCTION, |c| facing_arrows::draw(c)),
        raw::replace(battle::selection_brackets_draw::FUNCTION, |c| selection_brackets::draw(c)),
        raw::replace(sprites::sprite_draw_world::FUNCTION, |c| {
            let function = raw::address(sprites::sprite_draw_world::FUNCTION);
            effects::draw_call(c, function)
        }),
        raw::replace(models::model_transform_matrix::FUNCTION, |c| {
            let function = raw::address(models::model_transform_matrix::FUNCTION);
            effects::draw_call(c, function)
        }),
        raw::replace(models::set_model_transform::FUNCTION, |c| {
            let function = raw::address(models::set_model_transform::FUNCTION);
            effects::draw_call(c, function)
        }),
        raw::replace(interface::item_tooltip_set::FUNCTION, |c| item_tooltip::show(c)),
        raw::replace(canvas::draw_menu_char::FUNCTION, |c| text_edges::draw_char(c)),
        raw::replace(canvas::menu_font_new::FUNCTION, |c| text_edges::font_new(c)),
        raw::replace(interface::tooltip_draw::FUNCTION, |c| {
            widescreen::over_panel(c, |c| {
                quick_save::draw_toast(c);
                item_tooltip::draw(c)
            })
        }),
        raw::replace(battle::battle_summary_start::FUNCTION, |c| widescreen::battle_summary_start(c)),
        raw::replace(battle::battle_summary_update::FUNCTION, |c| widescreen::battle_summary_place(c)),
        raw::replace(battle::battle_summary_draw::FUNCTION, |c| widescreen::battle_summary_place(c)),
        raw::replace(battle::message_draw::FUNCTION, |c| widescreen::message_draw(c)),
        raw::replace(canvas::screen_rect_draw::FUNCTION, |c| widescreen::game_over_picture(c)),
        raw::replace(dialogue::dialogue_draw::FUNCTION, |c| {
            let function = raw::address(dialogue::dialogue_draw::FUNCTION);
            widescreen::dialogue_draw(c, function)
        }),
        raw::replace(dialogue::dialogue_box_draw::FUNCTION, |c| {
            let function = raw::address(dialogue::dialogue_box_draw::FUNCTION);
            widescreen::dialogue_draw(c, function)
        }),
        raw::replace(interface::cursor_text_draw::FUNCTION, |c| {
            let function = raw::address(interface::cursor_text_draw::FUNCTION);
            widescreen::draw_over_panel(c, function, 1)
        }),
        raw::replace(heroes::party_refresh::FUNCTION, |c| party::refresh(c)),
        raw::replace(world::world_object_remove::FUNCTION, |c| party::removed(c)),
        raw::replace(menu::build_main_menu::FUNCTION, |c| continue_game::build_menu(c)),
        raw::replace(menu::menu_refresh::FUNCTION, |c| quick_save::refresh_menu(c)),
        // The location's tick (zoom_step, the projection, actors): the base zoom first.
        raw::replace(location::debug_keys_update::FUNCTION, |c| {
            widescreen::sync_zoom();
            quick_save::frame(c)
        }),
        // A battle or cutscene starting or ending shows the hidden panel (hud_restore.rs).
        raw::replace(program::draw_screen::FUNCTION, |c| {
            hud_restore::frame();
            ui_mouse::draw_screen(c)
        }),
        raw::replace(bridge::camera::camera_update_view::FUNCTION, |c| widescreen::update_view(c)),
        raw::replace(bridge::camera::zoom_to::FUNCTION, |c| widescreen::zoom_to(c)),
        raw::replace(battle::screen_to_ground::FUNCTION, |c| widescreen::screen_to_ground(c)),
        raw::replace(models::set_view_frustum::FUNCTION, |c| wide_menu::set_view_frustum(c)),
        raw::replace(renderer::lock_render_target::FUNCTION, |c| empty_locks::lock(c)),
        raw::replace(renderer::measure_zbuffer_depths::FUNCTION, |c| depth_calibration::measure(c)),
        raw::replace(shadows::shadow_project_caster::FUNCTION, |c| shadow_penumbra::caster(c)),
        raw::replace(shadows::shadow_texture_upload::FUNCTION, |c| shadow_penumbra::upload(c)),
        raw::replace(models::object_draw::FUNCTION, |c| {
            smooth_models::note_model(c);
            false
        }),
        raw::replace(models::mesh_faces_a::FUNCTION, |c| {
            let function = raw::address(models::mesh_faces_a::FUNCTION);
            studies::log_mesh(c, function);
            smooth_models::note_part(c);
            shadow_map::mesh_faces(c)
        }),
        raw::replace(models::mesh_faces_b::FUNCTION, |c| {
            let function = raw::address(models::mesh_faces_b::FUNCTION);
            studies::log_mesh(c, function);
            smooth_models::note_part(c);
            shadow_map::mesh_faces(c)
        }),
        raw::replace(shadows::shadow_fill_casters::FUNCTION, |c| shadow_map::skip_game_fill(c)),
        raw::replace(software::patch_span_lit_ztest_stipple::FUNCTION, |c| span_patch::patch(c)),
        raw::replace(bridge::console::console_keys_update::FUNCTION, |c| console::keys_update(c)),
        raw::replace(panel::panel_hero_changed::FUNCTION, |c| panel_hero::hero_changed(c)),
        raw::replace(video::play_video_file::FUNCTION, |c| video_skip::play_video_file(c)),
        raw::replace(bridge::input::key_pressed::FUNCTION, |c| video_skip::key_pressed(c)),
        raw::replace(shadows::shadow_texture_create::FUNCTION, |c| shadow_resolution::create(c)),
        raw::replace(sound::load_music::FUNCTION, |c| soundtrack::load_music(c)),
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

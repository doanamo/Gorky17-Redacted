//! The hooks: which runtime code runs when a game function starts (Source/Native/hooks.txt
//! lists the functions; the bridge checks at startup that every one has exactly one hook here).
//!
//! A typed hook gets the function's arguments and answers with a `Flow`: `RunOriginal` lets the
//! game's code run, `Done(result)` returns from the game function. When several features want
//! the same function, its one hook here calls them in order.
//!
//! The `raw::replace(area::name::FUNCTION, |c| …)` hooks belong to modules not yet ported to the
//! bridge's named items (Docs/TODO.md); they work on the registers and return true when they did
//! the function's work. Where such a hook also has ported parts, those are typed hooks made once
//! (the statics below) and run from it with `raw::run`.
//!
//! The bridge's `camera`, `console`, `effects` and `input` share their names with runtime modules,
//! so their functions are named with the `bridge::` path.

use crate::*;
use std::sync::LazyLock;
use bridge::{
    Flow, Hook, battle, canvas, chest, dialogue, fades, heroes, interface, inventory, location, menu, models, panel, program,
    raw, renderer, shadows, software, sound, sprites, video, world,
};

/// Typed parts of hooks that still have raw parts (run with `raw::run`), made once.
static LOADING_START: LazyLock<Hook> = LazyLock::new(|| {
    location::start_loading_animation::replace(|| {
        text_edges::precache_fonts();
        loading::start()
    })
});
/// A mesh part's faces: `--log-meshes` prints it, the smoothing notes the part, the shadow maps
/// take its faces.
fn mesh_faces(faces: Option<models::MeshFaces>, count: i32, function: &str) -> Flow {
    studies::log_mesh(faces, count, function);
    smooth_models::note_part(faces, count);
    shadow_map::mesh_faces(faces, count)
}
static ITEM_LIST_UPDATE: LazyLock<Hook> = LazyLock::new(|| panel::item_list_update::replace(item_list::update));
static ITEM_TOOLTIP_DRAW: LazyLock<Hook> = LazyLock::new(|| interface::tooltip_draw::replace(item_tooltip::draw));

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
        battle::use_item_mode_update::replace(|mode| match aim::update(mode, &aim::USE_ITEM) {
            Flow::RunOriginal => item_reuse::update(mode),
            done => done,
        }),
        sprites::draw_sprite_frame::replace(|set, x, y, frame, part| {
            if state().trace_sprites {
                studies::trace_sprite(set, x, y, frame);
            }
            // The slot picture's frame moved (wide_menu.rs), then the panel's marks (they never
            // take the call), then the cursor.
            let moved = wide_menu::slot_picture_x(x);
            portrait::bars(set, moved, y, frame, part);
            match cursor::draw(set, moved, y, frame, part) {
                Flow::RunOriginal if moved != x => {
                    sprites::draw_sprite_frame::original(set, moved, y, frame, part);
                    Flow::Done(())
                }
                flow => flow,
            }
        }),
        // The loading screen is 640 wide (widescreen.rs: the fade before it was wide).
        // The 3D fonts' fields, if not made yet, while the screen shows (text_edges.rs).
        raw::replace(location::start_loading_animation::FUNCTION, |c| {
            widescreen::before_loading(c);
            widescreen::after_draw();
            raw::run(&LOADING_START, c)
        }),
        raw::replace(location::location_frame_thunk::FUNCTION, |c| widescreen::location_frame_outside(c)),
        // A location has loaded: the panel hidden with Space comes back (hud_restore.rs).
        location::stop_loading_animation::replace(|| {
            hud_restore::restore("location loaded");
            loading::stop()
        }),
        raw::replace(panel::item_list_update::FUNCTION, |c| widescreen::interface(c, widescreen::ITEM_LIST_UPDATE) || raw::run(&ITEM_LIST_UPDATE, c)),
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
        panel::stats_popup_update::replace(popup_slide::update_stats),
        panel::weapon_skills_update::replace(popup_slide::update_weapon_skills),
        raw::replace(panel::stats_popup_draw::FUNCTION, |c| widescreen::level_up_draw(c)),
        raw::replace(battle::game_over_start::FUNCTION, |c| widescreen::game_over_start(c)),
        raw::replace(canvas::draw_menu_text::FUNCTION, |c| widescreen::game_over_text(c)),
        menu::menu_draw_items::replace(|| wide_menu::draw_wrapper(menu::menu_draw_items::original, false)),
        menu::menu_draw_shadows::replace(|| wide_menu::draw_wrapper(menu::menu_draw_shadows::original, false)),
        menu::menu_draw_title::replace(|| wide_menu::draw_wrapper(menu::menu_draw_title::original, false)),
        menu::menu_draw_software::replace(|| wide_menu::draw_wrapper(menu::menu_draw_software::original, true)),
        menu::main_menu_update::replace(|| match console::start_level() {
            Flow::RunOriginal => wide_menu::update(),
            done => done,
        }),
        menu::menu_shadow_offset::replace(wide_menu::shadow_offset),
        canvas::blit_surface_rect::replace(wide_menu::slot_picture),
        sprites::draw_sprite::replace(wide_menu::draw_sprite),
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
        panel::item_list_draw::replace(item_list::draw),
        heroes::draw_portrait::replace(portrait::draw),
        raw::replace(sprites::sprite_shadow_draw::FUNCTION, |c| direct3d::shadow_drawn(c)),
        bridge::effects::particle_hit_init::replace(blood::init),
        bridge::effects::particles_update::replace(blood::tick),
        bridge::effects::particles_draw::replace(blood::draw),
        battle::facing_arrows_draw::replace(facing_arrows::draw),
        battle::selection_brackets_draw::replace(selection_brackets::draw),
        sprites::sprite_draw_world::replace(effects::sprite),
        models::model_transform_matrix::replace(effects::model),
        models::set_model_transform::replace(effects::transform),
        interface::item_tooltip_set::replace(item_tooltip::show),
        canvas::draw_menu_char::replace(text_edges::draw_char),
        canvas::menu_font_new::replace(text_edges::font_new),
        raw::replace(interface::tooltip_draw::FUNCTION, |c| {
            widescreen::over_panel(c, |c| {
                quick_save::draw_toast();
                raw::run(&ITEM_TOOLTIP_DRAW, c)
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
        heroes::party_refresh::replace(party::refresh),
        world::world_object_remove::replace(party::removed),
        menu::build_main_menu::replace(continue_game::build_menu),
        menu::menu_refresh::replace(quick_save::refresh_menu),
        // The location's tick (zoom_step, the projection, actors): the base zoom first.
        location::debug_keys_update::replace(|| {
            widescreen::sync_zoom();
            quick_save::frame()
        }),
        // A battle or cutscene starting or ending shows the hidden panel (hud_restore.rs).
        program::draw_screen::replace(|| {
            hud_restore::frame();
            ui_mouse::draw_screen()
        }),
        raw::replace(bridge::camera::camera_update_view::FUNCTION, |c| widescreen::update_view(c)),
        raw::replace(bridge::camera::zoom_to::FUNCTION, |c| widescreen::zoom_to(c)),
        raw::replace(battle::screen_to_ground::FUNCTION, |c| widescreen::screen_to_ground(c)),
        models::set_view_frustum::replace(wide_menu::set_view_frustum),
        renderer::lock_render_target::replace(empty_locks::lock),
        renderer::measure_zbuffer_depths::replace(depth_calibration::measure),
        shadows::shadow_project_caster::replace(|this, ground, first, second, min, max, object, model| {
            studies::log_shadow_caster(ground, min, max, object);
            shadow_penumbra::caster(this, ground, first, second, min, max, object, model)
        }),
        shadows::shadow_texture_upload::replace(shadow_penumbra::upload),
        models::object_draw::replace(smooth_models::note_model),
        models::mesh_faces_a::replace(|faces, count, _| mesh_faces(faces, count, "mesh_faces_a")),
        models::mesh_faces_b::replace(|faces, count, _| mesh_faces(faces, count, "mesh_faces_b")),
        shadows::shadow_fill_casters::replace(shadow_map::skip_game_fill),
        software::patch_span_lit_ztest_stipple::replace(span_patch::patch),
        bridge::console::console_keys_update::replace(console::keys_update),
        panel::panel_hero_changed::replace(panel_hero::hero_changed),
        video::play_video_file::replace(video_skip::play_video_file),
        bridge::input::key_pressed::replace(video_skip::key_pressed),
        shadows::shadow_texture_create::replace(shadow_resolution::create),
        sound::load_music::replace(soundtrack::load_music),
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

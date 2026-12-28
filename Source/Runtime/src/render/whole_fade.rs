//! whole_fade.rs: a model drawn see-through fades as one solid thing, with no face showing
//! through the faces in front of it (Metal).
//!
//! **The original:** the items pulsing near a hero (`item_draw`) and a dying enemy's body
//! (`character_draw_fading`) are drawn in blend mode 2, each face laid over the picture by the
//! model's alpha, face after face as the model lists them, writing depth. A face behind one drawn
//! before it is hidden, one drawn first shows through the faces later in front of it: the faces
//! show as a patchwork, more of them the finer the model.
//!
//! **How:** such an `object_draw` runs twice: first with only its depths written
//! (`ModelPass::Depths`), then with its colours where those depths are nearest
//! (`ModelPass::Front`), so only the model's front surface is laid over the picture. The flip
//! puts the renderer back to `Normal`, should a game exception jump over the second call.
//!
//! **Its light:** a dying body is drawn in the location's late pass, when the frame's shadows, clouds,
//! mist and most fires are laid over the picture already, and it lost all of them as its fade began: in
//! a dark or misty place it lit up at once. So between the two draws they are worked out again
//! for it alone, by the depths just drawn, and its colours are drawn with them. The weapon in its
//! hands is a model of its own and gets the same.
//!
//! The Software Renderer (`--no-metal`) and `--no-whole-fades` draw as the original.

use std::cell::Cell;

use bridge::characters::{BODY_DRAW, WEAPON_DRAW};
use bridge::items::ITEM_PULSE_DRAW;
use bridge::models::{AnimationPlayer, Model, SHADOW_PASS, object_draw};
use bridge::renderer::{BLEND_ALPHA, BLEND_MODE};
use bridge::{Flow, caller};

use crate::render::renderer::ModelPass;
use crate::render::shadows::map;

thread_local! {
    /// A dying body, or its weapon, is drawn as a whole.
    static BODY: Cell<bool> = const { Cell::new(false) };
}

/// Whether what is drawn now is a dying body faded as a whole, or the weapon in its hands.
pub fn drawing_body() -> bool {
    BODY.get()
}

/// A frame is over: so is what a game exception may have cut short.
pub fn frame_over() {
    BODY.set(false);
}

/// Hook on `object_draw`: a model drawn see-through, drawn as a whole.
pub fn draw(model: Model, player: Option<AnimationPlayer>, pose_box: i32, flag: u32, first: i32, last: i32) -> Flow {
    let from = caller();
    if crate::state().layered_fades
        || SHADOW_PASS.get() != 0
        || BLEND_MODE.get() != BLEND_ALPHA
        || !(from == ITEM_PULSE_DRAW || from == BODY_DRAW || from == WEAPON_DRAW)
        || crate::state().ddraw.metal.is_none()
    {
        return Flow::RunOriginal;
    }
    let late = crate::render::flame::owner().filter(|_| map::is_light_laid() && !crate::render::original_look::drawing());
    set(ModelPass::Depths);
    BODY.set(late.is_some());
    if let Some(who) = late {
        map::fading_starts(who.object(), from == BODY_DRAW);
    }
    object_draw::original(model, player, pose_box, flag, first, last);
    let seen = crate::state().ddraw.metal.as_ref().is_some_and(|m| m.own_seen());
    if late.is_some() && seen {
        crate::render::mist::on_fading(map::fading_light());
        if let Some(m) = crate::state().ddraw.metal.as_mut() {
            m.own_fire();
        }
    }
    map::fading_ends();
    set(ModelPass::Front);
    object_draw::original(model, player, pose_box, flag, first, last);
    set(ModelPass::Normal);
    BODY.set(false);
    Flow::Done(())
}

fn set(pass: ModelPass) {
    if let Some(r) = crate::state().ddraw.metal.as_mut() {
        r.set_model_pass(pass);
    }
}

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
//! The Software Renderer (`--no-metal`) and `--no-whole-fades` draw as the original.

use bridge::characters::BODY_DRAW;
use bridge::items::ITEM_PULSE_DRAW;
use bridge::models::{Model, SHADOW_PASS, object_draw};
use bridge::renderer::{BLEND_ALPHA, BLEND_MODE};
use bridge::{Flow, caller};

use crate::render::renderer::ModelPass;

/// Hook on `object_draw`: a model drawn see-through, drawn as a whole.
pub fn draw(model: Model, first: u32, second: u32, third: u32, fourth: u32, fifth: u32) -> Flow {
    let from = caller();
    if crate::state().layered_fades
        || SHADOW_PASS.get() != 0
        || BLEND_MODE.get() != BLEND_ALPHA
        || !(from == ITEM_PULSE_DRAW || from == BODY_DRAW)
        || crate::state().ddraw.metal.is_none()
    {
        return Flow::RunOriginal;
    }
    for pass in [ModelPass::Depths, ModelPass::Front] {
        set(pass);
        object_draw::original(model, first, second, third, fourth, fifth);
    }
    set(ModelPass::Normal);
    Flow::Done(())
}

fn set(pass: ModelPass) {
    if let Some(r) = crate::state().ddraw.metal.as_mut() {
        r.set_model_pass(pass);
    }
}

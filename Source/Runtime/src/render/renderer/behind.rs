//! The location drawn behind the inventory (game/widescreen/behind_inventory.rs): the game draws it
//! into the back surface as ever, whose twin and memory are the inventory's meanwhile. So for that
//! drawing the surface gets a twin and a picture in memory of the location's own, kept from one
//! frame to the next as those two go together (`paint_pixels` compares them), and then the
//! inventory's back. The Z-buffer is the location's alone.

use super::{Mem, Renderer, Target, cols, write_picture};
use crate::platform::mac::display::{Behind, Columns, SharedTexture};

#[derive(Default)]
pub(super) struct Location {
    /// Its twin and the back surface's memory with it, between two of its drawings.
    pub(super) target: Option<Target>,
    memory: Vec<u16>,
    /// The inventory's, while the location is drawn.
    aside: Option<(Option<Target>, Vec<u16>)>,
    /// The frame drawn, for the next Flip.
    pub(super) frame: Option<Behind>,
}

impl Renderer {
    /// The location is drawn into `back` from here on, until `end_behind`.
    pub fn begin_behind(&mut self, back: Mem) {
        self.settle_light();
        self.end_pass();
        let inventory = self.target_index(back.surface).map(|i| self.targets.remove(i));
        let memory = self.read_pooled(back);
        if let Some(mut location) = self.behind.target.take() {
            location.surface = back.surface;
            location.interface = false;
            self.targets.push(location);
            write_picture(back.pixels, back.pitch, &self.behind.memory);
        }
        self.behind.aside = Some((inventory, memory));
    }

    /// The location is drawn: a copy for the window, and `back` is the inventory's again.
    pub fn end_behind(&mut self, back: Mem) {
        let Some((inventory, memory)) = self.behind.aside.take() else { return };
        // As at a Flip (`flip`).
        self.leave_still();
        self.settle_light();
        self.end_frame();
        self.outline_objects.clear();
        self.effect_lights.models.clear();
        if let Some(i) = self.target_index(back.surface) {
            let (texture, frame) = self.copy_for_window(i);
            let columns = Columns { width: (crate::game::widescreen::active() as usize).min(cols()), of: cols() };
            self.behind.frame = Some(Behind { texture: SharedTexture(texture), frame, columns });
            self.behind.target = Some(self.targets.remove(i));
            let old = std::mem::take(&mut self.behind.memory);
            self.behind.memory = self.read_pooled(back);
            self.recycle([old, Vec::new()]);
        }
        write_picture(back.pixels, back.pitch, &memory);
        self.recycle([memory, Vec::new()]);
        self.targets.extend(inventory);
    }
}

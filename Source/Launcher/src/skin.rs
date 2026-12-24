//! The launcher's look: the game's own menu frames (art.rs) drawn around egui's widgets, whose
//! text stays egui's. A game pixel is a point. A frame is drawn in nine parts: its corners as they
//! are, its sides and middle repeated (every other time mirrored, so no edge shows) to any size.

use crate::art::{self, Art, Picture};
use eframe::egui::{self, Color32, Rect, Response, Ui, Vec2, pos2, vec2};
use std::path::Path;

/// The colours of the game's frames, also for what has no picture of its own (menus, tooltips, the
/// screen that asks for the game's folder).
pub const TAN: Color32 = Color32::from_rgb(214, 190, 142);
const DARK_TAN: Color32 = Color32::from_rgb(92, 82, 62);
const TEXT: Color32 = Color32::from_rgb(214, 212, 204);
const CONCRETE: Color32 = Color32::from_rgb(34, 35, 34);

/// A colour drawn over a picture as it is, and how dark the parts behind the window's middle are.
const PLAIN: Color32 = Color32::WHITE;
const BACKDROP: Color32 = Color32::from_gray(120);
/// The concrete in a field.
pub const FIELD: Color32 = Color32::from_gray(150);

/// The middle frame's sides, in points: its border, the scroll bar on its right included.
const FRAME: Sides = Sides { left: 17.0, top: 16.0, right: 32.0, bottom: 16.0 };
/// The scroll bar in the frame: the height of its arrows with the border beyond them, and its left
/// edge and width from the frame's right side.
const ARROW: f32 = 34.0;
const BAR_LEFT: f32 = 32.0;
const BAR_WIDTH: f32 = 17.0;

/// The room around a tab's name, on its plate.
const TAB_PADDING: Vec2 = vec2(13.0, 8.0);

/// The logo's size in the main menu, and the room around it for its shadow.
const LOGO: Vec2 = vec2(400.0, 132.0);
const LOGO_ROOM: f32 = 12.0;

#[derive(Clone, Copy)]
struct Sides {
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
}

impl Sides {
    const fn same(side: f32) -> Sides {
        Sides { left: side, top: side, right: side, bottom: side }
    }
}

/// A picture and the width of the sides that are drawn as they are: a little more than the border,
/// so none of it shows where the middle is repeated.
struct Piece {
    texture: egui::TextureHandle,
    sides: Sides,
}

/// One part of an axis: from where to where on the screen, and in the picture.
type Span = ((f32, f32), (f32, f32));

/// An axis of a nine-part frame: `from`..`to` on the screen filled by a picture `size` long, whose
/// first `before` and last `after` are drawn once and the rest repeated, every other time mirrored.
fn spans(from: f32, to: f32, size: f32, before: f32, after: f32) -> Vec<Span> {
    // Too short for both sides: each gives way alike.
    let shrink = ((to - from) / (before + after).max(1.0)).min(1.0);
    let (start, end) = (from + before * shrink, to - after * shrink);
    let middle = size - before - after;
    let mut out = vec![((from, start), (0.0, before))];
    let (mut at, mut mirrored) = (start, false);
    while middle > 0.0 && at < end - 0.01 {
        let length = middle.min(end - at);
        let source = if mirrored { (size - after, size - after - length) } else { (before, before + length) };
        out.push(((at, at + length), source));
        at += length;
        mirrored = !mirrored;
    }
    out.push(((end, to), (size - after, size)));
    out.retain(|((a, b), _)| b > a);
    out
}

impl Piece {
    fn new(ctx: &egui::Context, name: &str, picture: &Picture, sides: Sides) -> Piece {
        Piece { texture: texture(ctx, name, picture), sides }
    }

    /// The picture over `rect`, multiplied by `tint`.
    fn shape(&self, rect: Rect, tint: Color32) -> egui::Shape {
        let size = self.texture.resolution_vec2();
        let across = spans(rect.left(), rect.right(), size.x, self.sides.left, self.sides.right);
        let down = spans(rect.top(), rect.bottom(), size.y, self.sides.top, self.sides.bottom);
        let mut mesh = egui::Mesh::with_texture(self.texture.id());
        for &((top, bottom), (v0, v1)) in &down {
            for &((left, right), (u0, u1)) in &across {
                let uv = Rect { min: pos2(u0 / size.x, v0 / size.y), max: pos2(u1 / size.x, v1 / size.y) };
                mesh.add_rect_with_uv(Rect { min: pos2(left, top), max: pos2(right, bottom) }, uv, tint);
            }
        }
        mesh.into()
    }
}

fn texture(ctx: &egui::Context, name: &str, picture: &Picture) -> egui::TextureHandle {
    let pixels = picture.pixels.iter().map(|&[r, g, b, a]| Color32::from_rgba_premultiplied(r, g, b, a)).collect();
    ctx.load_texture(name, egui::ColorImage::new([picture.width, picture.height], pixels), egui::TextureOptions::LINEAR)
}

/// A section heading's height, and half the length of its chevron.
const SECTION_HEIGHT: f32 = 30.0;
const CHEVRON: f32 = 6.0;

/// What a widget is framed with.
#[derive(Clone, Copy)]
pub enum Look {
    /// A small button.
    Button,
    /// A screwed plate: a tab or a large button.
    Plate,
    /// A field something is typed into or picked in.
    Field,
}

pub struct Skin {
    frame: Piece,
    concrete: Piece,
    line: Piece,
    bar: Piece,
    plate: Piece,
    button: Piece,
    inset: Piece,
    handle: Piece,
    slot: Piece,
    tick: Piece,
    logo: egui::TextureHandle,
    logo_shadow: egui::TextureHandle,
}

impl Skin {
    /// The skin from the game in `folder`; Err: why its pictures can't be read, for the player.
    pub fn load(ctx: &egui::Context, folder: &Path) -> Result<Skin, String> {
        let Art { frame, concrete, line, bar, plate, button, inset, handle, slot, tick, logo, mut logo_glow } = art::load(folder)?;
        // The soft copy of the logo is drawn as its shadow: black, as opaque as it is bright.
        logo_glow.pixels.iter_mut().for_each(|p| *p = [0, 0, 0, p[0]]);
        let piece = |name: &str, picture: &Picture, sides: Sides| Piece::new(ctx, name, picture, sides);
        Ok(Skin {
            frame: piece("frame", &frame, Sides { left: 19.0, top: 40.0, right: 34.0, bottom: 42.0 }),
            concrete: piece("concrete", &concrete, Sides::same(0.0)),
            line: piece("line", &line, Sides::same(0.0)),
            bar: piece("bar", &bar, Sides { left: 20.0, top: 19.0, right: 22.0, bottom: 20.0 }),
            plate: piece("plate", &plate, Sides { left: 11.0, top: 11.0, right: 12.0, bottom: 11.0 }),
            button: piece("button", &button, Sides { left: 4.0, top: 4.0, right: 6.0, bottom: 5.0 }),
            inset: piece("inset", &inset, Sides::same(5.0)),
            handle: piece("handle", &handle, Sides::same(0.0)),
            slot: piece("slot", &slot, Sides::same(0.0)),
            tick: piece("tick", &tick, Sides::same(0.0)),
            logo: texture(ctx, "logo", &logo),
            logo_shadow: texture(ctx, "logo shadow", &logo_glow),
        })
    }

    /// The window's background: darkened concrete.
    pub fn backdrop(&self, ui: &Ui, rect: Rect) {
        ui.painter().add(self.concrete(rect, BACKDROP));
    }

    /// Concrete over `rect`: as wide as it (repeated across, its stains would show the mirroring),
    /// repeated down.
    fn concrete(&self, rect: Rect, tint: Color32) -> egui::Shape {
        let size = self.concrete.texture.resolution_vec2();
        let scale = (rect.width() / size.x).max(1.0);
        let across = rect.width() / (size.x * scale);
        let mut mesh = egui::Mesh::with_texture(self.concrete.texture.id());
        for ((top, bottom), (v0, v1)) in spans(rect.top(), rect.bottom(), size.y * scale, 0.0, 0.0) {
            let uv = Rect { min: pos2(0.0, v0 / (size.y * scale)), max: pos2(across, v1 / (size.y * scale)) };
            mesh.add_rect_with_uv(Rect { min: pos2(rect.left(), top), max: pos2(rect.right(), bottom) }, uv, tint);
        }
        mesh.into()
    }

    /// The thin frame around concrete.
    fn inset(&self, rect: Rect, tint: Color32) -> egui::Shape {
        egui::Shape::Vec(vec![self.concrete(rect.shrink(3.0), tint), self.inset.shape(rect, tint)])
    }

    /// The main menu's logo, centred.
    pub fn logo(&self, ui: &mut Ui) {
        ui.vertical_centered(|ui| {
            let (rect, _) = ui.allocate_exact_size(LOGO + Vec2::splat(2.0 * LOGO_ROOM), egui::Sense::hover());
            let logo = rect.shrink(LOGO_ROOM);
            let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            // The soft copy's letters take a smaller part of its picture than the logo's do.
            let shadow = Rect::from_center_size(logo.center() + vec2(4.0, 5.0), logo.size() * vec2(1.06, 1.46));
            ui.painter().image(self.logo_shadow.id(), shadow, whole, PLAIN);
            ui.painter().image(self.logo.id(), logo, whole, PLAIN);
        });
    }

    /// Adds a widget (which draws no frame of its own: `visuals`) with the game's frame behind it,
    /// over `tint`.
    pub fn framed(&self, ui: &mut Ui, look: Look, tint: Color32, add: impl FnOnce(&mut Ui) -> Response) -> Response {
        let behind = ui.painter().add(egui::Shape::Noop);
        let response = add(ui);
        let tint = if ui.is_enabled() && response.enabled() { tint } else { tint.gamma_multiply(0.5) };
        let shape = match look {
            Look::Button => self.button.shape(response.rect, tint),
            Look::Plate => self.plate.shape(response.rect, tint),
            Look::Field => self.inset(response.rect, tint),
        };
        ui.painter().set(behind, shape);
        response
    }

    pub fn button(&self, ui: &mut Ui, text: impl Into<egui::WidgetText>) -> Response {
        self.enabled_button(ui, true, text)
    }

    pub fn enabled_button(&self, ui: &mut Ui, enabled: bool, text: impl Into<egui::WidgetText>) -> Response {
        self.framed(ui, Look::Button, PLAIN, |ui| ui.add_enabled(enabled, egui::Button::new(text.into())))
    }

    /// A large screwed plate to click, `light` over its middle; greyed out while not `enabled`.
    pub fn large_button(&self, ui: &mut Ui, enabled: bool, text: egui::RichText, size: Vec2, light: Option<Color32>) -> Response {
        let behind = ui.painter().add(egui::Shape::Noop);
        let over = ui.painter().add(egui::Shape::Noop);
        let response = ui.add_enabled(enabled, egui::Button::new(text).min_size(size));
        ui.painter().set(behind, self.plate.shape(response.rect, if enabled { PLAIN } else { PLAIN.gamma_multiply(0.5) }));
        if let Some(light) = light.filter(|_| enabled) {
            ui.painter().set(over, egui::Shape::rect_filled(response.rect.shrink(9.0), 0.0, light));
        }
        response
    }

    /// The width of a row of tabs named `names`, `gap` apart.
    pub fn tabs_width(&self, ui: &Ui, names: &[String], gap: f32) -> f32 {
        let font = egui::TextStyle::Button.resolve(ui.style());
        let width = |name: &String| ui.painter().layout_no_wrap(name.clone(), font.clone(), TAN).size().x + 2.0 * TAB_PADDING.x;
        names.iter().map(width).sum::<f32>() + gap * names.len().saturating_sub(1) as f32
    }

    /// A tab's plate: lit when it is the one shown.
    pub fn tab(&self, ui: &mut Ui, selected: bool, text: &str) -> Response {
        let text = egui::RichText::new(text).color(if selected { Color32::WHITE } else { TAN });
        self.framed(ui, Look::Plate, if selected { PLAIN } else { Color32::from_gray(150) }, |ui| {
            ui.spacing_mut().button_padding = TAB_PADDING;
            ui.add(egui::Button::new(text))
        })
    }

    pub fn checkbox(&self, ui: &mut Ui, on: &mut bool, text: impl Into<egui::WidgetText>) -> Response {
        let size = self.slot.texture.resolution_vec2();
        ui.spacing_mut().icon_width = size.x;
        ui.spacing_mut().icon_spacing = 8.0;
        let response = ui.checkbox(on, text.into());
        // Over egui's own box, which is smaller.
        let slot = Rect::from_min_size(pos2(response.rect.left(), response.rect.center().y - size.y / 2.0), size);
        ui.painter().add(self.slot.shape(slot, if *on { PLAIN } else { Color32::from_gray(130) }));
        if *on {
            let at = slot.min + vec2(art::TICK_AT.0 as f32, art::TICK_AT.1 as f32);
            ui.painter().add(self.tick.shape(Rect::from_min_size(at, self.tick.texture.resolution_vec2()), PLAIN));
        }
        response
    }

    /// A section's heading, with the steel line under it: a click anywhere on it opens or closes the
    /// section (the chevron on its left shows which), and with settings `changed` in it a button on
    /// its right reverts them. Returns whether to toggle the section and whether to revert it.
    pub fn section(&self, ui: &mut Ui, name: &str, open: bool, changed: usize) -> (bool, bool) {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), SECTION_HEIGHT), egui::Sense::hover());
        // Under the button, which is added later and so takes its own clicks.
        let header = ui.interact(rect, ui.scope_id().with(("section", name)), egui::Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        header.widget_info(|| egui::WidgetInfo::labeled(egui::Role::DisclosureTriangle, true, name));
        ui.ctx().accesskit_node_builder(header.id, |node| node.set_expanded(open));
        let color = if header.hovered() || header.has_focus() { Color32::WHITE } else { TEXT };
        let center = pos2(rect.left() + CHEVRON, rect.center().y);
        let (long, short) = (CHEVRON, CHEVRON / 2.0);
        let points = if open {
            vec![center + vec2(-long, -short), center + vec2(0.0, short), center + vec2(long, -short)]
        } else {
            vec![center + vec2(-short, -long), center + vec2(short, 0.0), center + vec2(-short, long)]
        };
        ui.painter().add(egui::Shape::line(points, egui::Stroke::new(2.0, color)));
        let title = if changed > 0 { ui.visuals().warn_fg_color } else { color };
        let font = egui::TextStyle::Heading.resolve(ui.style());
        ui.painter().text(pos2(rect.left() + 2.0 * CHEVRON + 10.0, center.y), egui::Align2::LEFT_CENTER, name, font, title);
        let mut revert = false;
        if changed > 0 {
            let right = egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::right_to_left(egui::Align::Center));
            let mut ui = ui.new_child(right);
            revert = self.button(&mut ui, "Revert").on_hover_text("Every setting in this section back to its default").clicked();
            ui.add(egui::Label::new(egui::RichText::new(format!("{changed} changed")).weak()).selectable(false).sense(egui::Sense::empty()));
        }
        self.separator(ui);
        (header.clicked(), revert)
    }

    /// The steel line under a heading.
    pub fn separator(&self, ui: &mut Ui) {
        let height = self.line.texture.resolution_vec2().y;
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), egui::Sense::hover());
        ui.painter().add(self.line.shape(rect, PLAIN));
    }

    /// A row of a list (a save, a replay) in a thin frame of its own.
    pub fn row(&self, ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
        let behind = ui.painter().add(egui::Shape::Noop);
        let shown = egui::Frame::new().inner_margin(12).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            add(ui);
        });
        ui.painter().set(behind, self.inset(shown.response.rect, PLAIN));
    }

    /// The bar at the window's bottom, behind what `add` puts in it.
    pub fn bar(&self, ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
        let behind = ui.painter().add(egui::Shape::Noop);
        let shown = egui::Frame::new().inner_margin(egui::Margin::symmetric(24, 18)).show(ui, add);
        ui.painter().set(behind, self.bar.shape(shown.response.rect, PLAIN));
    }

    /// The window's middle: the frame filling the room left, what `add` puts in it scrolled by the
    /// frame's own scroll bar. `id` keeps each tab's place.
    pub fn scrolled(&self, ui: &mut Ui, id: &str, add: impl FnOnce(&mut Ui)) {
        let rect = ui.available_rect_before_wrap();
        let inside = Rect::from_min_max(rect.min + vec2(FRAME.left, FRAME.top), rect.max - vec2(FRAME.right, FRAME.bottom));
        ui.painter().add(self.concrete(inside, PLAIN));
        ui.painter().add(self.frame.shape(rect, PLAIN));
        // The scroll bar acts first (on where the content was last laid out), so the content moves
        // in the frame of the drag.
        let area = egui::ScrollArea::vertical().id_salt(id).auto_shrink(false).scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden);
        let memory = ui.scope_id().with(("scrolled", id));
        let (offset, content, room) = ui.data(|d| d.get_temp::<(f32, f32, f32)>(memory)).unwrap_or_default();
        let moved = self.scroll_bar(ui, id, rect, offset, (content - room).max(0.0), room);
        let area = if let Some(offset) = moved { area.vertical_scroll_offset(offset) } else { area };
        let mut middle = ui.new_child(egui::UiBuilder::new().max_rect(inside.shrink2(vec2(10.0, 0.0))));
        middle.shrink_clip_rect(inside);
        let shown = area.show(&mut middle, |ui| {
            ui.add_space(10.0);
            add(ui);
            ui.add_space(10.0);
        });
        let now = (shown.state.clamped_offset().y, shown.content_size.y, shown.inner_rect.height());
        if now != (offset, content, room) {
            ui.data_mut(|d| d.insert_temp(memory, now));
            ui.ctx().request_repaint();
        }
        ui.allocate_rect(rect, egui::Sense::hover());
    }

    /// The scroll bar at the right of the frame at `rect`, the content `offset` of at most `most`
    /// points down with `room` points of it shown: its handle and arrows. The offset it was moved to.
    fn scroll_bar(&self, ui: &mut Ui, id: &str, rect: Rect, offset: f32, most: f32, room: f32) -> Option<f32> {
        if most <= 0.0 {
            return None;
        }
        let left = rect.right() - BAR_LEFT;
        let bar = Rect::from_min_max(pos2(left, rect.top() + ARROW), pos2(left + BAR_WIDTH, rect.bottom() - ARROW));
        let size = self.handle.texture.resolution_vec2();
        let travel = (bar.height() - size.y).max(1.0);
        let mut moved = None;
        for (name, from, step) in [("up", bar.top() - BAR_WIDTH, -60.0), ("down", bar.bottom(), 60.0)] {
            let arrow = Rect::from_min_size(pos2(left, from), Vec2::splat(BAR_WIDTH));
            let response = ui.interact(arrow, ui.scope_id().with((id, name)), egui::Sense::click());
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Scroll {name}")));
            if response.hovered() {
                ui.painter().rect_filled(arrow, 0.0, Color32::from_white_alpha(20));
            }
            if response.clicked() {
                moved = Some(offset + step);
            }
        }
        let handle_top = |offset: f32| bar.top() + travel * (offset / most).clamp(0.0, 1.0);
        let track = ui.interact(bar, ui.scope_id().with((id, "track")), egui::Sense::click_and_drag());
        // The handle is held where it was taken; a click beside it moves a page towards the click.
        let held = ui.scope_id().with((id, "held"));
        if let Some(pointer) = track.interact_pointer_pos() {
            let top = handle_top(offset);
            let on_handle = (top..=top + size.y).contains(&pointer.y);
            if track.is_pointer_button_down_on() && ui.input(|i| i.pointer.any_pressed()) {
                ui.data_mut(|d| if on_handle { d.insert_temp(held, pointer.y - top); } else { d.remove::<f32>(held); });
            }
            if let Some(grip) = ui.data(|d| d.get_temp::<f32>(held)) {
                if track.is_pointer_button_down_on() {
                    moved = Some((pointer.y - grip - bar.top()) / travel * most);
                }
            } else if track.clicked() {
                moved = Some(offset + if pointer.y < top { -room } else { room } * 0.9);
            }
        }
        let moved = moved.map(|offset| offset.clamp(0.0, most));
        let handle = Rect::from_min_size(pos2(bar.center().x - size.x / 2.0, handle_top(moved.unwrap_or(offset))), size);
        ui.painter().add(self.handle.shape(handle, PLAIN));
        moved
    }
}

/// A bar filled up to `fraction` (0 to 1) with the percentage over it, in the game's field frame, or
/// a plain one while there is no `skin`.
pub fn progress_bar(ui: &mut Ui, skin: Option<&Skin>, fraction: f32) {
    let bar = |ui: &mut Ui| {
        let (rect, response) = ui.allocate_exact_size(egui::vec2(320.0, 24.0), egui::Sense::hover());
        if skin.is_none() {
            ui.painter().rect_stroke(rect, 0.0, egui::Stroke::new(1.0, TAN.gamma_multiply(0.5)), egui::StrokeKind::Inside);
        }
        let room = rect.shrink(4.0);
        let filled = Rect::from_min_size(room.min, egui::vec2(room.width() * fraction.clamp(0.0, 1.0), room.height()));
        ui.painter().rect_filled(filled, 0.0, DARK_TAN);
        ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, format!("{:.0}%", fraction * 100.0), egui::TextStyle::Body.resolve(ui.style()), Color32::WHITE);
        response
    };
    match skin {
        Some(skin) => skin.framed(ui, Look::Field, FIELD, bar),
        None => bar(ui),
    };
}

/// egui's own look, to go with the game's frames: its widgets draw no frames (`Skin::framed` does),
/// only a light over those the pointer is on.
pub fn visuals() -> egui::Visuals {
    let mut visuals = egui::Visuals::dark();
    let tan = egui::Stroke::new(1.0, DARK_TAN);
    visuals.panel_fill = CONCRETE;
    visuals.window_fill = CONCRETE;
    visuals.window_stroke = tan;
    visuals.window_corner_radius = 0.into();
    visuals.menu_corner_radius = 0.into();
    visuals.extreme_bg_color = Color32::from_gray(14);
    visuals.warn_fg_color = Color32::from_rgb(255, 176, 64);
    visuals.error_fg_color = Color32::from_rgb(255, 110, 90);
    visuals.weak_text_color = Some(Color32::from_rgb(164, 162, 154));
    visuals.selection.bg_fill = DARK_TAN;
    visuals.selection.stroke = egui::Stroke::new(1.0, Color32::WHITE);
    let widgets = &mut visuals.widgets;
    widgets.noninteractive.fg_stroke.color = TEXT;
    widgets.noninteractive.bg_stroke = tan;
    let light = |alpha: u8| Color32::from_rgba_unmultiplied(TAN.r(), TAN.g(), TAN.b(), alpha);
    for (widget, fill) in [(&mut widgets.inactive, Color32::TRANSPARENT), (&mut widgets.hovered, light(28)), (&mut widgets.active, light(50)), (&mut widgets.open, light(28))] {
        widget.weak_bg_fill = fill;
        widget.bg_stroke = egui::Stroke::NONE;
        widget.corner_radius = 0.into();
    }
    visuals
}

#[cfg(test)]
mod tests {
    use super::spans;

    #[test]
    fn repeats_the_middle_mirrored() {
        // A picture 10 long with sides of 2 over 20 points: its middle 6 twice and a rest of 4.
        let out = spans(0.0, 20.0, 10.0, 2.0, 2.0);
        assert_eq!(out, [((0.0, 2.0), (0.0, 2.0)), ((2.0, 8.0), (2.0, 8.0)), ((8.0, 14.0), (8.0, 2.0)), ((14.0, 18.0), (2.0, 6.0)), ((18.0, 20.0), (8.0, 10.0))]);
        // No room for the middle: only the sides, each narrower.
        assert_eq!(spans(0.0, 2.0, 10.0, 2.0, 2.0), [((0.0, 1.0), (0.0, 2.0)), ((1.0, 2.0), (8.0, 10.0))]);
    }
}

//! The large view and what can lie behind its picture (Look+Background in Capio/BackgroundPanel.swift).
use super::Look;
use super::pods::PANEL_GAP;
use super::stage::Bed;
use crate::capture;
use crate::core::background_layout::BackgroundLayout;
use crate::core::geometry::Size;
use crate::core::shelf_plan::look_frame;
use crate::ui::{background_paint, background_panel};
use gtk::gio;
use gtk::prelude::*;
use image::RgbaImage;
use std::rc::Rc;

/// The long side of the picture of a background, which is all soft.
const BED: f64 = 480.0;

impl Look {
    /// With its marks, and on its background when it has one. That is painted off the GTK thread: a large picture takes a moment.
    pub(super) fn exported(&self) -> impl Future<Output = Option<RgbaImage>> + 'static {
        let picture = self.picture.as_ref().and_then(|p| Some((p.export()?, p.scale)));
        let style = self.background.as_ref().and_then(|b| b.style());
        async move {
            let (out, scale) = picture?;
            let Some(style) = style else { return Some(out) };
            gio::spawn_blocking(move || background_paint::render(&out, scale, &style)).await.ok()?.map_err(|e| eprintln!("capio: background: {e}")).ok()
        }
    }

    /// The picture is there: what is behind it can be made of it.
    pub(super) fn picture_is_read(self: &Rc<Self>, small: RgbaImage, is_cut: bool) {
        let Some(b) = &self.background else { return };
        b.found(&small, is_cut);
        self.small.replace(Some((small, is_cut)));
        if b.style().is_some() {
            self.background_changed();
        }
    }

    /// Another place for the picture, and something behind it.
    pub(super) fn background_changed(self: &Rc<Self>) {
        let (Some(b), Some(p)) = (&self.background, &self.picture) else { return };
        if self.leaving.get() {
            return;
        }
        // The panel takes room under the picture, never a part of it.
        let panel = if b.is_open() { f64::from(background_panel::HEIGHT + PANEL_GAP) } else { 0.0 };
        let room = Size::new(self.screen.w, self.screen.h - panel);
        let plain = look_frame(p.size, self.record.is_long(), room);
        let (all, bed) = match b.style() {
            Some(style) => {
                let small = self.small.borrow();
                // Of a long picture there is only a part to see; that part gets the edge.
                let seen = Size::new(p.size.w, p.size.h.min(p.size.w * plain.h / plain.w.max(1.0)));
                let layout = BackgroundLayout::new(seen, Some(p.size), &style, small.as_ref().is_some_and(|(_, is_cut)| *is_cut));
                let k = BED / layout.size.w.max(layout.size.h).max(1.0);
                let fill = background_paint::swatch(style.fill, small.as_ref().map(|(i, _)| i), Size::new(layout.size.w * k, layout.size.h * k));
                let Some(fill) = fill.map(|i| capture::pin::texture(&i).upcast()) else { return };
                (look_frame(layout.size, false, room), Some(Bed { layout, fill }))
            }
            None => (plain, None),
        };
        self.target.set(all);
        self.stage.move_to(all, bed);
        p.set_frame(self.stage.inner(&all), all);
        self.pods.set_background(b.is_open());
        self.marks_changed();
        self.root.queue_allocate();
    }
}

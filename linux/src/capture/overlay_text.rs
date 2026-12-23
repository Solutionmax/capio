//! A text mark that is being typed on the frozen screen: the field, and the tag its words will have.
use super::super::canvas_drawing::text_size;
use super::super::{render, style};
use super::Overlay;
use crate::core::annotation::{self, Rgba, Tool};
use crate::core::geometry::{Point, Rect};
use gtk::prelude::*;
use gtk::{gdk, glib, pango};

const PLACEHOLDER: &str = "Type, then Return";

impl Overlay {
    pub(super) fn begin_text(&self, at: Point) {
        let (_, high) = text_size("Hg", annotation::TEXT_SIZE, pango::Weight::Bold);
        let entry = gtk::Entry::new();
        entry.add_css_class("capio-text");
        entry.set_has_frame(false);
        entry.set_placeholder_text(Some(PLACEHOLDER));
        *self.text.borrow_mut() = Some((entry.clone(), Point::new(at.x, at.y - high / 2.0)));
        self.fit_text();
        self.root.add_overlay(&entry);
        let index = self.index;
        entry.connect_activate(move |_| {
            if let Some(o) = super::super::overlay(index) {
                o.commit_text();
            }
        });
        entry.connect_changed(move |_| {
            if let Some(o) = super::super::overlay(index) {
                o.fit_text();
            }
        });
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        keys.connect_key_pressed(move |_, keyval, _, _| {
            if keyval != gdk::Key::Escape {
                return glib::Propagation::Proceed;
            }
            // Esc while typing drops the text and goes back to the canvas.
            if let Some(o) = super::super::overlay(index) {
                o.drop_text();
            }
            glib::Propagation::Stop
        });
        entry.add_controller(keys);
        entry.grab_focus();
        self.redraw();
    }

    /// The tag the words that are being typed will have.
    pub(super) fn typing_tag(&self) -> Option<Rect> {
        let (entry, at) = self.text.borrow().clone()?;
        let words = entry.text();
        let words = if words.is_empty() { PLACEHOLDER } else { words.as_str() };
        Some(render::tag_rect(at, text_size(words, annotation::TEXT_SIZE, pango::Weight::Bold)))
    }

    pub(super) fn fit_text(&self) {
        let (Some(tag), Some((entry, _))) = (self.typing_tag(), self.text.borrow().clone()) else { return };
        dress(&entry, self.canvas.borrow().inks.get(Tool::Text));
        entry.set_size_request((tag.w - 2.0 * annotation::TAG_PADDING + 8.0).ceil() as i32, 28);
        self.redraw();
    }

    pub(super) fn commit_text(&self) {
        let Some((entry, anchor)) = self.text.borrow_mut().take() else { return };
        self.canvas.borrow_mut().commit_text(anchor, &entry.text());
        self.end_text(&entry);
    }

    pub(super) fn drop_text(&self) {
        let Some((entry, _)) = self.text.borrow_mut().take() else { return };
        self.end_text(&entry);
    }

    fn end_text(&self, entry: &gtk::Entry) {
        self.scene.grab_focus();
        self.root.remove_overlay(entry);
        self.tell_undo();
        self.redraw();
    }
}

/// The words in their colour. The hint keeps its own, light on the dark tag of a pale one.
pub(super) fn dress(entry: &gtk::Entry, color: Rgba) {
    let hint = pango::AttrList::new();
    hint.insert(pango::AttrFontDesc::new(&style::font(annotation::TEXT_SIZE, pango::Weight::Bold)));
    entry.set_attributes(&if entry.text().is_empty() { hint } else { style::entry_attributes(annotation::TEXT_SIZE, color) });
    if color.is_pale() {
        entry.add_css_class("pale");
    } else {
        entry.remove_css_class("pale");
    }
}

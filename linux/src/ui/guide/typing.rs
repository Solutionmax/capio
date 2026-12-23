//! The field on the page (`StepEditor` in Capio/StepCanvas.swift): no looks of its own, every letter where it is drawn when
//! nobody types.
use super::page;
use crate::capture::style as fonts;
use crate::core::geometry::{Point, Rect};
use crate::core::step_page::StepText;
use crate::ui::style;
use gtk::prelude::*;
use gtk::{gdk, glib};
use std::cell::Cell;
use std::rc::Rc;

/// How the typing ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    Done,
    /// Tab: on to the next text.
    Next,
}

pub struct Editor {
    pub view: gtk::TextView,
}

fn name(kind: StepText) -> &'static str {
    match kind {
        StepText::Head => "head",
        StepText::Title => "title",
        StepText::Note => "note",
    }
}

/// The three texts of a page as CSS, in the font of this Ubuntu.
fn css() -> String {
    let family = fonts::system_family();
    let one = |kind: StepText, weight: u32| {
        let color = crate::core::look::hex_text(kind.color());
        format!(
            "textview.guide-text.{0}, textview.guide-text.{0} text {{ font-family: \"{family}\"; font-size: {1}px; font-weight: {weight}; \
             letter-spacing: {2}px; color: {color}; background: none; caret-color: @accent; }}\n",
            name(kind),
            kind.size(),
            kind.tracking()
        )
    };
    [one(StepText::Head, 700), one(StepText::Title, 600), one(StepText::Note, 400)].concat()
        + "textview.guide-text text selection { background-color: alpha(@accent, 0.22); color: inherit; }\n"
}

impl Editor {
    pub fn new(kind: StepText, text: &str, width: f64, on_change: impl Fn(&str) + 'static, on_end: impl Fn(End) + 'static) -> Editor {
        thread_local!(static LOADED: Cell<bool> = const { Cell::new(false) });
        if !LOADED.replace(true) {
            style::add(&css());
        }
        let view = gtk::TextView::builder().wrap_mode(gtk::WrapMode::WordChar).accepts_tab(false).width_request(width as i32).build();
        view.set_halign(gtk::Align::Start);
        view.set_valign(gtk::Align::Start);
        view.add_css_class("guide-text");
        view.add_css_class(name(kind));
        let label = match kind {
            StepText::Head => "Name of the guide",
            StepText::Title => "What to do",
            StepText::Note => "Note",
        };
        view.update_property(&[gtk::accessible::Property::Label(label)]);
        space(&view, kind);
        let words = view.buffer();
        words.set_text(text);
        words.place_cursor(&words.end_iter());
        words.connect_changed(move |b| on_change(&b.text(&b.start_iter(), &b.end_iter(), false)));
        view.add_controller(keys(kind, Rc::new(on_end)));
        Editor { view }
    }

    /// `r` is where the words are drawn.
    pub fn place(&self, r: &Rect) {
        self.view.set_margin_start(r.x as i32);
        self.view.set_margin_top(r.y as i32);
        self.view.set_height_request(r.h as i32);
    }

    /// The caret goes where was clicked, once the field has its place. `p` from the top left of the words.
    pub fn put_caret(&self, p: Point) {
        let view = self.view.clone();
        glib::idle_add_local_once(move || {
            let (x, y) = view.window_to_buffer_coords(gtk::TextWindowType::Widget, p.x as i32, p.y as i32);
            let at = view.iter_at_location(x, y).unwrap_or_else(|| {
                // Right of the last word of a line: the end of that line.
                let (mut line, _) = view.line_at_y(y);
                if !line.ends_line() {
                    line.forward_to_line_end();
                }
                line
            });
            view.buffer().place_cursor(&at);
        });
    }
}

/// The lines as high as they are drawn, the letters at the same height in them.
fn space(view: &gtk::TextView, kind: StepText) {
    let layout = view.create_pango_layout(Some("Hg"));
    layout.set_font_description(Some(&page::font(kind)));
    let (high, first) = (layout.pixel_size().1, f64::from(layout.baseline()) / f64::from(gtk::pango::SCALE));
    let above = (page::baseline(&view.pango_context(), kind).2 - first).round() as i32;
    let extra = kind.line_height() as i32 - high;
    view.set_pixels_above_lines(above.max(0));
    view.set_pixels_below_lines((extra - above.max(0)).max(0));
    view.set_pixels_inside_wrap(extra.max(0));
}

/// Return is done, but in a note it is a new line and Ctrl Return is done. Esc too, and Tab goes on.
fn keys(kind: StepText, on_end: Rc<dyn Fn(End)>) -> gtk::EventControllerKey {
    let keys = gtk::EventControllerKey::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    keys.connect_key_pressed(move |_, key, _, state| {
        let is_control = state.contains(gdk::ModifierType::CONTROL_MASK);
        let end = match key {
            gdk::Key::Return | gdk::Key::KP_Enter if kind != StepText::Note || is_control => End::Done,
            gdk::Key::Escape => End::Done,
            gdk::Key::Tab => End::Next,
            _ => return glib::Propagation::Proceed,
        };
        // Not in the middle of a key of the field that goes.
        let on_end = on_end.clone();
        glib::idle_add_local_once(move || on_end(end));
        glib::Propagation::Stop
    });
    keys
}

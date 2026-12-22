//! What is new, in the update window (`NewsRow` in UpdateView.swift): a row per thing, the first few with a picture.
use crate::capture::icons::rounded;
use crate::core::annotation::Rgba;
use crate::core::update_notes::{Topic, UpdateNote};
use crate::ui::glyphs::{self, Glyph};
use crate::ui::settings_parts::melt;
use crate::ui::update_view::shade;
use gtk::prelude::*;

/// Only the first few rows have a picture; the rest is a line.
const PICTURES: usize = 3;

pub const CSS: &str = r#"
.upd-new { min-height: 26px; padding: 9px 16px; border-radius: 20px; background: @tile; box-shadow: inset 0 0 0 1px alpha(@pane_ink, 0.1); }
.upd-new.pictured { min-height: 52px; padding-left: 9px; }
.upd-new .name { font-size: 14px; font-weight: 600; }
"#;

pub fn rows(notes: &[UpdateNote]) -> gtk::Box {
    let list = gtk::Box::new(gtk::Orientation::Vertical, 9);
    list.set_margin_start(24);
    list.set_margin_end(24);
    for (i, n) in notes.iter().enumerate() {
        let row = news_row(n, i < PICTURES);
        melt(&row, i + 2);
        list.append(&row);
    }
    list
}

/// One thing that is new.
fn news_row(note: &UpdateNote, has_picture: bool) -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 15);
    row.add_css_class("upd-new");
    if has_picture {
        row.add_css_class("pictured");
        row.append(&picture(note.topic));
    }
    let words = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(2).hexpand(true).valign(gtk::Align::Center).build();
    let line = |text: &str, class: &str| {
        let l = gtk::Label::builder().label(text).xalign(0.0).wrap(true).build();
        l.add_css_class(class);
        words.append(&l);
    };
    if let Some(title) = &note.title {
        line(title, "name");
    }
    if !note.text.is_empty() {
        line(&note.text, if note.title.is_some() { "set-note" } else { "name" });
    }
    row.append(&words);
    row
}

/// A sign on a coloured tile that says what it is about.
fn picture(topic: Topic) -> gtk::DrawingArea {
    let area = gtk::DrawingArea::builder().content_width(78).content_height(52).valign(gtk::Align::Center).build();
    area.set_accessible_role(gtk::AccessibleRole::Presentation);
    let (glyph, top, bottom) = look(topic);
    area.set_draw_func(move |_, cr, w, h| {
        let (w, h) = (f64::from(w), f64::from(h));
        rounded(cr, 0.0, 0.0, w, h, 13.0);
        shade(cr, h, Rgba::hex(top), Rgba::hex(bottom));
        let _ = cr.fill();
        rounded(cr, 0.5, 0.5, w - 1.0, h - 1.0, 12.5);
        cr.set_source_rgba(1.0, 1.0, 1.0, 0.25);
        cr.set_line_width(1.0);
        let _ = cr.stroke();
        let (x, y) = ((w - 26.0) / 2.0, (h - 26.0) / 2.0);
        glyphs::draw(cr, glyph, x, y + 1.5, 26.0, Rgba::hex(0).with_alpha(0.14));
        glyphs::draw(cr, glyph, x, y, 26.0, Rgba::hex(0xFFFFFF));
    });
    area
}

fn look(topic: Topic) -> (Glyph, u32, u32) {
    match topic {
        Topic::Camera => (Glyph::Camera, 0xF08A6E, 0xD2553B),
        Topic::Clipboard => (Glyph::Clip, 0x7E7FF5, 0x4B4CD0),
        Topic::Page => (Glyph::Page, 0x4FA3B3, 0x1F6475),
        Topic::Sound => (Glyph::Sound, 0x45BE86, 0x17805A),
        Topic::Drawing => (Glyph::Pen, 0xE77AAE, 0xB83F7C),
        Topic::Look => (Glyph::Look, 0x5B7488, 0x223444),
        Topic::Recording => (Glyph::Video, 0xE98068, 0xB9432F),
        Topic::Sharing => (Glyph::Link, 0x62A8E8, 0x2A6DB8),
        Topic::Keys => (Glyph::Keys, 0x7F90A3, 0x465668),
        Topic::Updates => (Glyph::Fresh, 0x3FB59B, 0x137763),
        Topic::Other => (Glyph::Star, 0x9C7BEA, 0x6242B8),
    }
}

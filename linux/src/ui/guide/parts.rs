//! The icons of the step guide and of the background.
use crate::ui::paint::Painted;
use gtk::prelude::*;
use gtk::{gdk, gsk};

/// An icon of 20 by 20, lines of 1.6 with a soft fill behind them.
#[derive(Clone, Copy)]
pub struct Sign {
    pub line: &'static str,
    pub soft: &'static str,
}

pub const POINTER: Sign = Sign {
    line: "M7.4 7.4l8.8 3.3-3.8 1.6-1.6 3.9zM7 2.6v1.8M3.9 3.9l1.2 1.2M2.6 7h1.8M10.1 3.9L8.9 5.1M3.9 10.1l1.2-1.2",
    soft: "M7.4 7.4l8.8 3.3-3.8 1.6-1.6 3.9z",
};
pub const UNDO: Sign = Sign { line: "M7.5 4.5L4 8l3.5 3.5M4 8h7.5a4 4 0 0 1 0 8H8", soft: "" };
pub const PAUSE: Sign = Sign { line: "M7.2 5.4v9.2M12.8 5.4v9.2", soft: "" };
pub const PLAY: Sign = Sign { line: "M7 5v10l8-5z", soft: "M7 5v10l8-5z" };
pub const NOTE: Sign = Sign { line: "M4 5.5h12M4 9.5h7M4 13.5h5M14 10.5v6M11 13.5h6", soft: "" };
pub const UP: Sign = Sign { line: "M10 16V4.5M5.5 9L10 4.5 14.5 9", soft: "" };
pub const DOWN: Sign = Sign { line: "M10 4v11.5M5.5 11l4.5 4.5 4.5-4.5", soft: "" };
pub const TRASH: Sign = Sign { line: "M3.8 6h12.4M8 6V4.2h4V6M5.3 6l.7 9.8h8l.7-9.8", soft: "M5.3 6l.7 9.8h8l.7-9.8z" };
pub const COPY: Sign = Sign {
    line: "M9.3 7h4.9a2.3 2.3 0 0 1 2.3 2.3v4.9a2.3 2.3 0 0 1-2.3 2.3H9.3A2.3 2.3 0 0 1 7 14.2V9.3A2.3 2.3 0 0 1 9.3 7zM13 7V5.8a2.3 2.3 0 0 0-2.3-2.3H5.8a2.3 2.3 0 0 0-2.3 2.3v4.9A2.3 2.3 0 0 0 5.8 13H7",
    soft: "M9.3 7h4.9a2.3 2.3 0 0 1 2.3 2.3v4.9a2.3 2.3 0 0 1-2.3 2.3H9.3A2.3 2.3 0 0 1 7 14.2V9.3A2.3 2.3 0 0 1 9.3 7z",
};
pub const SHEET: Sign = Sign { line: "M5.5 3h6l3.5 3.5V17H5.5zM11.5 3v3.5H15M8 10.5h4.5M8 13.5h4.5", soft: "M5.5 3h6l3.5 3.5V17H5.5z" };
pub const CHECK: Sign = Sign { line: "M4.5 10.5l3.7 3.7 7.3-8", soft: "" };
const LID: &str = "M2.2 10C4 6.7 6.7 5 10 5s6 1.7 7.8 5c-1.8 3.3-4.5 5-7.8 5s-6-1.7-7.8-5z";
pub const HIDE: Sign = Sign { line: "M2.2 10C4 6.7 6.7 5 10 5s6 1.7 7.8 5c-1.8 3.3-4.5 5-7.8 5s-6-1.7-7.8-5zM7.6 10a2.4 2.4 0 1 0 4.8 0a2.4 2.4 0 1 0-4.8 0M4 16.5L16 3.5", soft: LID };

/// A picture on its background, and no background.
pub const FRAME: Sign = Sign {
    line: "M3 4.5h14v11H3zM6 7.5h8v5H6zM6.6 11.9l2.2-2.3 1.5 1.5 1-1 2.2 1.8",
    soft: "M3 4.5h14v11H3z",
};
pub const NONE: Sign = Sign { line: "M4 10a6 6 0 1 0 12 0a6 6 0 1 0-12 0M5.8 5.8l8.4 8.4", soft: "" };

impl Sign {
    /// In the colour of the text around it.
    pub fn image(self, side: i32) -> Painted {
        let w = Painted::new(side, side, move |me, s, w, _| self.draw(s, w, &me.color()));
        w.set_halign(gtk::Align::Center);
        w.set_valign(gtk::Align::Center);
        w
    }

    pub fn draw(self, s: &gtk::Snapshot, side: f32, color: &gdk::RGBA) {
        const SOFT: f32 = 0.26;
        s.save();
        s.scale(side / 20.0, side / 20.0);
        if let Some(p) = Some(self.soft).filter(|d| !d.is_empty()).and_then(|d| gsk::Path::parse(d).ok()) {
            s.append_fill(&p, gsk::FillRule::Winding, &color.with_alpha(color.alpha() * SOFT));
        }
        if let Ok(p) = gsk::Path::parse(self.line) {
            let stroke = gsk::Stroke::builder(1.6).line_cap(gsk::LineCap::Round).line_join(gsk::LineJoin::Round).build();
            s.append_stroke(&p, &stroke, color);
        }
        s.restore();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_can_be_drawn() {
        for s in [POINTER, UNDO, PAUSE, PLAY, NOTE, UP, DOWN, TRASH, COPY, SHEET, CHECK, HIDE, FRAME, NONE] {
            assert!(gsk::Path::parse(s.line).is_ok(), "{}", s.line);
            assert!(s.soft.is_empty() || gsk::Path::parse(s.soft).is_ok(), "{}", s.soft);
        }
    }
}

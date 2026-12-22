//! The line icons of settings and the update window: 20 x 20, 1.6 wide lines with a soft fill behind them, in the text
//! colour of the widget they are in. The Mac uses SF Symbols that look like these.
use crate::capture::icons;
use crate::core::annotation::Rgba;
use gtk::cairo;
use gtk::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Glyph {
    Sliders,
    Look,
    Photo,
    Video,
    Clip,
    Share,
    Keys,
    Fresh,
    Check,
    Down,
    Close,
    Less,
    More,
    Circle,
    Wide,
    Tall,
    Person,
    Camera,
    Arrow,
    Rectangle,
    Pen,
    Text,
    Highlight,
    Number,
    Page,
    Sound,
    Link,
    Star,
}

/// How a shape is drawn: a line of this width, the soft fill, both, or a full fill.
#[derive(Clone, Copy)]
enum Ink {
    Line(f64),
    Soft,
    Both,
    Full,
}
use Ink::*;

const LINE: Ink = Line(1.6);
const SOFT: f64 = 0.26;

enum Part {
    Path(&'static str, Ink),
    Round(f64, f64, f64, Ink),
    Rect(f64, f64, f64, f64, f64, Ink),
}
use Part::*;

const BODY: &str = "M2.8 7.6a2 2 0 0 1 2-2h1.4L7.6 3.8h4.8l1.4 1.8h1.4a2 2 0 0 1 2 2v6.3a2 2 0 0 1-2 2H4.8a2 2 0 0 1-2-2z";
const HORN: &str = "M3.2 8v4H6L10 15.2V4.8L6 8z";

fn parts(glyph: Glyph) -> Vec<Part> {
    match glyph {
        Glyph::Sliders => vec![
            Path("M3 6h7M14.5 6H17M3 14h2.5M10 14h7", LINE),
            Round(12.2, 6.0, 2.3, Both),
            Round(7.8, 14.0, 2.3, Both),
        ],
        Glyph::Look => vec![Round(10.0, 10.0, 7.0, Both), Path("M10 3a7 7 0 0 1 0 14z", Full)],
        Glyph::Photo => vec![Path(BODY, Both), Round(10.0, 10.5, 2.8, LINE)],
        Glyph::Video => vec![Rect(2.2, 4.8, 10.8, 10.4, 3.0, Both), Path("M13 9 17.6 6.3v7.4L13 11", LINE)],
        Glyph::Clip => vec![
            Rect(4.0, 4.2, 12.0, 13.0, 3.0, Both),
            Path("M7.5 4.2V3.6a1 1 0 0 1 1-1h3a1 1 0 0 1 1 1v2h-5zM7.3 9.7h5.4M7.3 13h3.4", LINE),
        ],
        Glyph::Share => vec![
            Path("M4 10h12v4.5a2.5 2.5 0 0 1-2.5 2.5h-7A2.5 2.5 0 0 1 4 14.5z", Soft),
            Path("M10 12V3M6.8 6 10 2.8 13.2 6M6.5 9H6a2 2 0 0 0-2 2v3.5A2.5 2.5 0 0 0 6.5 17h7a2.5 2.5 0 0 0 2.5-2.5V11a2 2 0 0 0-2-2h-.5", LINE),
        ],
        Glyph::Keys => vec![
            Rect(2.0, 5.0, 16.0, 10.5, 2.8, Both),
            Path("M5.5 8.5h.1M8.5 8.5h.1M11.5 8.5h.1M14.5 8.5h.1M7 12.2h6", LINE),
        ],
        Glyph::Fresh => vec![
            Round(10.0, 10.0, 7.0, Soft),
            Path("M16.5 8A7 7 0 0 0 4 6.5M3.5 12A7 7 0 0 0 16 13.5M4 3.2v3.5h3.5M16 16.8v-3.5h-3.5", LINE),
        ],
        Glyph::Check => vec![Path("M4.5 10.5 8.2 14.2 15.5 6.2", Line(2.3))],
        Glyph::Down => vec![Path("M5 8 10 13 15 8", Line(2.4))],
        Glyph::Close => vec![Path("M5.5 5.5 14.5 14.5M14.5 5.5 5.5 14.5", Line(2.2))],
        Glyph::Less => vec![Path("M5 10h10", Line(2.0))],
        Glyph::More => vec![Path("M5 10h10M10 5v10", Line(2.0))],
        Glyph::Circle => vec![Round(10.0, 10.0, 6.0, Both)],
        Glyph::Wide => vec![Rect(3.0, 5.0, 14.0, 10.0, 3.2, Both)],
        Glyph::Tall => vec![Rect(5.5, 3.0, 9.0, 14.0, 3.0, Both)],
        Glyph::Person => vec![Round(10.0, 6.8, 3.6, Full), Path("M2.8 18.5C2.8 14 6 12 10 12s7.2 2 7.2 6.5z", Full)],
        Glyph::Camera => vec![
            Round(10.0, 10.0, 7.3, Both),
            Round(10.0, 8.4, 2.5, LINE),
            Path("M5.2 15.2c.8-2.3 2.5-3.5 4.8-3.5s4 1.2 4.8 3.5", LINE),
        ],
        Glyph::Arrow => vec![Path("M4.5 15.5 15 5M8 4.8h7.2V12", LINE)],
        Glyph::Rectangle => vec![Rect(3.0, 4.2, 14.0, 11.6, 3.0, Both)],
        Glyph::Pen => vec![Path(
            "M3 14.5c2.2-6.5 4.3-9.5 5.8-9 2 .7-2.3 7.7-.3 8.5 1.6.6 2.9-3.7 4.5-3.3 1.2.3.2 2.7 1.3 3.1.8.3 1.7-.3 2.7-1.3",
            LINE,
        )],
        Glyph::Text => vec![Path("M4.5 6.8V4.5h11v2.3M10 4.5v11M7.8 15.5h4.4", LINE)],
        Glyph::Highlight => vec![Path("M12.1 3.8 16.2 7.9 9.2 14.9H5v-4.2z", Both), Path("M3.5 17.4h13", LINE)],
        Glyph::Number => vec![Round(10.0, 10.0, 7.2, Both), Path("M8.7 7.9 10.5 6.7v6.7", LINE)],
        Glyph::Page => vec![
            Path("M4.5 2.8h11v14.4h-11z", Soft),
            Path("M4.5 6V4.8a2 2 0 0 1 2-2h7a2 2 0 0 1 2 2V6M4.5 14v1.2a2 2 0 0 0 2 2h7a2 2 0 0 0 2-2V14M10 6.2v7.6M7.6 11.5l2.4 2.4 2.4-2.4", LINE),
        ],
        Glyph::Sound => vec![Path(HORN, Both), Path("M12.7 7.6a3.4 3.4 0 0 1 0 4.8M14.9 5.5a6.4 6.4 0 0 1 0 9", LINE)],
        Glyph::Link => vec![Path(
            "M8.5 11.5a3 3 0 0 0 4.3 0l2.5-2.5a3 3 0 0 0-4.3-4.3l-1 1M11.5 8.5a3 3 0 0 0-4.3 0L4.7 11a3 3 0 0 0 4.3 4.3l1-1",
            LINE,
        )],
        Glyph::Star => vec![Path("M9 3.5C9.6 7.6 10.9 8.9 15 9.5 10.9 10.1 9.6 11.4 9 15.5 8.4 11.4 7.1 10.1 3 9.5 7.1 8.9 8.4 7.6 9 3.5zM15.5 13v4M13.5 15h4", Both)],
    }
}

/// Draws `glyph` in the square at (`x`, `y`) of `size` in `color`.
pub fn draw(cr: &cairo::Context, glyph: Glyph, x: f64, y: f64, size: f64, color: Rgba) {
    let _ = cr.save();
    cr.translate(x, y);
    cr.scale(size / 20.0, size / 20.0);
    cr.set_line_cap(cairo::LineCap::Round);
    cr.set_line_join(cairo::LineJoin::Round);
    for part in parts(glyph) {
        cr.new_path();
        let ink = match part {
            Path(d, ink) => {
                icons::path(cr, d);
                ink
            }
            Round(cx, cy, r, ink) => {
                cr.arc(cx, cy, r, 0.0, std::f64::consts::TAU);
                ink
            }
            Rect(x, y, w, h, r, ink) => {
                icons::rounded(cr, x, y, w, h, r);
                ink
            }
        };
        let fill = match ink {
            Soft | Both => SOFT,
            Full => 1.0,
            Line(_) => 0.0,
        };
        cr.set_source_rgba(color.r, color.g, color.b, color.a * fill);
        let _ = cr.fill_preserve();
        let width = match ink {
            Line(w) => w,
            Both => 1.6,
            Soft | Full => continue,
        };
        cr.set_line_width(width);
        cr.set_source_rgba(color.r, color.g, color.b, color.a);
        let _ = cr.stroke();
    }
    let _ = cr.restore();
}

pub fn rgba(c: gtk::gdk::RGBA) -> Rgba {
    Rgba::new(c.red().into(), c.green().into(), c.blue().into(), c.alpha().into())
}

/// The icon as a widget; screen readers pass over it, the button around it has the words.
pub fn image(glyph: Glyph, size: i32) -> gtk::DrawingArea {
    let area = gtk::DrawingArea::builder()
        .content_width(size)
        .content_height(size)
        .halign(gtk::Align::Center)
        .valign(gtk::Align::Center)
        .can_target(false)
        .accessible_role(gtk::AccessibleRole::Presentation)
        .build();
    area.set_draw_func(move |area, cr, w, h| {
        let s = f64::from(size);
        draw(cr, glyph, (f64::from(w) - s) / 2.0, (f64::from(h) - s) / 2.0, s, rgba(area.color()));
    });
    area
}

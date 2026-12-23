//! Mirrors Capio/CanvasDrawing.swift: the dim with the selection cut out, its edge and corners, the marks, the tag and
//! the hint. Large flat parts go to the graphics card as they are; cairo only draws the narrow strips with lines in them,
//! so it stays smooth on a large screen.
use super::canvas::Canvas;
use super::{icons, render, style};
use crate::core::annotation::{self, Palette, Rgba, Tool};
use crate::core::geometry::{Point, Rect, Size};
use crate::core::place::bar;
use gtk::prelude::*;
use gtk::subclass::prelude::*;
use gtk::{cairo, gdk, glib, graphene, gsk, pango};
use std::cell::RefCell;

type Draw = Box<dyn Fn(&gtk::Snapshot)>;

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct Scene {
        pub draw: RefCell<Option<Draw>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Scene {
        const NAME: &'static str = "CapioScene";
        type Type = super::Scene;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for Scene {}

    impl WidgetImpl for Scene {
        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            if let Some(draw) = self.draw.borrow().as_ref() {
                draw(snapshot);
            }
        }
    }
}

glib::wrapper! {
    /// A widget that is drawn by a closure and takes the mouse.
    pub struct Scene(ObjectSubclass<imp::Scene>) @extends gtk::Widget, @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Scene {
    pub fn new() -> Scene {
        glib::Object::new()
    }

    pub fn set_draw(&self, f: impl Fn(&gtk::Snapshot) + 'static) {
        *self.imp().draw.borrow_mut() = Some(Box::new(f));
        self.queue_draw();
    }
}

/// Dim behind the tag, the hint and the number of the countdown.
const PAPER: Rgba = Rgba::new(12.0 / 255.0, 20.0 / 255.0, 27.0 / 255.0, 0.88);
const TAG_FONT: f64 = 13.0;

pub fn graphene(r: &Rect) -> graphene::Rect {
    graphene::Rect::new(r.x as f32, r.y as f32, r.w as f32, r.h as f32)
}

pub fn set(cr: &cairo::Context, c: Rgba) {
    cr.set_source_rgba(c.r, c.g, c.b, c.a);
}

/// `outer` without `inner`: at most four pieces, or all of it when nothing of `inner` is left.
pub fn around(outer: &Rect, inner: &Rect) -> Vec<Rect> {
    let i = inner.intersection(outer);
    if i.is_empty() {
        return vec![*outer];
    }
    [
        Rect::new(outer.x, outer.y, outer.w, i.y - outer.y),
        Rect::new(outer.x, i.max_y(), outer.w, outer.max_y() - i.max_y()),
        Rect::new(outer.x, i.y, i.x - outer.x, i.h),
        Rect::new(i.max_x(), i.y, outer.max_x() - i.max_x(), i.h),
    ]
    .into_iter()
    .filter(|r| !r.is_empty())
    .collect()
}

/// The strips `out` outside and `within` inside the edge of `r`, on whole points, where lines along that edge are drawn.
pub fn strips(r: &Rect, out: f64, within: f64, bounds: &Rect) -> (Rect, Vec<Rect>) {
    let whole = |r: Rect| {
        let (x, y) = (r.x.floor(), r.y.floor());
        Rect::new(x, y, r.max_x().ceil() - x, r.max_y().ceil() - y)
    };
    let outer = whole(r.inset(-out, -out)).intersection(bounds);
    let inner = r.inset(within, within);
    let inner = if inner.is_empty() { Rect::default() } else { whole(inner) };
    (outer, around(&outer, &inner))
}

/// The words that were read, for Text. Made once and kept: a whole screen of them is too much to draw for every frame.
pub fn words(c: &Canvas) -> Option<gsk::RenderNode> {
    let s = gtk::Snapshot::new();
    c.draw_words(&s.append_cairo(&graphene(&c.bounds)), style::accent(), 0.31);
    s.to_node()
}

/// `typing`: the tag round the words that are being typed. `words`: see above.
pub fn draw(s: &gtk::Snapshot, c: &Canvas, dim: f64, typing: Option<Rect>, words: Option<&gsk::RenderNode>) {
    let dim = Rgba::new(4.0 / 255.0, 12.0 / 255.0, 18.0 / 255.0, if c.counting { dim.min(0.34) } else { dim });
    let card = gdk::RGBA::new(dim.r as f32, dim.g as f32, dim.b as f32, dim.a as f32);
    // Nothing of interest on this screen: the pointer or the selection is on another one.
    if c.selection.is_none() && c.hover.is_none() && !c.is_selecting() {
        s.append_color(&card, &graphene(&c.bounds));
        return;
    }
    let r = c.shown.rect();
    let corner = c.shown.corner().min(r.w / 2.0).min(r.h / 2.0);
    let (outer, pieces) = strips(&r, 12.0, 34.0, &c.bounds);
    for part in around(&c.bounds, &outer) {
        s.append_color(&card, &graphene(&part));
    }
    let is_drawn = c.can_undo() || c.current.is_some() || typing.is_some() || c.hide.is_seen();
    if c.shows_marks() && c.selection.is_some() && is_drawn {
        let cr = s.append_cairo(&graphene(&r.intersection(&c.bounds)));
        icons::rounded(&cr, r.x, r.y, r.w, r.h, corner);
        cr.clip();
        // While it counts down the real screen is there, and what stood under a cover may be somewhere else by now.
        render::draw_over(&cr, &c.marks(), |cr| if !c.counting { c.hide.draw_covers(cr) });
        if !c.counting {
            c.hide.draw_light(&cr, &r, 1.0, style::accent());
        }
        if let Some(tag) = typing {
            draw_typing_tag(&cr, &tag, c.inks.get(Tool::Text));
        }
    }
    for part in pieces {
        let cr = s.append_cairo(&graphene(&part));
        cr.rectangle(part.x, part.y, part.w, part.h);
        icons::rounded(&cr, r.x, r.y, r.w, r.h, corner);
        cr.set_fill_rule(cairo::FillRule::EvenOdd);
        set(&cr, dim);
        let _ = cr.fill();
        // The countdown draws an edge of its own.
        if !c.counting {
            draw_edge(&cr, &r, corner, &c.bounds);
        }
    }
    if c.counting {
        return;
    }
    if let Some(node) = words {
        s.append_node(node);
    }
    draw_tag(s, c, &r);
    if c.selection.is_none() && !c.is_selecting() {
        draw_hint(s, c);
    }
}

/// A thin white line with a dark hairline outside it, and thick rounded corners.
fn draw_edge(cr: &cairo::Context, r: &Rect, corner: f64, bounds: &Rect) {
    let line = |out: f64, width: f64, color: Rgba| {
        let q = r.inset(-out, -out);
        icons::rounded(cr, q.x, q.y, q.w, q.h, (corner + out).min(q.w / 2.0).min(q.h / 2.0));
        cr.set_line_width(width);
        set(cr, color);
        let _ = cr.stroke();
    };
    line(2.25, 0.5, Rgba::gray(0.0, 0.35));
    line(1.0, 2.0, Rgba::gray(1.0, 0.95));
    if r.w <= 24.0 || r.h <= 24.0 {
        return;
    }
    let place = r.inset(-2.0, -2.0).intersection(&bounds.inset(2.0, 2.0));
    cr.set_line_cap(cairo::LineCap::Round);
    // A soft edge under the white, so it also stands out on a white window.
    for (width, alpha) in [(9.0, 0.06), (7.0, 0.1), (5.0, 0.16)] {
        corners(cr, &place, corner + 4.0);
        cr.set_line_width(width);
        set(cr, Rgba::new(0.0, 0.05, 0.08, alpha));
        let _ = cr.stroke();
    }
    corners(cr, &place, corner + 4.0);
    cr.set_line_width(4.0);
    set(cr, Rgba::gray(1.0, 1.0));
    let _ = cr.stroke();
}

/// Four corner pieces with arms of 28 points, shorter on a small selection.
fn corners(cr: &cairo::Context, r: &Rect, radius: f64) {
    use std::f64::consts::{FRAC_PI_2, PI};
    let arm = 28.0_f64.min(r.w / 3.0).min(r.h / 3.0);
    let c = radius.min(arm);
    let (l, t, right, b) = (r.x, r.y, r.max_x(), r.max_y());
    cr.new_path();
    for (from, mid, start, to) in [
        ((l, t + arm), (l + c, t + c), PI, (l + arm, t)),
        ((right - arm, t), (right - c, t + c), 1.5 * PI, (right, t + arm)),
        ((right, b - arm), (right - c, b - c), 0.0, (right - arm, b)),
        ((l + arm, b), (l + c, b - c), FRAC_PI_2, (l, b - arm)),
    ] {
        cr.move_to(from.0, from.1);
        cr.arc(mid.0, mid.1, c, start, start + FRAC_PI_2);
        cr.line_to(to.0, to.1);
    }
}

/// White under the words with a ring in their colour, so you see it is not done yet.
fn draw_typing_tag(cr: &cairo::Context, tag: &Rect, color: Rgba) {
    render::rounded(cr, tag, annotation::TAG_RADIUS);
    set(cr, if color.is_pale() { Palette::OUTLINE } else { Rgba::gray(1.0, 1.0) });
    let _ = cr.fill_preserve();
    set(cr, color);
    cr.set_line_width(2.0);
    let _ = cr.stroke();
}

/// How large words are on one line, before there is a place to draw them.
pub fn text_size(text: &str, size: f64, weight: pango::Weight) -> (f64, f64) {
    let nothing = cairo::ImageSurface::create(cairo::Format::A8, 1, 1).and_then(|s| cairo::Context::new(&s));
    nothing.map_or((0.0, 0.0), |cr| {
        let l = style::layout(&cr, text, &style::font(size, weight));
        style::tabular(&l);
        style::size(&l)
    })
}

fn write(cr: &cairo::Context, text: &str, size: f64, weight: pango::Weight, at: Point, color: Rgba) {
    let l = style::layout(cr, text, &style::font(size, weight));
    style::tabular(&l);
    cr.move_to(at.x, at.y);
    set(cr, color);
    pangocairo::functions::show_layout(cr, &l);
}

fn paper(cr: &cairo::Context, r: &Rect) {
    icons::rounded(cr, r.x, r.y, r.w, r.h, r.h / 2.0);
    set(cr, PAPER);
    let _ = cr.fill();
}

/// The words in the tag, how high they are, and where it is when the edge is at `shown`.
fn tag(c: &Canvas, shown: &Rect) -> (String, f64, Rect) {
    let (name, size) = c.tag();
    let text = if name.is_empty() { size } else { format!("{name}  {size}") };
    let (w, h) = text_size(&text, TAG_FONT, pango::Weight::Semibold);
    let size = Size::new(w.ceil() + 22.0, 28.0);
    let r = Rect::at(bar::tag(size, shown, &c.bounds, bar::TOP).0, size);
    (text, h, Rect::new(r.x.round(), r.y.round(), r.w, r.h))
}

pub fn tag_frame(c: &Canvas, shown: &Rect) -> Rect {
    tag(c, shown).2
}

/// What is selected and how large it is, going along with the edge.
fn draw_tag(s: &gtk::Snapshot, c: &Canvas, shown: &Rect) {
    let (text, h, r) = tag(c, shown);
    let cr = s.append_cairo(&graphene(&r));
    paper(&cr, &r);
    write(&cr, &text, TAG_FONT, pango::Weight::Semibold, Point::new(r.x + 11.0, r.mid_y() - h / 2.0), Rgba::gray(1.0, 1.0));
}

/// At the bottom while nothing is selected.
fn draw_hint(s: &gtk::Snapshot, c: &Canvas) {
    const FONT: f64 = 13.5;
    const APART: f64 = 38.0;
    let parts = c.hint().map(|t| (text_size(&t, FONT, pango::Weight::Medium), t));
    let total = parts.iter().map(|((w, _), _)| w).sum::<f64>() + APART * (parts.len() - 1) as f64;
    let b = &c.bounds;
    let r = Rect::new((b.mid_x() - total / 2.0 - 22.0).round(), b.max_y() - 132.0, (total + 44.0).ceil(), 40.0);
    let cr = s.append_cairo(&graphene(&r));
    paper(&cr, &r);
    let mut x = r.x + 22.0;
    for (i, ((w, h), text)) in parts.iter().enumerate() {
        if i > 0 {
            set(&cr, Rgba::gray(1.0, 0.25));
            cr.rectangle((x - APART / 2.0).round(), r.mid_y() - 7.0, 1.0, 14.0);
            let _ = cr.fill();
        }
        write(&cr, text, FONT, pango::Weight::Medium, Point::new(x, r.mid_y() - h / 2.0), Rgba::gray(1.0, 1.0));
        x += w + APART;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pieces_round_a_hole_cover_everything_once() {
        let b = Rect::new(0.0, 0.0, 1000.0, 600.0);
        for hole in [Rect::new(100.0, 50.0, 300.0, 200.0), Rect::new(0.0, 0.0, 400.0, 600.0), b, Rect::new(990.0, 590.0, 80.0, 80.0)] {
            let parts = around(&b, &hole);
            let cut = hole.intersection(&b);
            let area = parts.iter().map(|r| r.w * r.h).sum::<f64>() + cut.w * cut.h;
            assert_eq!(area, 600_000.0, "{hole:?}");
            assert!(parts.iter().all(|r| !r.intersects(&cut)));
        }
        let (outer, pieces) = strips(&Rect::new(100.4, 50.0, 40.0, 30.0), 12.0, 34.0, &b);
        assert_eq!(pieces, vec![outer], "a small one is drawn in one piece");
        assert_eq!(outer, Rect::new(88.0, 38.0, 65.0, 54.0), "on whole points, so no seam shows");
    }
}

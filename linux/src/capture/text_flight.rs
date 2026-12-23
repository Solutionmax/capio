//! Mirrors Capio/TextFlight.swift: words on their way from the picture to the card. Every line comes loose, one after the
//! other, and takes its place there. In a see through window over the screen that lets clicks through.
use super::flight::draw_moment;
use super::{frozen, pin};
use crate::core::geometry::{Point, Rect};
use crate::core::spring::Spring;
use crate::helper;
use crate::ui::sheet::{Paint, bounds};
use crate::ui::style;
use gtk::prelude::*;
use gtk::{cairo, gdk, glib, gsk};
use image::RgbaImage;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

/// More than this cannot be followed; the rest is just there.
pub const MOST: usize = 30;
const FLIGHT: f64 = 0.46;
const LIFT: f64 = 36.0;
/// Springs rest by points: a share counts as a hundred of them.
const UNIT: f64 = 100.0;
/// By the clock too: a computer that draws nothing for a while still gets its words.
const AT_MOST: Duration = Duration::from_millis(2500);

/// A line, or the code, as it was on the screen, and where it goes on the card.
pub struct Piece {
    pub image: RgbaImage,
    /// In global logical pixels, both.
    pub from: Rect,
    pub to: Rect,
    pub is_code: bool,
}

struct Line {
    texture: gdk::Texture,
    size: (f64, f64),
    is_code: bool,
    start: f64,
    to: Rect,
    /// Across, down, how large, and how far it hops.
    now: [Spring; 4],
    is_off: bool,
}

struct Sheet {
    window: gtk::Window,
    paint: Paint,
    /// Where it was taken.
    from: Rect,
    lines: RefCell<Vec<Line>>,
    age: Cell<f64>,
    arrived: Box<dyn Fn(f64)>,
    is_done: Cell<bool>,
}

thread_local! {
    static SHEET: RefCell<Option<Rc<Sheet>>> = const { RefCell::new(None) };
}

/// `arrived` hears how much of them is there, 0 to 1. `place`: where they were taken, in global logical pixels.
pub fn launch(pieces: Vec<Piece>, place: Rect, arrived: impl Fn(f64) + 'static) {
    cancel();
    let middle = Point::new(place.mid_x(), place.mid_y());
    let screen = frozen::monitors().into_iter().map(|(_, f)| f).find(|f| f.contains(middle));
    // The card comes on the screen with the top bar; the words do not fly to another one.
    let screen = screen.filter(|s| pieces.first().is_some_and(|p| s.contains(p.to.origin())) && style::moves() && helper::available());
    let Some(screen) = screen else { return arrived(1.0) };
    let (o, gap) = (screen.origin(), (0.26 / pieces.len() as f64).min(0.042));
    let lines = pieces.into_iter().enumerate().map(|(i, p)| {
        let from = p.from.offset(-o.x, -o.y);
        Line {
            texture: pin::texture(&p.image).upcast(),
            size: (from.w, from.h),
            is_code: p.is_code,
            start: i as f64 * gap,
            to: p.to.offset(-o.x, -o.y),
            now: [from.mid_x(), from.mid_y(), UNIT, 0.0].map(Spring::new),
            is_off: false,
        }
    });
    let lines = RefCell::new(lines.collect());
    let sheet = Rc::new_cyclic(|me: &std::rc::Weak<Sheet>| {
        let me = me.clone();
        let paint = Paint::new(screen.w as i32, screen.h as i32, move |s, _, _| {
            if let Some(f) = me.upgrade() {
                f.draw(s);
            }
        });
        let window = crate::record::windows::overlay_window("overlay-flight-text");
        window.set_child(Some(&paint));
        Sheet { window, paint, from: place.offset(-o.x, -o.y), lines, age: Cell::new(0.0), arrived: Box::new(arrived), is_done: Cell::new(false) }
    });
    SHEET.with(|s| s.replace(Some(sheet.clone())));
    let me = sheet.clone();
    helper::present_at(&sheet.window, screen.x as i32, screen.y as i32, cairo::RectangleInt::new(0, 0, 0, 0), move || {
        let paint = me.paint.clone();
        super::glass::animate(&paint, move |dt| me.step(dt));
    });
    glib::timeout_add_local_once(AT_MOST, move || sheet.end());
}

/// The card goes, or something else comes in its place.
pub fn cancel() {
    if let Some(old) = SHEET.with(|s| s.replace(None)) {
        old.end();
    }
}

impl Sheet {
    fn end(&self) {
        if !self.is_done.replace(true) {
            (self.arrived)(1.0);
            self.window.destroy();
        }
    }

    fn step(&self, dt: f64) -> bool {
        if self.is_done.get() {
            return true;
        }
        let age = self.age.get() + dt;
        self.age.set(age);
        let mut lines = self.lines.borrow_mut();
        for l in lines.iter_mut() {
            if !l.is_off && age >= l.start {
                l.is_off = true;
                let [x, y, scale, up] = l.now;
                l.now = [
                    x.going(l.to.mid_x(), FLIGHT * 1.08, 0.86, 0.0),
                    y.going(l.to.mid_y(), FLIGHT * 0.9, 0.86, 0.0),
                    scale.going(UNIT * l.to.w / l.size.0.max(1.0), FLIGHT, 0.9, 0.0),
                    up.going(0.0, FLIGHT, 0.7, LIFT * 12.0),
                ];
            }
            l.now = l.now.map(|s| s.stepped(dt));
        }
        let (there, all) = (lines.iter().filter(|l| age > l.start + FLIGHT * 1.05).count(), lines.len());
        drop(lines);
        self.paint.queue_draw();
        if there == all {
            self.end();
            return true;
        }
        (self.arrived)(there as f64 / all as f64);
        false
    }

    fn draw(&self, s: &gtk::Snapshot) {
        let age = self.age.get();
        draw_moment(s, &self.from, &self.from, super::canvas::AREA_RADIUS, age);
        let c = style::accent().shades().base;
        let accent = gdk::RGBA::new(c.r as f32, c.g as f32, c.b as f32, 0.24);
        for l in self.lines.borrow().iter() {
            let [x, y, scale, up] = l.now.map(|v| v.value);
            let k = (scale / UNIT).max(0.01);
            let r = Rect::new(x - l.size.0 * k / 2.0, y - up - l.size.1 * k / 2.0, l.size.0 * k, l.size.1 * k);
            // It melts away on the card, and then the words themselves are there.
            let way = (age - l.start) / FLIGHT;
            s.push_opacity((1.0 - ((way - 0.85) / 0.25)).clamp(0.0, 1.0));
            s.push_rounded_clip(&gsk::RoundedRect::from_rect(bounds(&r), (5.0 * k) as f32));
            s.append_scaled_texture(&l.texture, gsk::ScalingFilter::Trilinear, &bounds(&r));
            if !l.is_code {
                s.append_color(&accent, &bounds(&r));
            }
            s.pop();
            s.pop();
        }
    }
}

/// Where a line of `size` lands on the card: `row` of the rows of text at `text`, about as high as the words there.
pub fn line_place(size: (f64, f64), text: &Rect, row: usize, high: f64) -> Rect {
    let k = (18.0 / size.1.max(1.0)).min(text.w / size.0.max(1.0));
    let (w, h) = (size.0 * k, size.1 * k);
    Rect::new(text.x, text.y + row as f64 * high + (high - h) / 2.0, w, h)
}

/// Which row line `i` of `count` goes to when there are `rows` of them. `wraps`: on the card they are one line that runs on.
pub fn row_of(i: usize, count: usize, rows: usize, wraps: bool) -> usize {
    if wraps { i * rows / count.max(1) } else { i.min(rows.saturating_sub(1)) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_land_on_the_rows_there_are() {
        assert_eq!((0..5).map(|i| row_of(i, 5, 3, false)).collect::<Vec<_>>(), [0, 1, 2, 2, 2]);
        assert_eq!((0..6).map(|i| row_of(i, 6, 3, true)).collect::<Vec<_>>(), [0, 0, 1, 1, 2, 2]);
        let text = Rect::new(100.0, 50.0, 260.0, 66.0);
        assert_eq!(line_place((120.0, 36.0), &text, 1, 22.0), Rect::new(100.0, 74.0, 60.0, 18.0));
        assert_eq!(line_place((2600.0, 18.0), &text, 0, 22.0).w, 260.0, "never wider than the words on the card");
    }
}

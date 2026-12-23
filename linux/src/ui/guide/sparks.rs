//! The small picture that flies from a click to the bar (the second half of `StepSparks` in Capio/StepBar.swift). One see
//! through window over all but the top bar and the dock; clicks go through it, and the helper keeps it out of every picture. The number that pops
//! up at the click is drawn by GNOME itself (`helper::watch::pop`).
use crate::core::geometry::{Point, Rect};
use crate::helper;
use crate::ui::sheet::Paint;
use crate::ui::style;
use gtk::prelude::*;
use gtk::{cairo, gdk, glib, graphene, gsk};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

const SMALL: f64 = 132.0;
const FLIGHT: f64 = 0.5;
/// How far up it goes first.
const RISE: f64 = 70.0;

struct Spark {
    picture: gdk::Texture,
    from: Point,
    to: Rect,
    age: f64,
    then: Box<dyn FnOnce()>,
}

pub struct Sparks {
    window: gtk::Window,
    paint: Paint,
    room: Rect,
    flying: RefCell<Vec<Spark>>,
    is_there: Cell<bool>,
    last: Cell<Option<i64>>,
    runs: Cell<bool>,
}

/// Where a picture is at `t` (0 to 1): its middle, how large it is, and how clear. Up a little first, then over in one bend.
fn at(t: f64, from: Point, to: &Rect) -> (Point, f64, f64) {
    // Slow at the start and slower at the end.
    let s = t * t * (3.0 - 2.0 * t);
    let end = Point::new(to.mid_x(), to.mid_y());
    let bend = Point::new((from.x * 2.0 + end.x) / 3.0, from.y.min(end.y) - RISE);
    let mix = |a: f64, b: f64, c: f64| (1.0 - s).powi(2) * a + 2.0 * (1.0 - s) * s * b + s * s * c;
    let small = to.w / SMALL;
    let size = if s < 0.3 { 0.2 + 0.8 * s / 0.3 } else { 1.0 + (small - 1.0) * (s - 0.3) / 0.7 };
    (Point::new(mix(from.x, bend.x, end.x), mix(from.y, bend.y, end.y)), size, (s / 0.15).min(1.0))
}

impl Sparks {
    /// `room`: what windows get of the screen, in global logical pixels. GNOME moves a window that is larger.
    pub fn new(room: Rect) -> Rc<Sparks> {
        Rc::new_cyclic(|me: &std::rc::Weak<Sparks>| {
            let me = me.clone();
            let paint = Paint::new(1, 1, move |s, _, _| {
                // One pixel nobody sees: GTK draws a window without any content not at all, and the last picture would stay.
                s.append_color(&gdk::RGBA::new(0.0, 0.0, 0.0, 0.01), &graphene::Rect::new(0.0, 0.0, 1.0, 1.0));
                if let Some(all) = me.upgrade() {
                    all.flying.borrow().iter().for_each(|f| f.draw(s));
                }
            });
            // "overlay": the helper then keeps GNOME drawing the desktop under it.
            let window = crate::record::windows::overlay_window("overlay-guide");
            window.set_child(Some(&paint));
            let (flying, is_there, last, runs) = Default::default();
            Sparks { window, paint, room, flying, is_there, last, runs }
        })
    }

    /// Before the first click, so its picture does not have to wait. Not needed when nothing moves.
    pub fn show(self: &Rc<Self>) {
        if !style::moves() {
            return;
        }
        WidgetExt::realize(&self.window);
        helper::set_reach(&self.window, cairo::RectangleInt::new(0, 0, 0, 0));
        self.window.present();
        let me = Rc::downgrade(self);
        helper::place_then(&self.window, self.room.x as i32, self.room.y as i32, move || {
            if let Some(s) = me.upgrade() {
                // Only now: GNOME maximizes a new window that takes most of the room, and that does not stay on top.
                s.paint.set_size_request(s.room.w as i32, s.room.h as i32);
                s.is_there.set(true);
            }
        });
    }

    /// From a click to `to`, both in global logical pixels; `then` when it is there. Without movement that is at once.
    pub fn fly(self: &Rc<Self>, picture: gdk::Texture, from: Point, to: Option<Rect>, then: impl FnOnce() + 'static) {
        let Some(to) = to.filter(|_| style::moves() && self.is_there.get() && self.room.contains(from)) else {
            then();
            return;
        };
        let (x, y) = (self.room.x, self.room.y);
        let spark = Spark { picture, from: Point::new(from.x - x, from.y - y), to: to.offset(-x, -y), age: 0.0, then: Box::new(then) };
        self.flying.borrow_mut().push(spark);
        self.run();
    }

    fn run(self: &Rc<Self>) {
        if self.runs.replace(true) {
            return;
        }
        self.last.set(None);
        let me = Rc::downgrade(self);
        self.paint.add_tick_callback(move |p, clock| {
            let Some(s) = me.upgrade() else { return glib::ControlFlow::Break };
            let now = clock.frame_time();
            let dt = s.last.replace(Some(now)).map_or(1.0 / 60.0, |t| ((now - t) as f64 / 1e6).min(0.1));
            s.flying.borrow_mut().iter_mut().for_each(|f| f.age += dt);
            let landed: Vec<Spark> = s.flying.borrow_mut().extract_if(.., |f| f.age >= FLIGHT).collect();
            landed.into_iter().for_each(|f| (f.then)());
            p.queue_draw();
            s.runs.set(!s.flying.borrow().is_empty());
            if s.runs.get() { glib::ControlFlow::Continue } else { glib::ControlFlow::Break }
        });
    }

    pub fn close(&self) {
        self.flying.borrow_mut().clear();
        self.window.destroy();
    }
}

impl Spark {
    fn draw(&self, s: &gtk::Snapshot) {
        const EDGE: f32 = 3.0;
        let (middle, size, clear) = at((self.age / FLIGHT).min(1.0), self.from, &self.to);
        let (pw, ph) = (self.picture.width() as f32, self.picture.height() as f32);
        let w = SMALL as f32;
        let h = (w * ph / pw.max(1.0)).min(w);
        s.save();
        s.push_opacity(clear);
        s.translate(&graphene::Point::new(middle.x as f32, middle.y as f32));
        s.scale(size as f32, size as f32);
        let r = graphene::Rect::new(-w / 2.0, -h / 2.0, w, h);
        let round = gsk::RoundedRect::from_rect(r, 10.0);
        s.append_outset_shadow(&round, &gdk::RGBA::new(0.0, 0.0, 0.0, 0.35), 0.0, 4.0, 0.0, 14.0);
        s.push_rounded_clip(&round);
        s.append_scaled_texture(&self.picture, gsk::ScalingFilter::Trilinear, &graphene::Rect::new(-w / 2.0, -h / 2.0, w, w * ph / pw.max(1.0)));
        s.pop();
        s.append_border(&round, &[EDGE; 4], &[gdk::RGBA::WHITE; 4]);
        s.pop();
        s.restore();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_flies_from_the_click_to_the_bar() {
        let (from, to) = (Point::new(100.0, 200.0), Rect::new(900.0, 1000.0, 44.0, 30.0));
        let (start, size, clear) = at(0.0, from, &to);
        assert_eq!((start.x, start.y, size, clear), (100.0, 200.0, 0.2, 0.0));
        let (end, size, clear) = at(1.0, from, &to);
        assert!((end.x - 922.0).abs() < 1e-9 && (end.y - 1015.0).abs() < 1e-9 && (size - 44.0 / 132.0).abs() < 1e-9 && clear == 1.0);
        assert!(at(0.1, from, &to).0.y < 200.0, "up first");
    }
}

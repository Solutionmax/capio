//! The veil and the picture on its springs (Capio/LookRoot.swift). One widget as large as the screen draws all of it, so
//! nothing gets another layout while the picture flies. All in points, top left origin.
use crate::core::background_layout::BackgroundLayout;
use crate::core::geometry::Rect;
use crate::core::spring::{Spring, SpringRect};
use super::picture::Picture;
use crate::ui::moving::Moving;
use crate::ui::paint::Painted;
use crate::ui::style;
use gtk::prelude::*;
use gtk::{gdk, glib, graphene, gsk};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// How dark it gets around the picture.
pub const DARK: f64 = 0.6;

/// The corners of a picture, and of a background.
const RADIUS: f64 = 18.0;

/// What lies behind the picture (see `ui/background_panel.rs`), small: it is stretched.
pub struct Bed {
    pub layout: BackgroundLayout,
    pub fill: gdk::Texture,
}

/// What is shown large.
pub enum Content {
    Picture(Rc<Picture>),
    /// `still` lies behind a video until its first picture is there.
    Playing { still: Option<gdk::Texture>, moving: Option<Rc<Moving>> },
}

pub struct Stage {
    pub view: Painted,
    content: RefCell<Option<Content>>,
    shown: Cell<SpringRect>,
    /// The veil in percent: the springs count in points.
    veil: Cell<Spring>,
    /// The last background, whether the picture is on it, and how much of it is there in percent.
    bed: RefCell<Option<Bed>>,
    has_bed: Cell<bool>,
    spread: Cell<Spring>,
    then: RefCell<Option<Box<dyn FnOnce()>>>,
    last: Cell<i64>,
    ticks: Cell<bool>,
}

/// How it goes: how round the corners get, how dark it gets, and the spring.
pub struct Flight {
    pub radius: f64,
    pub veil: f64,
    pub response: f64,
    pub damping: f64,
}

impl Stage {
    pub fn new(from: Rect, radius: f64) -> Rc<Stage> {
        Rc::new_cyclic(|weak: &std::rc::Weak<Stage>| {
            let me = weak.clone();
            let view = Painted::with_role(gtk::AccessibleRole::Img, -1, -1, move |w, snapshot, width, height| {
                if let Some(s) = me.upgrade() {
                    s.draw(snapshot, width, height, f64::from(w.scale_factor()));
                }
            });
            view.set_can_target(true);
            view.set_focusable(true);
            Stage {
                view,
                content: RefCell::new(None),
                shown: Cell::new(SpringRect::new(from, radius)),
                veil: Cell::new(Spring::new(0.0)),
                bed: RefCell::new(None),
                has_bed: Cell::new(false),
                spread: Cell::new(Spring::new(0.0)),
                then: RefCell::new(None),
                last: Cell::new(0),
                ticks: Cell::new(false),
            }
        })
    }

    pub fn show(&self, content: Content) {
        self.content.replace(Some(content));
        self.view.queue_draw();
    }

    /// Off to `to`; `then` runs when it is there.
    pub fn fly(self: &Rc<Self>, to: Rect, how: Flight, then: impl FnOnce() + 'static) {
        self.then.replace(Some(Box::new(then)));
        self.veil.set(self.veil.get().going(how.veil * 100.0, 0.36, 0.95, 0.0));
        self.go(self.inner(&to), self.corner(&to).unwrap_or(how.radius), how.response, how.damping);
    }

    /// Another place, with or without something behind the picture.
    pub fn move_to(self: &Rc<Self>, to: Rect, bed: Option<Bed>) {
        self.has_bed.set(bed.is_some());
        if bed.is_some() {
            self.bed.replace(bed);
        }
        self.spread.set(self.spread.get().going(if self.has_bed.get() { 100.0 } else { 0.0 }, 0.36, 0.95, 0.0));
        self.go(self.inner(&to), self.corner(&to).unwrap_or(RADIUS), 0.36, 0.86);
    }

    /// The picture goes back without its background.
    pub fn drop_bed(&self) {
        self.has_bed.set(false);
        self.spread.set(self.spread.get().going(0.0, 0.2, 0.95, 0.0));
    }

    /// The picture when `r` is all of it, background and picture.
    pub fn inner(&self, r: &Rect) -> Rect {
        match self.bed.borrow().as_ref().filter(|b| self.has_bed.get() && b.layout.size.w > 0.0) {
            Some(b) => {
                let (k, p) = (r.w / b.layout.size.w, b.layout.picture);
                Rect::new(r.x + p.x * k, r.y + p.y * k, p.w * k, p.h * k)
            }
            None => *r,
        }
    }

    fn corner(&self, r: &Rect) -> Option<f64> {
        self.bed.borrow().as_ref().filter(|_| self.has_bed.get()).map(|b| b.layout.corner * r.w / b.layout.size.w.max(1.0))
    }

    fn go(self: &Rc<Self>, to: Rect, radius: f64, response: f64, damping: f64) {
        if !style::moves() {
            self.arrive(SpringRect::new(to, radius));
            return;
        }
        self.shown.set(self.shown.get().going(to, radius, response, damping, 0.0, (0.0, 0.0)));
        self.last.set(0);
        if self.ticks.replace(true) {
            return;
        }
        let me = Rc::downgrade(self);
        self.view.add_tick_callback(move |_, clock| {
            let Some(s) = me.upgrade() else { return glib::ControlFlow::Break };
            s.step(clock.frame_time())
        });
    }

    fn step(self: &Rc<Self>, now: i64) -> glib::ControlFlow {
        let before = self.last.replace(now);
        let dt = if before == 0 { 0.0 } else { (now - before).clamp(0, 100_000) as f64 / 1e6 };
        let shown = self.shown.get().stepped(dt);
        self.shown.set(shown);
        self.veil.set(self.veil.get().stepped(dt));
        self.spread.set(self.spread.get().stepped(dt));
        self.view.queue_draw();
        if !is_there(&shown) || !self.spread.get().is_at_rest() {
            return glib::ControlFlow::Continue;
        }
        self.ticks.set(false);
        self.arrive(SpringRect::new(shown.target(), shown.corner()));
        // `then` can have sent it off again, with a tick of its own.
        glib::ControlFlow::Break
    }

    fn arrive(&self, shown: SpringRect) {
        self.shown.set(shown);
        self.veil.set(Spring::new(self.veil.get().target));
        self.spread.set(Spring::new(self.spread.get().target));
        self.view.queue_draw();
        let then = self.then.take();
        if let Some(f) = then {
            f();
        }
    }

    fn draw(&self, snapshot: &gtk::Snapshot, width: f32, height: f32, unit: f64) {
        let share = (self.veil.get().value / 100.0).clamp(0.0, 1.0);
        let black = |a: f64| gdk::RGBA::new(0.0, 0.0, 0.0, a as f32);
        // Never quite clear: GTK draws no frame when there is nothing in it.
        let veil = gdk::RGBA::new(5.0 / 255.0, 17.0 / 255.0, 25.0 / 255.0, share.max(0.005) as f32);
        snapshot.append_color(&veil, &graphene::Rect::new(0.0, 0.0, width, height));
        let r = self.shown.get().rect();
        let at = graphene::Rect::new(r.x as f32, r.y as f32, r.w as f32, r.h as f32);
        let corner = self.shown.get().corner().min(r.w / 2.0).min(r.h / 2.0);
        let shape = gsk::RoundedRect::from_rect(at, corner as f32);
        let on = (self.spread.get().value / 100.0).clamp(0.0, 1.0);
        let bed = self.bed.borrow();
        let bed = bed.as_ref().filter(|_| on > 0.0);
        let k = bed.map_or(1.0, |b| r.w / b.layout.picture.w.max(1.0));
        if let Some(b) = bed {
            draw_bed(snapshot, b, &r.inset(-b.layout.picture.x * k * on, -b.layout.picture.y * k * on), on);
        }
        // Over the veil a wide shadow, on a background its own. It comes and goes with the veil: on its card the picture has none.
        let (alpha, down, blur) = bed.and_then(|b| b.layout.shadows.first()).map_or((0.0, 0.0, 0.0), |s| (s.alpha, s.down * k, s.blur * k));
        let mix = |plain: f64, own: f64| plain + (own - plain) * on;
        snapshot.append_outset_shadow(&shape, &black(mix(0.45, alpha) * share / DARK), 0.0, mix(26.0, down) as f32, 0.0, mix(80.0, blur) as f32);
        snapshot.push_rounded_clip(&shape);
        match self.content.borrow().as_ref() {
            Some(Content::Picture(p)) => {
                // White under a picture with holes, unless there is something to see through them.
                if on < 0.02 {
                    snapshot.append_color(&gdk::RGBA::WHITE, &at);
                }
                p.draw(snapshot, &r, unit);
            }
            Some(Content::Playing { still, moving }) => {
                snapshot.append_color(&gdk::RGBA::BLACK, &at);
                still.iter().for_each(|t| fill(t, snapshot, &r));
                moving.iter().filter_map(|m| m.paintable()).for_each(|p| fill(&p, snapshot, &r));
            }
            None => {}
        }
        snapshot.pop();
    }
}

fn draw_bed(snapshot: &gtk::Snapshot, b: &Bed, r: &Rect, on: f64) {
    let at = graphene::Rect::new(r.x as f32, r.y as f32, r.w as f32, r.h as f32);
    snapshot.push_opacity(on);
    snapshot.push_rounded_clip(&gsk::RoundedRect::from_rect(at, RADIUS.min(r.w / 2.0).min(r.h / 2.0) as f32));
    snapshot.append_texture(&b.fill, &at);
    snapshot.pop();
    snapshot.pop();
}

/// Close enough that the rest of the way does not show: the last bit of a spring takes long.
fn is_there(s: &SpringRect) -> bool {
    let (now, to) = (s.rect(), s.target());
    let near = [now.x - to.x, now.y - to.y, now.w - to.w, now.h - to.h].iter().all(|d| d.abs() < 0.3);
    near && s.is_slow()
}

/// `p` over all of `r`, what is left over hangs out on both sides.
fn fill(p: &impl IsA<gdk::Paintable>, snapshot: &gtk::Snapshot, r: &Rect) {
    let (w, h) = (f64::from(p.intrinsic_width()), f64::from(p.intrinsic_height()));
    if w <= 0.0 || h <= 0.0 {
        return;
    }
    let k = (r.w / w).max(r.h / h);
    snapshot.save();
    snapshot.translate(&graphene::Point::new((r.x + (r.w - w * k) / 2.0) as f32, (r.y + (r.h - h * k) / 2.0) as f32));
    p.snapshot(snapshot, w * k, h * k);
    snapshot.restore();
}

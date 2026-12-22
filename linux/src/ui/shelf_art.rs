//! The picture on a card of the overview (CardFace in Capio/ShelfCard.swift): cropped from the top, a long one glides past
//! under the pointer, a video or GIF plays there. The words the search found get a mark, the pointer a little light.
use crate::core::geometry::Rect;
use crate::core::history::{CaptureKind, CaptureRecord};
use crate::core::look::Shades;
use crate::core::shelf_plan::FACE;
use crate::core::spring::Spring;
use crate::ui::moving::Moving;
use crate::ui::paint::Painted;
use crate::ui::{found, style, thumbnails};
use crate::library;
use gtk::prelude::*;
use gtk::{gdk, glib, graphene, gsk};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

/// Not for a pointer that only passes by, and not for every letter that is typed.
const PLAYS_AFTER: Duration = Duration::from_millis(150);
const MARKS_AFTER: Duration = Duration::from_millis(200);

pub struct Art {
    pub view: Painted,
    record: CaptureRecord,
    width: f64,
    texture: RefCell<Option<gdk::Texture>>,
    moving: RefCell<Option<Rc<Moving>>>,
    /// In pixels of the picture.
    marks: RefCell<Vec<Rect>>,
    /// How far the marks are in, and how far a long picture has gone by; 0 to 100.
    marked: Cell<Spring>,
    gone_by: Cell<Spring>,
    light: Cell<Option<(f64, f64)>>,
    is_hovered: Cell<bool>,
    query: RefCell<String>,
    last: Cell<i64>,
    ticks: Cell<bool>,
}

impl Art {
    pub fn new(record: &CaptureRecord, width: f64) -> Rc<Art> {
        let art = Rc::new_cyclic(|weak: &std::rc::Weak<Art>| {
            let me = weak.clone();
            let view = Painted::new(width as i32, FACE as i32, move |_, snapshot, _, _| {
                if let Some(a) = me.upgrade() {
                    a.draw(snapshot);
                }
            });
            view.set_overflow(gtk::Overflow::Hidden);
            Art {
                view,
                record: record.clone(),
                width,
                texture: RefCell::new(None),
                moving: RefCell::new(None),
                marks: RefCell::default(),
                marked: Cell::new(Spring::new(0.0)),
                gone_by: Cell::new(Spring::new(0.0)),
                light: Cell::new(None),
                is_hovered: Cell::new(false),
                query: RefCell::default(),
                last: Cell::new(0),
                ticks: Cell::new(false),
            }
        });
        let me = Rc::downgrade(&art);
        thumbnails::load(record, move |t| {
            if let Some(a) = me.upgrade() {
                a.texture.replace(t);
                a.view.queue_draw();
            }
        });
        art
    }

    /// The whole picture at the size it is drawn in: at least the card, the rest hangs out below or on both sides.
    fn drawn(&self) -> (f64, f64) {
        let (w, h) = (f64::from(self.record.pixel_width), f64::from(self.record.pixel_height));
        if w <= 1.0 || h <= 1.0 {
            return (self.width, FACE);
        }
        let k = (self.width / w).max(FACE / h);
        (w * k, h * k)
    }

    /// For the drag: what is on the card now.
    pub fn small(&self) -> Option<gdk::Paintable> {
        const SIDE: f64 = 180.0;
        let texture = self.texture.borrow().clone()?;
        let (w, h) = (f64::from(texture.width()), f64::from(texture.height()));
        let k = SIDE / w.max(h);
        let snapshot = gtk::Snapshot::new();
        let size = graphene::Rect::new(0.0, 0.0, (w * k) as f32, (h * k) as f32);
        snapshot.push_rounded_clip(&gsk::RoundedRect::from_rect(size, 12.0));
        snapshot.append_texture(&texture, &size);
        snapshot.pop();
        snapshot.to_paintable(None)
    }

    pub fn shine(&self, at: Option<(f64, f64)>) {
        self.light.set(at.filter(|_| style::moves()));
        self.view.queue_draw();
    }

    pub fn hover(self: &Rc<Self>, on: bool) {
        self.is_hovered.set(on);
        if !style::moves() {
            return;
        }
        if self.record.is_long() {
            let time = (self.drawn().1 / 500.0).clamp(1.6, 9.0);
            self.gone_by.set(self.gone_by.get().going(if on { 100.0 } else { 0.0 }, time, 0.95, 0.0));
            self.run();
        }
        if !on {
            self.moving.replace(None);
            self.view.queue_draw();
        } else if self.record.kind != CaptureKind::Screenshot {
            let me = Rc::downgrade(self);
            glib::timeout_add_local_once(PLAYS_AFTER, move || {
                if let Some(a) = me.upgrade().filter(|a| a.is_hovered.get() && a.moving.borrow().is_none()) {
                    a.play();
                }
            });
        }
    }

    fn play(self: &Rc<Self>) {
        let view = self.view.downgrade();
        let changed = move || {
            if let Some(v) = view.upgrade() {
                v.queue_draw();
            }
        };
        let moving = Moving::start(&library::path(&self.record), self.record.kind, changed);
        if let Some(video) = moving.as_ref().and_then(|m| m.video.as_ref()) {
            video.set_muted(true);
            video.set_loop(true);
        }
        self.moving.replace(moving);
    }

    /// Marks the words of `query`, once it stays the same for a moment.
    pub fn search(self: &Rc<Self>, query: &str) {
        if *self.query.borrow() == query {
            return;
        }
        self.query.replace(query.to_string());
        self.marks.replace(vec![]);
        self.view.queue_draw();
        if self.record.kind != CaptureKind::Screenshot || query.trim().is_empty() {
            return;
        }
        let (me, query) = (Rc::downgrade(self), query.to_string());
        glib::timeout_add_local_once(MARKS_AFTER, move || {
            let Some(a) = me.upgrade().filter(|a| *a.query.borrow() == query) else { return };
            let me = Rc::downgrade(&a);
            found::find(&a.record, &query.clone(), move |marks| {
                let Some(a) = me.upgrade().filter(|a| *a.query.borrow() == query) else { return };
                a.marks.replace(marks);
                a.marked.set(if style::moves() { Spring::new(0.0).going(100.0, 0.34, 0.8, 0.0) } else { Spring::new(100.0) });
                a.run();
            });
        });
    }

    fn run(self: &Rc<Self>) {
        self.view.queue_draw();
        self.last.set(0);
        if self.ticks.replace(true) {
            return;
        }
        let me = Rc::downgrade(self);
        self.view.add_tick_callback(move |view, clock| {
            let Some(a) = me.upgrade() else { return glib::ControlFlow::Break };
            let before = a.last.replace(clock.frame_time());
            let dt = if before == 0 { 0.0 } else { (clock.frame_time() - before).clamp(0, 50_000) as f64 / 1e6 };
            a.marked.set(a.marked.get().stepped(dt));
            a.gone_by.set(a.gone_by.get().stepped(dt));
            view.queue_draw();
            let goes_on = !a.marked.get().is_at_rest() || !a.gone_by.get().is_at_rest();
            a.ticks.set(goes_on);
            if goes_on { glib::ControlFlow::Continue } else { glib::ControlFlow::Break }
        });
    }

    fn draw(&self, snapshot: &gtk::Snapshot) {
        let card = graphene::Rect::new(0.0, 0.0, self.width as f32, FACE as f32);
        snapshot.append_color(&gdk::RGBA::WHITE, &card);
        let (w, h) = self.drawn();
        let y = -(h - FACE) * self.gone_by.get().value / 100.0;
        snapshot.save();
        snapshot.translate(&graphene::Point::new(((self.width - w) / 2.0) as f32, y as f32));
        if let Some(t) = self.texture.borrow().as_ref() {
            let whole = graphene::Rect::new(0.0, 0.0, w as f32, h as f32);
            snapshot.append_scaled_texture(t, gsk::ScalingFilter::Trilinear, &whole);
        }
        if let Some(p) = self.moving.borrow().as_ref().and_then(|m| m.paintable()) {
            p.snapshot(snapshot, w, h);
        }
        self.draw_marks(snapshot, w / f64::from(self.record.pixel_width.max(1)));
        snapshot.restore();
        if let Some((x, y)) = self.light.get() {
            draw_light(snapshot, &card, x as f32, y as f32);
        }
    }

    fn draw_marks(&self, snapshot: &gtk::Snapshot, k: f64) {
        const RADIUS: f32 = 5.0;
        let (marks, shown) = (self.marks.borrow(), self.marked.get().value / 100.0);
        if marks.is_empty() {
            return;
        }
        let Shades { base, .. } = style::accent().shades();
        let accent = gdk::RGBA::new(base.r as f32, base.g as f32, base.b as f32, 1.0);
        for m in marks.iter() {
            // From left to right, as a marker does it.
            let (x, y, w, h) = (m.x * k - 4.0, m.y * k - 2.0, (m.w * k + 8.0) * shown, m.h * k + 4.0);
            let mark = gsk::RoundedRect::from_rect(graphene::Rect::new(x as f32, y as f32, w as f32, h as f32), RADIUS);
            snapshot.push_rounded_clip(&mark);
            snapshot.append_color(&accent.with_alpha(0.3), mark.bounds());
            snapshot.pop();
            snapshot.append_border(&mark, &[1.5; 4], &[accent; 4]);
        }
    }
}

/// The light that follows the pointer.
fn draw_light(snapshot: &gtk::Snapshot, card: &graphene::Rect, x: f32, y: f32) {
    const REACH: f32 = 170.0;
    let white = |a| gdk::RGBA::new(1.0, 1.0, 1.0, a);
    let stops = [gsk::ColorStop::new(0.0, white(0.2)), gsk::ColorStop::new(1.0, white(0.0))];
    snapshot.append_radial_gradient(card, &graphene::Point::new(x, y), REACH, REACH, 0.0, 1.0, &stops);
}

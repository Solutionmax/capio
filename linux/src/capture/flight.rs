//! Mirrors Capio/Flight.swift: a new picture on its way from where it was taken to the card at the top right. One see
//! through window over the monitor; clicks go through it. Without the helper nothing can be placed, so nothing flies.
use super::frozen;
use crate::core::geometry::Rect;
use crate::core::spring::Spring;
use crate::helper;
use crate::ui::card::EDGE;
use crate::ui::sheet::{Paint, bounds, sheet};
use crate::ui::style;
use gtk::prelude::*;
use gtk::{cairo, gdk, glib, gsk};
use image::RgbaImage;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

/// How long the way takes, and how long the picture hangs loose before it goes.
const LANDING: f64 = 0.5;
const LOOSE: f64 = 0.25;
/// The moment itself: a short light over the picture, and a ring in the accent that runs off its edge.
const LIGHT: f64 = 0.3;
const RING: (f64, f64) = (0.52, 54.0);
/// Too large for a graphics card in one piece, and only seen small.
const MAX_SIDE: u32 = 8_000;

struct Sheet {
    window: gtk::Window,
    paint: Paint,
    screen: Rect,
    /// Where the picture was taken, on this window.
    from: Rect,
    lit: bool,
    /// Left, top, width, height, corner, and how far it is lifted.
    now: Cell<[Spring; 6]>,
    age: Cell<f64>,
    last: Cell<Option<i64>>,
    runs: Cell<bool>,
    to: Cell<Option<Rect>>,
    /// Runs once it is where it goes.
    landed: RefCell<Option<Box<dyn FnOnce()>>>,
}

thread_local! {
    static SHEET: RefCell<Option<Rc<Sheet>>> = const { RefCell::new(None) };
}

/// As `launch`, for a picture that was taken just now: with the light and the ring of the moment itself.
pub fn shoot(image: &RgbaImage, from: Rect, radius: f64, ready: impl FnOnce() + 'static) {
    fly(image, from, radius, true, ready);
}

/// `from` in global logical pixels, with its round corners. `ready` runs once the picture hangs there (at once when
/// nothing flies): what was on the screen can go then. The card waits for it to land.
pub fn launch(image: &RgbaImage, from: Rect, radius: f64, ready: impl FnOnce() + 'static) {
    fly(image, from, radius, false, ready);
}

fn fly(image: &RgbaImage, from: Rect, radius: f64, lit: bool, ready: impl FnOnce() + 'static) {
    cancel();
    let screen = frozen::monitors().into_iter().map(|(_, f)| f).find(|f| f.contains(crate::core::geometry::Point::new(from.mid_x(), from.mid_y())));
    let (true, Some(screen)) = (style::moves() && helper::available() && !from.is_empty(), screen) else {
        ready();
        return;
    };
    let big = image.width().max(image.height()) > MAX_SIDE;
    let small = big.then(|| image::imageops::thumbnail(image, 600, (600 * u64::from(image.height()) / u64::from(image.width().max(1))) as u32));
    let picture: gdk::Texture = super::pin::texture(small.as_ref().unwrap_or(image)).upcast();
    let start = from.offset(-screen.x, -screen.y);
    let now = [start.x, start.y, start.w, start.h, radius].map(Spring::new);
    let lift = Spring::new(0.0).going(1.4, 0.3, 0.5, 0.0);
    let sheet = Rc::new_cyclic(|me: &std::rc::Weak<Sheet>| {
        let me = me.clone();
        let paint = Paint::new(screen.w as i32, screen.h as i32, move |s, _, _| {
            if let Some(f) = me.upgrade() {
                f.draw(s, &picture);
            }
        });
        // "overlay": the helper then keeps GNOME drawing the desktop under it.
        let window = crate::record::windows::overlay_window("overlay-flight");
        window.set_child(Some(&paint));
        let now = Cell::new([now[0], now[1], now[2], now[3], now[4], lift]);
        let (age, last, runs) = (Cell::new(0.0), Cell::new(None), Cell::new(false));
        Sheet { window, paint, screen, from: start, lit, now, age, last, runs, to: Cell::new(None), landed: RefCell::new(None) }
    });
    SHEET.with(|s| s.replace(Some(sheet.clone())));
    let none = cairo::RectangleInt::new(0, 0, 0, 0);
    let me = sheet.clone();
    helper::present_at(&sheet.window, screen.x as i32, screen.y as i32, none, move || {
        me.run();
        ready();
    });
    // Saving failed without a word, or took for ever: it does not hang there.
    glib::timeout_add_local_once(Duration::from_secs(6), move || {
        if sheet.to.get().is_none() && is_current(&sheet) {
            cancel();
        }
    });
}

fn is_current(sheet: &Rc<Sheet>) -> bool {
    SHEET.with(|s| s.borrow().as_ref().is_some_and(|s| Rc::ptr_eq(s, sheet)))
}

/// Whether a picture is in the air; it then goes to `on` (global logical pixels) and calls back when it is there.
pub fn land(on: &Rect, corner: f64, then: impl FnOnce() + 'static) -> bool {
    let Some(sheet) = SHEET.with(|s| s.borrow().clone()).filter(|s| s.to.get().is_none()) else { return false };
    if !sheet.screen.contains(on.origin()) {
        cancel(); // the card is on another screen
        return false;
    }
    let to = on.offset(-sheet.screen.x, -sheet.screen.y);
    sheet.to.set(Some(to));
    // It comes loose first, also when the file was saved in no time.
    let wait = Duration::from_secs_f64((LOOSE - sheet.age.get()).max(0.0));
    glib::timeout_add_local_once(wait, move || {
        let [x, y, w, h, radius, lift] = sheet.now.get();
        // Across and down have their own pace, so the path bends a little.
        sheet.now.set([
            x.going(to.x, LANDING * 1.1, 0.9, 0.0),
            y.going(to.y, LANDING * 0.86, 0.9, 0.0),
            w.going(to.w, LANDING, 0.92, 0.0),
            h.going(to.h, LANDING, 0.92, 0.0),
            radius.going(corner, LANDING, 0.95, 0.0),
            lift.going(0.0, 0.5, 0.8, 0.0),
        ]);
        sheet.landed.replace(Some(Box::new(then)));
        sheet.run();
        // By the clock too: a computer that draws nothing for a while still gets its card.
        glib::timeout_add_local_once(Duration::from_secs(2), move || sheet.end());
    });
    true
}

/// `place`, where it landed, shows the picture itself now: once that is really on the screen, this one goes.
pub fn leave(place: &impl IsA<gtk::Widget>) {
    let sheet = SHEET.with(|s| s.borrow().clone());
    let Some(sheet) = sheet.filter(|s| s.to.get().is_some() && s.landed.borrow().is_none()) else { return };
    let frames = Cell::new(0);
    place.add_tick_callback(move |w, _| {
        w.queue_draw();
        frames.set(frames.get() + 1);
        if frames.get() < 4 {
            return glib::ControlFlow::Continue;
        }
        sheet.close_after(0);
        glib::ControlFlow::Break
    });
}

/// Nothing to land on: the picture fades where it is.
pub fn cancel() {
    let Some(sheet) = SHEET.with(|s| s.replace(None)) else { return };
    let start = std::time::Instant::now();
    glib::timeout_add_local(Duration::from_millis(16), move || {
        let left = 1.0 - start.elapsed().as_secs_f64() / 0.2;
        sheet.window.set_opacity(left.max(0.0));
        if left > 0.0 {
            return glib::ControlFlow::Continue;
        }
        sheet.window.destroy();
        glib::ControlFlow::Break
    });
}

impl Sheet {
    /// Close enough to its place that nobody sees it jump.
    fn is_there(&self) -> bool {
        self.now.get().iter().take(4).all(|v| (v.value - v.target).abs() < 1.0 && v.velocity.abs() < 60.0)
    }

    fn end(self: &Rc<Self>) {
        let Some(landed) = self.landed.take() else { return };
        landed();
        // It stays over its place until that shows the picture itself (`leave`), or not much longer.
        self.close_after(600);
    }

    fn close_after(self: &Rc<Self>, ms: u64) {
        let me = self.clone();
        glib::timeout_add_local_once(Duration::from_millis(ms), move || {
            if is_current(&me) {
                SHEET.with(|s| s.replace(None));
            }
            me.window.destroy();
        });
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
            s.age.set(s.age.get() + dt);
            s.now.set(s.now.get().map(|v| v.stepped(dt)));
            p.queue_draw();
            if s.landed.borrow().is_some() && s.is_there() {
                s.end();
            }
            let rests = (!s.lit || s.age.get() > RING.0) && s.now.get().iter().all(Spring::is_at_rest);
            s.runs.set(!rests);
            if rests { glib::ControlFlow::Break } else { glib::ControlFlow::Continue }
        });
    }

    fn draw(&self, s: &gtk::Snapshot, picture: &gdk::Texture) {
        let [x, y, w, h, radius, lift] = self.now.get().map(|v| v.value);
        let up = 1.0 + 0.022 * lift;
        let (width, height) = (w.max(1.0) * up, h.max(1.0) * up);
        let r = Rect::new(x - (width - w) / 2.0, y - (height - h) / 2.0, width, height);
        let radius = radius.max(0.0);
        sheet(s, picture, &r, radius, EDGE, 0.36);
        if self.lit {
            draw_moment(s, &self.from, &r, radius, self.age.get());
        }
    }
}

/// The moment itself, `age` seconds ago: a short light over the picture, now at `r`, and a ring that runs off where it was taken.
pub(super) fn draw_moment(s: &gtk::Snapshot, from: &Rect, r: &Rect, radius: f64, age: f64) {
    let (light, ring) = ((1.0 - age / LIGHT) as f32, (age / RING.0).min(1.0));
    if light > 0.0 {
        s.push_rounded_clip(&gsk::RoundedRect::from_rect(bounds(r), radius as f32));
        s.append_color(&gdk::RGBA::new(1.0, 1.0, 1.0, 0.9 * light), &bounds(r));
        s.pop();
    }
    if ring < 1.0 {
        let out = RING.1 * (1.0 - (1.0 - ring).powi(3));
        let c = style::accent().shades().base;
        let color = gdk::RGBA::new(c.r as f32, c.g as f32, c.b as f32, (0.85 * (1.0 - ring)) as f32);
        let line = gsk::RoundedRect::from_rect(bounds(&from.inset(-out, -out)), (10.0 + out) as f32);
        s.append_border(&line, &[(5.0 - 4.0 * ring) as f32; 4], &[color; 4]);
    }
}

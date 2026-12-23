//! A capture large over a dark veil (Capio/Look.swift): draw on a picture, scroll a long one, play a video. The picture
//! comes out of its card and goes back into it.
use crate::capture::colour_panel;
use crate::core::geometry::{Point, Rect, Size};
use crate::core::history::{CaptureKind, CaptureRecord, naming};
use crate::core::shelf_plan::look_frame;
use crate::ui::background_panel::Background;
use crate::ui::moving::Moving;
use crate::ui::player::Player;
use crate::ui::{clipboard, pane, thumbnails, toast};
use crate::{capture, helper, library, prefs, record};
use gtk::prelude::*;
use gtk::{gdk, gio, glib};
use image::RgbaImage;
use std::cell::{Cell, OnceCell, RefCell};
use std::rc::Rc;
use std::time::Duration;

mod backdrop;
mod keys;
mod picture;
mod pods;
mod stage;

use picture::{Picture, head};
use pods::{Do, Pods};
use stage::{Content, DARK, Flight, Stage};

/// Between the picture and its buttons, and what is left of the screen below those.
const GAP: f64 = 18.0;
const MARGIN: f64 = 12.0;
/// This close to the picture or its buttons a click is a miss, not a wish to leave.
const SLACK: f64 = 12.0;
/// One notch of a wheel along a long picture.
const NOTCH: f64 = 80.0;
const FADE: f64 = 0.2;
const RADIUS: f64 = 18.0;
const CARD_RADIUS: f64 = 20.0;

/// Where the picture came from: a card in the overview, or nowhere.
pub struct Home {
    /// Its place on the desktop, asked again when it goes back. None: it comes out of nothing.
    pub place: Box<dyn Fn() -> Option<Rect>>,
    /// Where a copy with new marks goes to, by its size in pixels; None: back to `place`.
    pub copy_place: Box<dyn Fn(u32, u32) -> Option<Rect>>,
    /// It is on the screen: its card can go.
    pub shown: Box<dyn Fn()>,
    pub trim: Box<dyn Fn(&CaptureRecord)>,
    pub delete: Box<dyn Fn(&CaptureRecord)>,
    /// It is gone; true when that is because another window took the keyboard.
    pub closed: Box<dyn Fn(bool)>,
}

impl Default for Home {
    fn default() -> Home {
        Home {
            place: Box::new(|| None),
            copy_place: Box::new(|_, _| None),
            shown: Box::new(|| {}),
            trim: Box::new(record::trim_window::open),
            delete: Box::new(library::delete),
            closed: Box::new(|_| {}),
        }
    }
}

struct Look {
    record: CaptureRecord,
    home: Home,
    window: gtk::Window,
    root: gtk::Overlay,
    stage: Rc<Stage>,
    pods: Rc<Pods>,
    /// None for a recording.
    picture: Option<Rc<Picture>>,
    /// What can lie behind that, and the picture small, to make one of it, with whether it has see through edges.
    background: Option<Rc<Background>>,
    small: RefCell<Option<(RgbaImage, bool)>>,
    moving: OnceCell<Rc<Moving>>,
    /// The screen it is on, and where on that the picture is, or its background when it has one.
    screen: Rect,
    target: Cell<Rect>,
    /// The question is up.
    asks: Cell<bool>,
    /// The marks are on the clipboard: closing loses nothing the user did not take along.
    copied: Cell<bool>,
    /// The new screenshot is being made.
    saving: Cell<bool>,
    leaving: Cell<bool>,
    was_active: Cell<bool>,
    /// Another window took the keyboard: the overview must not take it back.
    elsewhere: Cell<bool>,
}

thread_local! {
    static CURRENT: RefCell<Option<Rc<Look>>> = const { RefCell::new(None) };
}

fn current() -> Option<Rc<Look>> {
    CURRENT.with(|c| c.borrow().clone())
}

pub fn is_open() -> bool {
    current().is_some()
}

pub fn has_unsaved() -> bool {
    current().is_some_and(|l| l.has_unsaved() && !l.leaving.get() && !l.saving.get())
}

/// Nobody can be asked any more: marks that are not saved become a new picture.
pub fn keep() {
    if let Some(l) = current().filter(|_| has_unsaved()) {
        l.done();
    }
}

/// Closes it before something else starts. False when there are marks that are not saved: then it asks first.
pub fn leave() -> bool {
    let Some(look) = current() else { return true };
    if has_unsaved() {
        look.ask(true);
        return false;
    }
    look.finish();
    look.window.set_visible(false);
    true
}

/// False, with the reason on the screen, when the file cannot be shown.
pub fn open(record: &CaptureRecord, home: Home) -> bool {
    if !leave() {
        return false;
    }
    let Some((monitor, screen)) = screen() else { return false };
    let path = library::path(record);
    let is_picture = record.kind == CaptureKind::Screenshot;
    let read = if is_picture { head(&path) } else { std::fs::File::open(&path).ok().map(|_| (record.pixel_width, record.pixel_height, None)) };
    let Some((w, h, density)) = read else {
        let what = if record.kind == CaptureKind::Gif { "GIF".into() } else { record.kind.title().to_lowercase() };
        toast::error(&format!("Could not open the {what}"), "It was moved or deleted in Files, or it cannot be read.");
        return false;
    };
    // A GIF is made small; a video has the pixels of the screen it was made on.
    let scale = if record.kind == CaptureKind::Gif { 1.0 } else { density.unwrap_or(monitor.scale()).max(1.0) };
    let size = Size::new(f64::from(w.max(1)) / scale, f64::from(h.max(1)) / scale);
    let look = Look::new(record, home, screen, look_frame(size, record.is_long(), screen.size()), (w, h), scale);
    look.connect();
    if is_picture {
        let me = Rc::downgrade(&look);
        look.picture.iter().for_each(|p| {
            let me = me.clone();
            p.read(path.clone(), move |small, is_cut| {
                if let Some(l) = me.upgrade() {
                    l.picture_is_read(small, is_cut);
                }
            });
        });
    } else {
        look.play(&path);
    }
    CURRENT.with(|c| c.replace(Some(look.clone())));
    look.appear(&monitor);
    true
}

/// The screen with the top bar, where the overview is.
fn screen() -> Option<(gdk::Monitor, Rect)> {
    let at = toast::monitor_geometry()?;
    let is_it = |r: &Rect| r.contains(Point::new(f64::from(at.x()) + 1.0, f64::from(at.y()) + 1.0));
    capture::frozen::monitors().into_iter().find(|(_, r)| is_it(r))
}

impl Look {
    fn new(record: &CaptureRecord, home: Home, screen: Rect, target: Rect, pixels: (u32, u32), scale: f64) -> Rc<Look> {
        thread_local! { static WATCHED: Cell<bool> = const { Cell::new(false) }; }
        if !WATCHED.with(|w| w.replace(true)) {
            pane::at_quit(|| drop(CURRENT.take()));
        }
        // What the card shows is there already: that flies while the file is read.
        let small = thumbnails::cached(record);
        let from = (home.place)().map(|r| r.offset(-screen.x, -screen.y));
        let stage = match from {
            Some(r) => Stage::new(r, CARD_RADIUS),
            None => Stage::new(target.inset(target.w * 0.06, target.h * 0.06), RADIUS),
        };
        let root = gtk::Overlay::builder().child(&stage.view).build();
        Rc::new_cyclic(|weak: &std::rc::Weak<Look>| {
            let me = weak.clone();
            let changed = move || me.upgrade().into_iter().for_each(|l| l.marks_changed());
            let picture = (record.kind == CaptureKind::Screenshot)
                .then(|| Picture::new(pixels, scale, target, small.clone(), &root, &stage.view, changed));
            stage.show(match &picture {
                Some(p) => Content::Picture(p.clone()),
                None => Content::Playing { still: small, moving: None },
            });
            let me = weak.clone();
            let background = picture.is_some().then(|| Background::new(move || me.upgrade().into_iter().for_each(|l| l.background_changed())));
            let me = weak.clone();
            let on = Rc::new(move |what| me.upgrade().into_iter().for_each(|l| l.act(what)));
            let window = gtk::Window::builder().decorated(false).child(&root).build();
            Look {
                record: record.clone(),
                home,
                window: capture::app_window(window),
                pods: Pods::new(record.kind, picture.as_ref().map(|p| &p.model).zip(background.as_ref()), on),
                root,
                stage,
                picture,
                background,
                small: RefCell::new(None),
                moving: OnceCell::new(),
                screen,
                target: Cell::new(target),
                asks: Cell::new(false),
                copied: Cell::new(false),
                saving: Cell::new(false),
                leaving: Cell::new(false),
                was_active: Cell::new(false),
                elsewhere: Cell::new(false),
            }
        })
    }

    fn play(self: &Rc<Self>, path: &std::path::Path) {
        let me = Rc::downgrade(self);
        let Some(moving) = Moving::start(path, self.record.kind, move || me.upgrade().into_iter().for_each(|l| l.new_frame())) else { return };
        if let Some(v) = &moving.video {
            v.set_loop(true);
            v.set_playing(crate::ui::style::moves());
            let me = Rc::downgrade(self);
            v.connect_playing_notify(move |_| me.upgrade().into_iter().for_each(|l| l.new_frame()));
        }
        self.stage.show(Content::Playing { still: thumbnails::cached(&self.record), moving: Some(moving.clone()) });
        let _ = self.moving.set(moving);
        self.new_frame();
    }

    fn video(&self) -> Option<&Player> {
        self.moving.get()?.video.as_ref()
    }

    fn new_frame(&self) {
        self.stage.view.queue_draw();
        if let Some(v) = self.video() {
            let length = if v.duration() > 0 { v.duration() as f64 / 1e6 } else { self.record.duration.unwrap_or(0.0) };
            self.pods.show_time(v.is_playing(), v.timestamp() as f64 / 1e6, length);
        }
    }

    // ---- the window ----

    fn connect(self: &Rc<Self>) {
        self.window.add_css_class("capio-window");
        helper::tag(&self.window, "overlay-look");
        self.stage.view.update_property(&[gtk::accessible::Property::Label(&naming::title(&self.record))]);
        self.root.add_overlay(&self.pods.root);
        let me = Rc::downgrade(self);
        self.root.connect_get_child_position(move |_, child| me.upgrade()?.place_of(child));
        if let (Some(p), Some(dot)) = (&self.picture, &self.pods.dot) {
            colour_panel::attach(&self.root, &p.model, dot);
        }
        self.connect_mouse();
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let me = Rc::downgrade(self);
        keys.connect_key_pressed(move |_, key, _, mods| {
            let is_done = me.upgrade().is_some_and(|l| l.key(key, mods));
            if is_done { glib::Propagation::Stop } else { glib::Propagation::Proceed }
        });
        self.window.add_controller(keys);
        // Another window that comes forward means the user went on.
        let me = Rc::downgrade(self);
        self.window.connect_is_active_notify(move |w| {
            let Some(l) = me.upgrade() else { return };
            let went = !w.is_active() && l.was_active.replace(w.is_active());
            if went != l.elsewhere.get() && !l.leaving.get() {
                l.elsewhere.set(went);
                if went {
                    l.cancel();
                }
            }
        });
        let me = Rc::downgrade(self);
        self.window.connect_close_request(move |_| {
            me.upgrade().into_iter().for_each(|l| l.cancel());
            glib::Propagation::Stop
        });
    }

    /// The buttons under the picture, but never below the screen: on a small one they lie over its edge.
    fn place_of(&self, child: &gtk::Widget) -> Option<gdk::Rectangle> {
        if child != self.pods.root.upcast_ref::<gtk::Widget>() {
            return self.picture.as_ref()?.place_of(child);
        }
        let (_, wants) = child.preferred_size();
        let y = (self.target.get().max_y() + GAP).min(self.screen.h - f64::from(wants.height()) - MARGIN);
        let x = (self.screen.w - f64::from(wants.width())) / 2.0;
        Some(gdk::Rectangle::new(x.round() as i32, y.round() as i32, wants.width(), wants.height()))
    }

    fn connect_mouse(self: &Rc<Self>) {
        let at = |g: &gtk::GestureDrag, dx: f64, dy: f64| g.start_point().map(|(x, y)| Point::new(x + dx, y + dy));
        let drag = gtk::GestureDrag::new();
        let me = Rc::downgrade(self);
        drag.connect_drag_begin(move |_, x, y| me.upgrade().into_iter().for_each(|l| l.pressed(Point::new(x, y))));
        let me = Rc::downgrade(self);
        drag.connect_drag_update(move |g, dx, dy| {
            if let (Some(p), Some(v)) = (me.upgrade().and_then(|l| l.picture.clone()), at(g, dx, dy)) {
                p.dragged(v);
            }
        });
        let me = Rc::downgrade(self);
        drag.connect_drag_end(move |g, dx, dy| {
            if let (Some(p), Some(v)) = (me.upgrade().and_then(|l| l.picture.clone()), at(g, dx, dy)) {
                p.up(v);
            }
        });
        self.stage.view.add_controller(drag);
        let motion = gtk::EventControllerMotion::new();
        let me = Rc::downgrade(self);
        motion.connect_motion(move |_, x, y| {
            let Some(l) = me.upgrade() else { return };
            let name = l.picture.as_ref().map_or("default", |p| p.cursor(Point::new(x, y)));
            l.stage.view.set_cursor_from_name(Some(name));
        });
        self.stage.view.add_controller(motion);
        let wheel = gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::VERTICAL);
        let me = Rc::downgrade(self);
        wheel.connect_scroll(move |c, _, dy| {
            let Some(p) = me.upgrade().and_then(|l| l.picture.clone()) else { return glib::Propagation::Proceed };
            p.scroll(if c.unit() == gdk::ScrollUnit::Wheel { dy * NOTCH } else { dy });
            glib::Propagation::Stop
        });
        self.stage.view.add_controller(wheel);
    }

    fn pressed(self: &Rc<Self>, v: Point) {
        let buttons = self.place_of(self.pods.root.upcast_ref());
        let buttons = buttons.map_or(self.target.get(), |b| Rect::new(b.x().into(), b.y().into(), b.width().into(), b.height().into()));
        if !self.target.get().union(&buttons).inset(-SLACK, -SLACK).contains(v) {
            self.cancel();
        } else if let Some(p) = &self.picture {
            // With a tool in hand nobody waits for the end of the flight, which takes longer on a slow computer.
            if p.model.tool().is_some() && !self.leaving.get() {
                p.land();
            }
            p.down(v);
        }
    }

    // ---- in and out ----

    fn appear(self: &Rc<Self>, monitor: &gdk::Monitor) {
        self.window.set_default_size(self.screen.w as i32, self.screen.h as i32);
        self.window.fullscreen_on_monitor(monitor);
        self.window.present();
        self.stage.view.grab_focus();
        helper::focus(&self.window);
        // GNOME asks for a next frame once the one before it is on the screen: the second one of the right size flies.
        let (me, frames) = (Rc::downgrade(self), Cell::new(0));
        self.stage.view.add_tick_callback(move |view, _| {
            let Some(l) = me.upgrade() else { return glib::ControlFlow::Break };
            view.queue_draw();
            if f64::from(view.width()) >= l.screen.w - 1.0 {
                frames.set(frames.get() + 1);
            }
            if frames.get() < 3 {
                return glib::ControlFlow::Continue;
            }
            l.fly_in();
            glib::ControlFlow::Break
        });
    }

    fn fly_in(self: &Rc<Self>) {
        if self.leaving.get() {
            return;
        }
        helper::keep_above(&self.window, true);
        (self.home.shown)();
        self.pods.come();
        let picture = self.picture.clone();
        let how = Flight { radius: RADIUS, veil: DARK, response: 0.42, damping: 0.8 };
        self.stage.fly(self.target.get(), how, move || picture.iter().for_each(|p| p.land()));
    }

    /// Back to where it came from, without the marks that were not saved. `place` on the desktop is where a copy goes.
    fn close(self: &Rc<Self>, place: Option<Rect>) {
        if self.leaving.replace(true) {
            return;
        }
        self.ask(false);
        self.pods.leave();
        if let Some(p) = &self.picture {
            p.model.show_colours(false);
            p.leave(place.is_some());
        }
        if place.is_none() {
            self.stage.drop_bed();
        }
        let me = Rc::downgrade(self);
        let gone = move || me.upgrade().into_iter().for_each(|l| l.finish());
        let Some(back) = place.or_else(|| (self.home.place)()) else { return self.fade(gone) };
        let how = Flight { radius: CARD_RADIUS, veil: 0.0, response: 0.4, damping: 0.84 };
        self.stage.fly(back.offset(-self.screen.x, -self.screen.y), how, gone);
    }

    /// Thrown away, or nowhere to go back to: it only disappears.
    fn fade(self: &Rc<Self>, then: impl FnOnce() + 'static) {
        let (root, then, left) = (self.root.clone(), Cell::new(Some(then)), Cell::new(1.0));
        capture::glass::animate(&self.root, move |dt| {
            left.set(left.get() - dt / FADE);
            root.set_opacity(left.get().max(0.0));
            if left.get() > 0.0 {
                return false;
            }
            then.take().into_iter().for_each(|f| f());
            true
        });
    }

    /// Off the screen, now.
    fn finish(self: &Rc<Self>) {
        let is_mine = CURRENT.with(|c| c.borrow().as_ref().is_some_and(|l| Rc::ptr_eq(l, self)));
        if !is_mine {
            return;
        }
        CURRENT.take();
        self.leaving.set(true);
        self.moving.get().into_iter().for_each(|m| m.stop());
        self.picture.iter().for_each(|p| p.stop_reading());
        (self.home.closed)(self.elsewhere.get());
        // The card is drawn by then: without a gap the picture seems to stay where it landed.
        let window = self.window.clone();
        glib::timeout_add_local_once(Duration::from_millis(40), move || window.destroy());
    }

    // ---- along the picture, through the video ----

    fn scroll(&self, d: f64) {
        self.picture.iter().for_each(|p| p.scroll(d));
    }

    fn step(&self, seconds: f64) {
        if let Some(v) = self.video() {
            self.seek(v.timestamp() as f64 / 1e6 + seconds);
        }
    }

    fn seek(&self, seconds: f64) {
        if let Some(v) = self.video() {
            v.seek((seconds.max(0.0) * 1e6).min(v.duration() as f64) as i64);
            self.new_frame();
        }
    }

    // ---- what the buttons do ----

    fn act(self: &Rc<Self>, what: Do) {
        if self.leaving.get() {
            return;
        }
        match what {
            Do::Background => self.background.iter().for_each(|b| b.toggle()),
            Do::Copy => self.copy(),
            Do::Done => self.done(),
            Do::Discard => self.close(None),
            Do::Keep => self.ask(false),
            Do::Toggle => self.video().into_iter().for_each(|v| v.set_playing(!v.is_playing())),
            Do::Seek(share) => {
                let length = self.video().map_or(0, |v| v.duration()) as f64 / 1e6;
                self.seek(share * length);
            }
            Do::Trim => {
                self.finish();
                (self.home.trim)(&self.record);
            }
            Do::Delete => {
                self.leaving.set(true);
                let me = self.clone();
                self.fade(move || {
                    me.finish();
                    (me.home.delete)(&me.record);
                });
            }
        }
    }

    fn marks_changed(&self) {
        self.copied.set(false);
        self.pods.set_marks(self.has_changes());
    }

    fn has_marks(&self) -> bool {
        self.picture.as_ref().is_some_and(|p| p.has_marks())
    }

    /// Something that is not in the file.
    fn has_changes(&self) -> bool {
        self.has_marks() || self.background.as_ref().is_some_and(|b| b.style().is_some())
    }

    fn has_unsaved(&self) -> bool {
        self.has_changes() && !self.copied.get()
    }

    fn ask(&self, on: bool) {
        if self.asks.replace(on) == on {
            return;
        }
        self.picture.iter().for_each(|p| p.model.show_colours(false));
        self.stage.view.grab_focus();
        if on {
            self.background.iter().for_each(|b| b.close());
        }
        self.pods.set_asks(on, if self.has_marks() { "your drawings" } else { "the background" });
    }

    /// Esc, or a click next to the picture. Marks are not thrown away unasked.
    fn cancel(self: &Rc<Self>) {
        if self.has_unsaved() { self.ask(true) } else { self.close(None) }
    }

    /// The picture with its marks, or the file of a recording.
    fn copy(self: &Rc<Self>) {
        let Some(scale) = self.picture.as_ref().filter(|_| self.has_changes()).map(|p| p.scale) else {
            clipboard::copy_capture(&self.record);
            self.pods.copied();
            return;
        };
        let (made, size) = (self.exported(), prefs::get().image_size);
        let me = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let out = made.await;
            // Encoding a 5K picture takes a moment: next to GTK's thread.
            let png = gio::spawn_blocking(move || library::encode(out?, scale, "png", &size).ok().map(|(png, _)| png));
            let is_copied = png.await.ok().flatten().is_some_and(|png| clipboard::copy_png(&png));
            if !is_copied {
                toast::error("Could not copy the picture", "The marks could not be added. The original is unchanged.");
            } else if let Some(l) = me.upgrade() {
                l.copied.set(true);
                l.pods.copied();
            }
        });
    }

    /// Return: a picture with marks or a background becomes a new screenshot next to the original; without it only closes.
    fn done(self: &Rc<Self>) {
        let Some(scale) = self.picture.as_ref().filter(|_| self.has_changes()).map(|p| p.scale) else { return self.close(None) };
        if self.saving.replace(true) {
            return;
        }
        let (made, busy, me) = (self.exported(), library::saving(), self.clone());
        glib::spawn_future_local(async move {
            let _busy = busy;
            let out = made.await;
            me.saving.set(false);
            let Some(out) = out else {
                toast::error("Could not save the picture", "The marks or the background could not be added. The original is unchanged.");
                return;
            };
            let place = (me.home.copy_place)(out.width(), out.height());
            library::save_screenshot(out, scale, None);
            me.close(place);
        });
    }
}

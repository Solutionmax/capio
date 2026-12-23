//! Mirrors Capio/TrimStrip.swift: the film strip that takes the place of the bar right after Stop. The recording plays
//! where it was made, over a dark screen: keep a part of it, all of it, or nothing.
use super::film::{Film, Wish};
use super::trimmer;
use super::zoom::VideoZoom;
use crate::capture::flight;
use crate::core::geometry::Rect;
use crate::core::place::bar;
use crate::core::trim::TrimRange;
use crate::helper;
use crate::ui::style;
use gtk::prelude::*;
use gtk::{gdk, gio, glib};
use image::RgbaImage;
use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::time::Duration;

/// The groups next to the strip: buttons, length, Save and the room between them.
const BESIDE: f64 = 325.0;
const TOP_BAR: f64 = 32.0;
const RADIUS: f64 = 10.0;

const CSS: &str = "
.capio-trim { background-color: rgba(4,16,24,0); transition: background-color 200ms ease-out; }
.capio-trim.shown { background-color: rgba(4,16,24,0.5); }
.capio-trim .film { border-radius: 10px; opacity: 0; transition: opacity 200ms ease-out; }
.capio-trim .capio-film { opacity: 0; transform: scale(0.86); transform-origin: 50% 50%;
  transition: opacity 180ms ease-out, transform 380ms cubic-bezier(0.3, 1.4, 0.5, 1); }
.capio-trim.shown .film, .capio-trim.shown .capio-film { opacity: 1; transform: none; }
.capio-trim.calm, .capio-trim.calm .film, .capio-trim.calm .capio-film { transition: none; transform: none; }
";

/// What stays of the recording.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kept {
    All,
    Part(TrimRange),
    Nothing,
}

struct Stage {
    window: gtk::Window,
    root: gtk::Overlay,
    film: Rc<Film>,
    origin: (i32, i32),
    screen: (i32, i32),
    /// Where the recording plays, in global logical pixels.
    area: Rect,
    /// Its first frame, which flies to the card.
    still: RefCell<Option<RgbaImage>>,
    done: RefCell<Option<Box<dyn FnOnce(Kept)>>>,
}

thread_local! {
    static CURRENT: RefCell<Option<Rc<Stage>>> = const { RefCell::new(None) };
}

/// `area`: what was recorded, from the monitor's top left. `zoom`: the way to the clicks, when there were any. `done` always
/// comes, once.
pub fn show(video: &Path, duration: f64, monitor: &gdk::Monitor, area: Rect, zoom: Option<Rc<VideoZoom>>, done: impl FnOnce(Kept) + 'static) {
    keep_all(); // one at a time: an older one keeps what it has
    super::windows::load_css(CSS);
    let (g, screen) = (crate::ui::desk::frame(monitor), Rect::new(0.0, 0.0, monitor.geometry().width().into(), monitor.geometry().height().into()));
    // On a small screen the strip gives way, the buttons do not.
    let width = 430f64.min(screen.w * 0.42).round();
    let film = Film::new(video, duration, width, zoom, |wish| {
        if let Some(s) = CURRENT.with(|c| c.borrow().clone()) {
            s.finish(match wish {
                Wish::Save => s.film.kept().map_or(Kept::All, Kept::Part),
                Wish::Whole => Kept::All,
                Wish::Delete => Kept::Nothing,
            });
        }
    });
    film.loops.set(true);
    let window = super::windows::overlay_window("overlay-trim");
    window.set_default_size(g.width(), g.height());
    if !helper::available() {
        window.set_resizable(true);
        window.fullscreen_on_monitor(monitor); // the only way to its place; it hides the top bar and the dock
    }
    let root = layout(&film, area, screen);
    window.set_child(Some(&root));
    let stage = Rc::new(Stage {
        window,
        root,
        film,
        origin: (g.x(), g.y()),
        screen: (g.width(), g.height()),
        area: area.offset(g.x().into(), g.y().into()),
        still: RefCell::new(None),
        done: RefCell::new(Some(Box::new(done))),
    });
    CURRENT.with(|c| c.replace(Some(stage.clone())));
    stage.show();
}

/// Every open strip saves all it has. Whether there was one.
pub fn keep_all() -> bool {
    let stage = CURRENT.with(|c| c.borrow().clone());
    stage.inspect(|s| s.finish(Kept::All)).is_some()
}

fn layout(film: &Film, area: Rect, screen: Rect) -> gtk::Overlay {
    let picture = gtk::Picture::for_paintable(&film.media);
    picture.set_content_fit(gtk::ContentFit::Contain);
    picture.set_overflow(gtk::Overflow::Hidden);
    picture.add_css_class("film");
    let root = gtk::Overlay::new();
    root.add_css_class("capio-trim");
    if !style::moves() {
        root.add_css_class("calm");
    }
    root.set_size_request(screen.w as i32, screen.h as i32); // or GNOME keeps it beside the dock
    root.add_overlay(&picture);
    root.add_overlay(&film.pods);
    root.connect_get_child_position(move |_, child| {
        let r = if child.is::<gtk::Picture>() {
            area
        } else {
            let natural = f64::from(child.preferred_size().1.width());
            // Placed for the usual width, so a longer time does not move it.
            Rect { w: natural, ..bar::frame(&area, natural.max(BESIDE), &screen, TOP_BAR) }
        };
        Some(gdk::Rectangle::new(r.x.round() as i32, r.y.round() as i32, r.w.round() as i32, r.h.round() as i32))
    });
    root
}

impl Stage {
    fn show(self: &Rc<Self>) {
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let film = Rc::downgrade(&self.film);
        keys.connect_key_pressed(move |_, key, _, mods| film.upgrade().is_some_and(|f| f.key(key, mods)).into());
        self.window.add_controller(keys);
        // Closed from outside (Alt F4): nothing is thrown away.
        self.window.connect_close_request(|_| {
            keep_all();
            glib::Propagation::Stop
        });
        let (root, all) = (self.root.clone(), gtk::cairo::RectangleInt::new(0, 0, self.screen.0, self.screen.1));
        helper::present_at(&self.window, self.origin.0, self.origin.1, all, move || root.add_css_class("shown"));
        helper::focus(&self.window);
        self.film.load(|f| f.preview());
        let (me, path) = (Rc::downgrade(self), self.film.path());
        glib::spawn_future_local(async move {
            let still = gio::spawn_blocking(move || trimmer::still(&path)).await.ok().flatten();
            if let Some(s) = me.upgrade() {
                s.still.replace(still);
            }
        });
    }

    fn finish(self: &Rc<Self>, kept: Kept) {
        let Some(done) = self.done.take() else { return };
        CURRENT.with(|c| c.replace(None));
        self.film.stop(); // lets go of the file before it is cut
        if let Some(still) = self.still.take().filter(|_| kept != Kept::Nothing) {
            flight::launch(&still, self.area, RADIUS, || {});
        }
        self.root.remove_css_class("shown");
        self.root.set_can_target(false);
        let window = self.window.clone();
        let fade = if style::moves() { 220 } else { 0 };
        glib::timeout_add_local_once(Duration::from_millis(fade), move || window.destroy());
        done(kept);
    }
}

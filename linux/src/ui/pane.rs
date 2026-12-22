//! The window of the overview and of the clipboard list: a sheet of clear glass that grows out of what was pressed and
//! goes back into it (GrowingPane in Capio/PaneParts.swift). The window is larger than the sheet, for its shadow and its
//! spring, and only the sheet takes clicks. What is on the sheet keeps its size, so nothing in it moves about.
use crate::core::geometry::Rect;
use crate::core::spring::SpringRect;
use crate::helper;
use crate::ui::pane_parts::menu_is_open;
use crate::ui::style;
use gtk::prelude::*;
use gtk::{cairo, gdk, glib};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

// Not quite 0: GTK draws no frame for a window with nothing in it, and GNOME shows no window without a frame.
const CSS: &str = "
.capio-glass { opacity: 0.01; border-radius: 30px; transition: opacity 110ms ease-in 130ms; }
.capio-glass.shown { opacity: 1; transition: opacity 100ms ease-out; }
.capio-glass.gone { transition: none; }
.capio-glass > .ink { opacity: 0; transition: opacity 110ms ease-out; }
.capio-glass.shown > .ink { opacity: 1; transition: opacity 240ms ease-out 90ms; }
";
const RADIUS: f64 = 30.0;
/// How long the sheet takes to go back.
const CLOSING: Duration = Duration::from_millis(250);
/// This long without the keyboard and it went to another window. A menu that closes gives it back sooner.
const LEFT: Duration = Duration::from_millis(100);
/// Room around the sheet for its shadow.
pub const ROOM: f64 = 58.0;

/// Ubuntu 26.04 gives the keyboard to every window that appears, so also to a message of Capio itself.
fn card_has_keyboard() -> bool {
    let is_card = |w: &gtk::Window| w.is_active() && w.title().is_some_and(|t| t.starts_with("capio:toast"));
    gtk::Window::list_toplevels().iter().filter_map(|w| w.downcast_ref()).any(is_card)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Closed,
    Open,
    Closing,
}

pub struct Pane {
    pub window: gtk::Window,
    stage: gtk::Overlay,
    glass: gtk::Overlay,
    from: Cell<Rect>,
    to: Cell<Rect>,
    shape: Cell<SpringRect>,
    last: Cell<i64>,
    state: Cell<State>,
    /// Counts the times it opened and closed: a late step of an earlier time does nothing.
    turn: Cell<u32>,
    /// For how many more frames Wayland is told what takes clicks: GTK takes that back when it shows the window.
    tell: Cell<u32>,
    on_closed: RefCell<Option<Box<dyn Fn()>>>,
}

impl Pane {
    /// `tag` is how the helper finds the window; `content` gets the size of the sheet.
    pub fn new(tag: &str, content: &impl IsA<gtk::Widget>) -> Rc<Pane> {
        thread_local! { static LOADED: Cell<bool> = const { Cell::new(false) }; }
        if !LOADED.with(|l| l.replace(true)) {
            style::add(CSS);
        }
        let window = crate::capture::app_window(gtk::Window::builder().decorated(false).resizable(false).build());
        window.add_css_class("capio-window");
        window.set_hide_on_close(true);
        helper::tag(&window, tag);
        let (stage, glass) = (gtk::Overlay::new(), gtk::Overlay::new());
        stage.set_child(Some(&gtk::Box::new(gtk::Orientation::Vertical, 0)));
        glass.set_child(Some(&gtk::Box::new(gtk::Orientation::Vertical, 0)));
        glass.set_overflow(gtk::Overflow::Hidden);
        glass.add_css_class("capio-pane");
        glass.add_css_class("capio-glass");
        content.add_css_class("ink");
        glass.add_overlay(content);
        stage.add_overlay(&glass);
        window.set_child(Some(&stage));
        let pane = Rc::new(Pane {
            window,
            stage,
            glass,
            from: Cell::default(),
            to: Cell::default(),
            shape: Cell::new(SpringRect::new(Rect::default(), RADIUS)),
            last: Cell::new(0),
            state: Cell::new(State::Closed),
            turn: Cell::new(0),
            tell: Cell::new(0),
            on_closed: RefCell::new(None),
        });
        pane.place_parts();
        pane
    }

    fn place_parts(self: &Rc<Self>) {
        let me = Rc::downgrade(self);
        self.stage.connect_get_child_position(move |_, _| me.upgrade().map(|p| whole(&p.shape.get().rect())));
        let me = Rc::downgrade(self);
        self.glass.connect_get_child_position(move |_, _| {
            let p = me.upgrade()?;
            let (to, now) = (p.to.get(), p.shape.get().rect());
            Some(whole(&to.offset(-now.x, -now.y)))
        });
    }

    /// Runs `f` once the sheet is gone from the screen.
    pub fn connect_closed(&self, f: impl Fn() + 'static) {
        self.on_closed.replace(Some(Box::new(f)));
    }

    /// `f` when another window took the keyboard. Not while a menu of the pane has it: then it is asked again.
    pub fn connect_left(&self, f: impl Fn() + 'static) {
        let f = Rc::new(f);
        self.window.connect_is_active_notify(move |w| {
            if w.is_active() || !w.is_visible() {
                return;
            }
            let (w, f) = (w.downgrade(), f.clone());
            glib::timeout_add_local(LEFT, move || {
                let Some(w) = w.upgrade().filter(|w| w.is_visible() && !w.is_active()) else {
                    return glib::ControlFlow::Break;
                };
                if menu_is_open() {
                    return glib::ControlFlow::Continue;
                }
                if card_has_keyboard() {
                    helper::focus(&w);
                    return glib::ControlFlow::Break;
                }
                f();
                glib::ControlFlow::Break
            });
        });
    }

    pub fn is_open(&self) -> bool {
        self.state.get() == State::Open
    }

    /// The window goes to `at` on the desktop and is `size` large; the sheet grows in it from `from` to `to`.
    pub fn open(self: &Rc<Self>, at: (i32, i32), size: (i32, i32), from: Rect, to: Rect) {
        self.from.set(from);
        self.to.set(to);
        self.shape.set(SpringRect::new(from, RADIUS));
        self.state.set(State::Open);
        self.glass.remove_css_class("gone");
        let turn = self.next_turn();
        self.stage.set_size_request(size.0, size.1);
        self.stage.queue_allocate();
        self.window.present();
        let me = Rc::downgrade(self);
        // Out of sight until the helper has put it in its place.
        helper::place_then(&self.window, at.0, at.1, move || {
            if let Some(p) = me.upgrade().filter(|p| p.turn.get() == turn) {
                p.glass.add_css_class("shown");
                p.tell.set(3);
                p.go(to, 0.42, 0.78);
                helper::focus(&p.window);
            }
        });
    }

    /// Goes back to where it came from.
    pub fn close(self: &Rc<Self>) {
        if self.state.get() != State::Open {
            return;
        }
        self.state.set(State::Closing);
        let turn = self.next_turn();
        self.glass.remove_css_class("shown");
        self.tell.set(3);
        self.go(self.from.get(), 0.3, 0.95);
        let me = Rc::downgrade(self);
        let last_frame = move || {
            if let Some(p) = me.upgrade().filter(|p| p.turn.get() == turn) {
                p.hide();
            }
        };
        glib::timeout_add_local_once(if style::moves() { CLOSING } else { Duration::ZERO }, last_frame);
    }

    /// Takes the window away once the sheet is drawn out of sight. On a slow computer it can lag behind its time, and
    /// GNOME lets what it saw last fade away by itself: that would be in a screenshot that starts now.
    fn hide(self: &Rc<Self>) {
        const FRAMES: u8 = 3;
        const TRIES: u8 = 20;
        self.glass.add_css_class("gone");
        let (drawn, seen) = (Rc::new(Cell::new(0)), Cell::new(0));
        let count = drawn.clone();
        self.stage.add_tick_callback(move |stage, _| {
            stage.queue_draw();
            count.set(count.get() + 1);
            if count.get() < FRAMES { glib::ControlFlow::Continue } else { glib::ControlFlow::Break }
        });
        let (me, turn) = (Rc::downgrade(self), self.turn.get());
        // A window that GNOME does not show gets no frames: then it goes after a while.
        glib::timeout_add_local(Duration::from_millis(16), move || {
            seen.set(seen.get() + 1);
            if drawn.get() < FRAMES && seen.get() < TRIES {
                return glib::ControlFlow::Continue;
            }
            if let Some(p) = me.upgrade().filter(|p| p.turn.get() == turn) {
                p.state.set(State::Closed);
                p.window.set_visible(false);
                if let Some(f) = p.on_closed.borrow().as_ref() {
                    f();
                }
            }
            glib::ControlFlow::Break
        });
    }

    fn next_turn(&self) -> u32 {
        self.turn.set(self.turn.get().wrapping_add(1));
        self.turn.get()
    }

    fn go(self: &Rc<Self>, to: Rect, response: f64, damping: f64) {
        if !style::moves() {
            self.shape.set(SpringRect::new(to, RADIUS));
            self.stage.queue_allocate();
        } else {
            self.shape.set(self.shape.get().going(to, RADIUS, response, damping, 0.0, (0.0, 0.0)));
        }
        self.last.set(0);
        let (me, turn) = (Rc::downgrade(self), self.turn.get());
        self.stage.add_tick_callback(move |_, clock| {
            let Some(p) = me.upgrade().filter(|p| p.turn.get() == turn) else { return glib::ControlFlow::Break };
            p.step(clock.frame_time())
        });
    }

    fn step(&self, now: i64) -> glib::ControlFlow {
        self.tell_reach();
        let before = self.last.replace(now);
        let dt = if before == 0 { 0.0 } else { (now - before).clamp(0, 100_000) as f64 / 1e6 };
        let shape = self.shape.get().stepped(dt);
        self.shape.set(shape);
        self.stage.queue_allocate();
        if shape.is_at_rest() && self.tell.get() == 0 { glib::ControlFlow::Break } else { glib::ControlFlow::Continue }
    }

    /// Only the sheet takes clicks; next to it they go to what lies under the window.
    fn tell_reach(&self) {
        let Some(surface) = self.window.surface().filter(|_| self.tell.get() > 0) else { return };
        self.tell.set(self.tell.get() - 1);
        let r = if self.is_open() { whole(&self.to.get()) } else { gdk::Rectangle::new(0, 0, 0, 0) };
        let input = cairo::RectangleInt::new(r.x(), r.y(), r.width(), r.height());
        surface.set_input_region(Some(&cairo::Region::create_rectangle(&input)));
        self.stage.queue_draw(); // Wayland takes the region with the next frame
    }
}

/// Runs `f` when Capio quits. For what holds a window until then: at the very end of the process GTK is gone already.
pub fn at_quit(f: impl Fn() + 'static) {
    if let Some(app) = gtk::gio::Application::default() {
        app.connect_shutdown(move |_| f());
    }
}

fn whole(r: &Rect) -> gdk::Rectangle {
    gdk::Rectangle::new(r.x.round() as i32, r.y.round() as i32, (r.w.round() as i32).max(1), (r.h.round() as i32).max(1))
}

//! Mirrors Capio/PagePanels.swift: what is shown while a page is put together. The rest of the screen a little darker, a
//! white edge around the area, the picture that grows next to it, and the buttons. One window over the whole monitor;
//! clicks and scrolling go through it, except on the buttons. The helper keeps it out of the pictures.
use super::{export, render};
use crate::core::geometry::{Rect, Size};
use crate::core::place::bar;
use crate::core::spring::Spring;
use crate::helper;
use crate::ui::style;
use gtk::prelude::*;
use gtk::{cairo, gdk, glib};
use image::RgbaImage;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

const CSS: &str = "
.capio-page { opacity: 0; transform: scale(0.86); transition: opacity 160ms ease-out, transform 260ms cubic-bezier(0.3, 1.5, 0.5, 1); }
.capio-page.shown { opacity: 1; transform: none; }
.capio-page.calm { transition: none; transform: none; }
.capio-page label.part { font-size: 14.5px; font-weight: 600; padding: 0 12px 0 0; }
.capio-page spinner { min-width: 16px; min-height: 16px; margin: 0 9px 0 12px; }
";
const SWEEP: Duration = Duration::from_millis(300);
const SWEEP_HEIGHT: f64 = 54.0;
/// The top bar of GNOME, which the buttons stay clear of.
const TOP: f64 = 32.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wish {
    None,
    Stop,
    Cancel,
}

struct Strip {
    picture: Option<cairo::ImageSurface>,
    w: Spring,
    h: Spring,
}

pub struct PageView {
    window: gtk::Window,
    canvas: gtk::DrawingArea,
    pods: gtk::Box,
    label: gtk::Label,
    area: Rect,
    screen: Size,
    origin: (i32, i32),
    wish: Cell<Wish>,
    strip: RefCell<Strip>,
    shown: Cell<Spring>,
    sweep: Cell<Option<Instant>>,
    last: Cell<i64>,
    has_note: Cell<bool>,
    /// Where the buttons are, and for how many more frames that is told to Wayland: GTK takes the region back when it
    /// shows the window.
    reach: Cell<Option<gdk::Rectangle>>,
    tell: Cell<u32>,
}

impl PageView {
    pub const PREVIEW_WIDTH: u32 = 300;

    /// `area` on the monitor, which is `screen` large. Needs the helper, as a full page does.
    pub fn new(monitor: &gdk::Monitor, area: Rect, screen: Size) -> Rc<PageView> {
        super::style::load(); // the see through window
        crate::record::windows::load_css(CSS);
        let window = crate::capture::app_window(gtk::Window::builder().decorated(false).build());
        window.add_css_class("capio-clear");
        helper::tag(&window, "page");
        window.set_default_size(screen.w as i32, screen.h as i32);
        window.set_resizable(false); // or GNOME maximizes it. Not full screen: that hides the top bar and the dock.
        let place = crate::ui::desk::frame(monitor);
        let view = Rc::new(PageView {
            window,
            canvas: gtk::DrawingArea::new(),
            pods: gtk::Box::new(gtk::Orientation::Horizontal, bar::POD_GAP as i32),
            label: gtk::Label::new(Some("Part 1")),
            area,
            screen,
            origin: (place.x(), place.y()),
            wish: Cell::new(Wish::None),
            strip: RefCell::new(Strip { picture: None, w: Spring::new(0.0), h: Spring::new(0.0) }),
            shown: Cell::new(Spring::new(0.0)),
            sweep: Cell::new(None),
            last: Cell::new(0),
            has_note: Cell::new(false),
            reach: Cell::new(Some(gdk::Rectangle::new(0, 0, 0, 0))),
            tell: Cell::new(3),
        });
        view.build();
        view
    }

    fn build(self: &Rc<Self>) {
        let part = pod();
        let spinner = gtk::Spinner::new();
        spinner.start();
        self.label.add_css_class("part");
        self.label.add_css_class("num");
        part.append(&spinner);
        part.append(&self.label);
        let cancel = pod();
        cancel.append(&self.button("Cancel", "capio-btn text", "Stop without a picture (Esc)", Wish::Cancel));
        let stop = self.button("Stop here ⏎", "capio-go tall", "Keep what there is so far (Return)", Wish::Stop);
        self.pods.add_css_class("capio-page");
        if !style::moves() {
            self.pods.add_css_class("calm");
        }
        [part.upcast_ref::<gtk::Widget>(), cancel.upcast_ref(), stop.upcast_ref()].iter().for_each(|w| self.pods.append(*w));
        let root = gtk::Overlay::new();
        self.canvas.set_can_target(false);
        root.set_child(Some(&self.canvas));
        root.set_size_request(self.screen.w as i32, self.screen.h as i32); // or GNOME keeps it beside the dock
        root.add_overlay(&self.pods);
        let (area, screen, me) = (self.area, self.screen, Rc::downgrade(self));
        root.connect_get_child_position(move |_, child| {
            let (_, natural) = child.preferred_size();
            let bounds = Rect::new(0.0, 0.0, screen.w, screen.h);
            let r = bar::frame(&area, f64::from(natural.width()), &bounds, TOP);
            let place = gdk::Rectangle::new(r.x.round() as i32, r.y.round() as i32, natural.width(), natural.height());
            if let Some(v) = me.upgrade() {
                v.reach.set(Some(place));
                v.tell.set(3);
            }
            Some(place)
        });
        self.window.set_child(Some(&root));
        let me = Rc::downgrade(self);
        self.canvas.set_draw_func(move |_, cr, _, _| {
            if let Some(Err(e)) = me.upgrade().map(|v| v.draw(cr)) {
                eprintln!("capio: full page view: {e}");
            }
        });
        let me = Rc::downgrade(self);
        self.canvas.add_tick_callback(move |_, clock| {
            let Some(v) = me.upgrade() else { return glib::ControlFlow::Break };
            v.tick(clock.frame_time());
            glib::ControlFlow::Continue
        });
        let (keys, me) = (gtk::EventControllerKey::new(), Rc::downgrade(self));
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        keys.connect_key_pressed(move |_, key, _, _| {
            let wish = match key {
                gdk::Key::Escape => Wish::Cancel,
                gdk::Key::Return | gdk::Key::KP_Enter => Wish::Stop,
                _ => return glib::Propagation::Proceed,
            };
            if let Some(v) = me.upgrade() {
                v.ask(wish);
            }
            glib::Propagation::Stop
        });
        self.window.add_controller(keys);
    }

    fn button(self: &Rc<Self>, title: &str, classes: &str, tip: &str, wish: Wish) -> gtk::Button {
        let b = gtk::Button::with_label(title);
        classes.split(' ').for_each(|c| b.add_css_class(c));
        b.set_tooltip_text(Some(tip));
        let me = Rc::downgrade(self);
        b.connect_clicked(move |_| {
            if let Some(v) = me.upgrade() {
                v.ask(wish);
            }
        });
        b
    }

    /// Cancel always counts; Stop only as long as nothing was asked yet.
    fn ask(&self, wish: Wish) {
        if wish == Wish::Cancel || self.wish.get() == Wish::None {
            self.wish.set(wish);
        }
    }

    pub fn wish(&self) -> Wish {
        self.wish.get()
    }

    pub fn show(&self) {
        // Nothing of it takes the mouse until the buttons have their place (`tell_reach`).
        let (none, pods) = (cairo::RectangleInt::new(0, 0, 0, 0), self.pods.clone());
        helper::present_at(&self.window, self.origin.0, self.origin.1, none, move || pods.add_css_class("shown"));
        self.tell.set(6); // after those of `present_at`
        helper::focus(&self.window); // Esc and Return
        self.shown.set(if style::moves() { self.shown.get().going(1.0, 0.25, 0.999, 0.0) } else { Spring::new(1.0) });
    }

    /// Gone at once: the saved picture shows itself in the card.
    pub fn hide(&self) {
        self.window.set_visible(false);
        let w = self.window.clone();
        glib::idle_add_local_once(move || w.destroy());
    }

    /// Said instead of the part it is at.
    pub fn set_note(&self, note: &str) {
        self.has_note.set(true);
        self.label.set_text(note);
    }

    /// The picture is this long now.
    pub fn grow(&self, small: &RgbaImage, parts: usize) {
        // A click in the page gave that the keyboard, and with it Esc and Return.
        if !self.window.is_active() {
            helper::focus(&self.window);
        }
        if !self.has_note.get() {
            self.label.set_text(&format!("Part {}", parts.max(1)));
        }
        let Ok(surface) = export::to_surface(small) else { return };
        let to = strip_size((f64::from(small.width()), f64::from(small.height())), &self.room());
        let mut s = self.strip.borrow_mut();
        let moves = style::moves() && s.picture.is_some();
        let go = |v: Spring, to: f64| if moves { v.going(to, 0.42, 0.82, 0.0) } else { Spring::new(to) };
        *s = Strip { picture: Some(surface), w: go(s.w, to.w), h: go(s.h, to.h) };
        drop(s);
        if style::moves() {
            self.sweep.set(Some(Instant::now()));
        }
        self.canvas.queue_draw();
    }

    /// Where the growing picture may go: right of the area, over it when there is no place.
    fn room(&self) -> Rect {
        let y = self.area.y.max(40.0);
        let w = (self.area.w * 0.4).clamp(60.0, 150.0);
        let x = (self.area.max_x() + 20.0).min(self.screen.w - w - 16.0);
        Rect::new(x, y, w, self.area.h.max(260.0).min(self.screen.h - y - 24.0))
    }

    /// The growing picture, on the monitor.
    pub fn strip_place(&self) -> Rect {
        let (s, room) = (self.strip.borrow(), self.room());
        Rect::new(room.x, room.y, s.w.target.max(1.0), s.h.target.max(1.0))
    }

    /// Everything but the buttons lets clicks and scrolling through to the page.
    fn tell_reach(&self) {
        let (Some(r), Some(surface)) = (self.reach.get().filter(|_| self.tell.get() > 0), self.window.surface()) else { return };
        self.tell.set(self.tell.get() - 1);
        let input = cairo::RectangleInt::new(r.x(), r.y(), r.width(), r.height());
        surface.set_input_region(Some(&cairo::Region::create_rectangle(&input)));
        self.canvas.queue_draw(); // Wayland takes the region with the next frame
    }

    fn tick(&self, now: i64) {
        self.tell_reach();
        let dt = (now - self.last.replace(now)).clamp(0, 50_000) as f64 / 1e6;
        let sweeping = self.sweep.get().is_some();
        let mut s = self.strip.borrow_mut();
        if s.w.is_at_rest() && s.h.is_at_rest() && self.shown.get().value == self.shown.get().target && !sweeping {
            return;
        }
        (s.w, s.h) = (s.w.stepped(dt), s.h.stepped(dt));
        // A share from 0 to 1: at rest long before a spring in points would be.
        let shown = self.shown.get().stepped(dt);
        self.shown.set(if (shown.value - shown.target).abs() < 0.01 { Spring::new(shown.target) } else { shown });
        if self.sweep.get().is_some_and(|t| t.elapsed() > SWEEP) {
            self.sweep.set(None);
        }
        self.canvas.queue_draw();
    }

    fn draw(&self, cr: &cairo::Context) -> Result<(), cairo::Error> {
        let (a, shown) = (self.area, self.shown.get().value.clamp(0.0, 1.0));
        let radius = 10f64.min(a.w / 2.0).min(a.h / 2.0);
        cr.set_fill_rule(cairo::FillRule::EvenOdd);
        cr.rectangle(0.0, 0.0, self.screen.w, self.screen.h);
        render::rounded(cr, &a, radius);
        cr.set_source_rgba(4.0 / 255.0, 16.0 / 255.0, 24.0 / 255.0, 0.5 * shown);
        cr.fill()?;
        render::rounded(cr, &a.inset(-1.0, -1.0), radius + 1.0);
        cr.set_source_rgba(1.0, 1.0, 1.0, 0.95 * shown);
        cr.set_line_width(2.0);
        cr.stroke()?;
        if let Some(t) = self.sweep.get() {
            self.draw_sweep(cr, (t.elapsed().as_secs_f64() / SWEEP.as_secs_f64()).min(1.0), radius)?;
        }
        self.draw_strip(cr)
    }

    /// A light that runs down the area once: this part is in.
    fn draw_sweep(&self, cr: &cairo::Context, t: f64, radius: f64) -> Result<(), cairo::Error> {
        let (a, light) = (self.area, (t * std::f64::consts::PI).sin());
        let y = a.y - SWEEP_HEIGHT + (a.h + SWEEP_HEIGHT) * t * t * (3.0 - 2.0 * t);
        cr.save()?;
        render::rounded(cr, &a, radius);
        cr.clip();
        let g = cairo::LinearGradient::new(0.0, y, 0.0, y + SWEEP_HEIGHT);
        g.add_color_stop_rgba(0.0, 1.0, 1.0, 1.0, 0.0);
        g.add_color_stop_rgba(1.0, 1.0, 1.0, 1.0, 0.55 * light);
        cr.set_source(&g)?;
        cr.rectangle(a.x, y, a.w, SWEEP_HEIGHT);
        cr.fill()?;
        cr.set_source_rgba(1.0, 1.0, 1.0, light);
        cr.rectangle(a.x, y + SWEEP_HEIGHT - 2.5, a.w, 2.5);
        cr.fill()?;
        cr.restore()
    }

    /// The picture so far, with its white edge. What does not fit goes off at the top: the newest part stays in view.
    fn draw_strip(&self, cr: &cairo::Context) -> Result<(), cairo::Error> {
        let (s, room) = (self.strip.borrow(), self.room());
        let Some(picture) = &s.picture else { return Ok(()) };
        let r = Rect::new(room.x, room.y, s.w.value.max(1.0), s.h.value.max(1.0));
        // ponytail: a few soft edges for a shadow; a real blur would cost a frame on every step of the spring.
        for i in 1..=6 {
            let grow = f64::from(i) * 4.0;
            render::rounded(cr, &r.inset(-grow, -grow).offset(0.0, 8.0), 14.0 + grow);
            cr.set_source_rgba(0.0, 0.0, 0.0, 0.05);
            cr.fill()?;
        }
        render::rounded(cr, &r.inset(-2.5, -2.5), 14.5);
        cr.set_source_rgba(1.0, 1.0, 1.0, 1.0);
        cr.fill()?;
        cr.save()?;
        render::rounded(cr, &r, 12.0);
        cr.clip();
        let k = r.w / f64::from(picture.width());
        cr.translate(r.x, r.max_y() - f64::from(picture.height()) * k);
        cr.scale(k, k);
        cr.set_source_surface(picture, 0.0, 0.0)?;
        cr.paint()?;
        cr.restore()
    }
}

fn pod() -> gtk::Box {
    let b = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    b.add_css_class("capio-hud");
    b.add_css_class("capio-pod");
    b
}

/// Longer than there is room for: it gets narrower, and in the end only the newest part shows.
fn strip_size(picture: (f64, f64), room: &Rect) -> Size {
    let shape = picture.1 / picture.0.max(1.0);
    let w = room.w.min((room.h / shape).max(34.0));
    Size::new(w, (w * shape).min(room.h))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_page_gets_narrower_then_runs_off_at_the_top() {
        let room = Rect::new(0.0, 0.0, 150.0, 600.0);
        assert_eq!(strip_size((300.0, 200.0), &room), Size::new(150.0, 100.0));
        assert_eq!(strip_size((300.0, 2400.0), &room), Size::new(75.0, 600.0));
        assert_eq!(strip_size((300.0, 30_000.0), &room), Size::new(34.0, 600.0));
    }
}

//! Mirrors Capio/TrimModel.swift and the strip in TrimView.swift: the film strip and what it plays. The player, the
//! frames, the grips and the numbers; play, strip and length | delete | Save. In the strip after a recording and in the
//! Trim Video window.
use super::trimmer;
use super::zoom::{self, VideoZoom};
use crate::core::geometry::Rect;
use crate::core::history::naming;
use crate::core::trim::{self, Grab, TrimRange};
use crate::core::zoom_path::WHOLE;
use crate::ui::player::Player;
use crate::ui::{card, style};
use gtk::cairo::{Context, FillRule, Format, ImageSurface, LinearGradient};
use gtk::prelude::*;
use gtk::{gdk, gio, glib};
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

const HEIGHT: f64 = 42.0;
/// Width of a grip, and of the edge above and under the part that stays.
const GRIP: f64 = 12.0;
const EDGE: f64 = 3.0;
/// The grips and the playhead stick out of the strip: across and down.
const OUT: (f64, f64) = (10.0, 4.0);
/// The sound under the frames, in this many bars.
const BARS: usize = 107;

const CSS: &str = "
.capio-film .length { font-size: 17px; font-weight: 600; margin: 0 8px 0 10px; }
.capio-film button.capio-go .key { margin-left: 8px; }
";

/// What a button or a key asks for; the strip and the window each have their own answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wish {
    Save,
    /// Keep all of it.
    Whole,
    Delete,
}

struct State {
    path: PathBuf,
    duration: f64,
    range: TrimRange,
    playhead: f64,
    /// When the player said where it is; between two of those the playhead goes on by the clock.
    heard: Instant,
    playing: bool,
    saving: bool,
    aspect: f64,
    frames: Vec<Option<ImageSurface>>,
    wave: Vec<f32>,
    /// What the pointer holds, how far that is from it, and where it was pressed.
    grab: Option<(Grab, f64, f64)>,
}

pub struct Film {
    state: RefCell<State>,
    pub media: Player,
    /// The buttons and the strip, in their groups of glass.
    pub pods: gtk::Box,
    strip: gtk::DrawingArea,
    play: gtk::Button,
    sign: gtk::DrawingArea,
    length: gtk::Label,
    save: gtk::Label,
    /// The way to the clicks; None when there is none to choose.
    zoom: Option<Rc<VideoZoom>>,
    zoom_switch: RefCell<Option<(gtk::Button, gtk::Switch)>>,
    /// Bumped with every new row of frames, so an older one stops.
    frames_run: Cell<u32>,
    /// Goes back to the start grip at the end grip, instead of stopping there.
    pub loops: Cell<bool>,
    wish: Box<dyn Fn(Wish)>,
    changed: RefCell<Option<Box<dyn Fn()>>>,
}

impl Film {
    /// `width`: of the strip.
    pub fn new(path: &Path, duration: f64, width: f64, zoom: Option<Rc<VideoZoom>>, wish: impl Fn(Wish) + 'static) -> Rc<Film> {
        super::windows::load_css(CSS);
        let strip = gtk::DrawingArea::new();
        strip.set_size_request((width + 2.0 * OUT.0) as i32, (HEIGHT + 2.0 * OUT.1) as i32);
        strip.set_valign(gtk::Align::Center);
        let sign = gtk::DrawingArea::new();
        sign.set_size_request(20, 20);
        sign.set_halign(gtk::Align::Center);
        sign.set_valign(gtk::Align::Center);
        let length = gtk::Label::new(None);
        length.add_css_class("length");
        length.add_css_class("num");
        length.set_width_chars(4);
        let state = State {
            path: path.to_path_buf(),
            duration,
            range: TrimRange::whole(duration),
            playhead: 0.0,
            heard: Instant::now(),
            playing: false,
            saving: false,
            aspect: 16.0 / 9.0,
            frames: Vec::new(),
            wave: Vec::new(),
            grab: None,
        };
        let film = Rc::new(Film {
            state: RefCell::new(state),
            media: Player::open(path),
            pods: gtk::Box::new(gtk::Orientation::Horizontal, 8),
            strip,
            play: button(&sign, ""),
            sign,
            length,
            save: gtk::Label::new(Some("Save")),
            zoom,
            zoom_switch: RefCell::new(None),
            frames_run: Cell::new(0),
            loops: Cell::new(false),
            wish: Box::new(wish),
            changed: RefCell::new(None),
        });
        film.build();
        film.connect();
        film.refresh();
        film
    }

    fn build(self: &Rc<Self>) {
        self.pods.add_css_class("capio-film");
        let pod = |children: &[&gtk::Widget]| {
            let b = gtk::Box::new(gtk::Orientation::Horizontal, 0);
            b.add_css_class("capio-hud");
            b.add_css_class("capio-pod");
            children.iter().for_each(|c| b.append(*c));
            b
        };
        let trash = button(&card::glyph(card::TRASH, 20, 1.7), "Delete (Ctrl Backspace)");
        let words = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        let key = gtk::Label::new(Some("⏎"));
        key.add_css_class("key");
        words.set_halign(gtk::Align::Center);
        words.append(&self.save);
        words.append(&key);
        let save = gtk::Button::builder().child(&words).css_classes(["capio-go", "tall"]).focus_on_click(false).build();
        save.set_tooltip_text(Some("Keep what is between the grips (Return)"));
        self.pods.append(&pod(&[self.play.upcast_ref(), self.strip.upcast_ref(), self.length.upcast_ref()]));
        if let Some(zoom) = &self.zoom {
            let me = Rc::downgrade(self);
            let made = zoom::switch(zoom.is_on(), move || {
                if let Some(f) = me.upgrade() {
                    f.toggle_zoom();
                }
            });
            self.pods.append(&pod(&[made.0.upcast_ref()]));
            self.zoom_switch.replace(Some(made));
        }
        self.pods.append(&pod(&[trash.upcast_ref()]));
        self.pods.append(&save);
        for (b, wish) in [(&trash, Wish::Delete), (&save, Wish::Save)] {
            let me = Rc::downgrade(self);
            b.connect_clicked(move |_| {
                if let Some(f) = me.upgrade() {
                    f.ask(wish);
                }
            });
        }
    }

    fn connect(self: &Rc<Self>) {
        let me = Rc::downgrade(self);
        let with = move |f: fn(&Rc<Film>)| {
            let me = me.clone();
            move || {
                if let Some(film) = me.upgrade() {
                    f(&film);
                }
            }
        };
        let press = with(|f| f.press_play());
        self.play.connect_clicked(move |_| press());
        let heard = with(|f| f.heard());
        self.media.connect_timestamp_notify(move |_| heard());
        let ended = with(|f| f.heard());
        self.media.connect_ended_notify(move |_| ended());
        let me = Rc::downgrade(self);
        self.sign.set_draw_func(move |a, cr, _, _| {
            if let Some(f) = me.upgrade() {
                draw_sign(a, cr, f.state.borrow().playing);
            }
        });
        let me = Rc::downgrade(self);
        self.strip.set_draw_func(move |_, cr, w, _| {
            if let Some(f) = me.upgrade() {
                f.draw(cr, f64::from(w) - 2.0 * OUT.0);
            }
        });
        let me = Rc::downgrade(self);
        self.strip.add_tick_callback(move |strip, _| {
            let Some(f) = me.upgrade() else { return glib::ControlFlow::Break };
            if f.state.borrow().playing {
                strip.queue_draw();
                f.show_view();
            }
            glib::ControlFlow::Continue
        });
        self.connect_drag();
    }

    fn connect_drag(self: &Rc<Self>) {
        let drag = gtk::GestureDrag::new();
        let me = Rc::downgrade(self);
        drag.connect_drag_begin(move |_, x, _| {
            let Some(f) = me.upgrade().filter(|f| !f.is_saving()) else { return };
            f.pause();
            let x = x - OUT.0;
            {
                let mut s = f.state.borrow_mut();
                let (grab, offset) = trim::grab_at_x(x, s.range, f.width(), s.duration);
                s.grab = Some((grab, offset, x));
            }
            f.drag_to(x);
        });
        let me = Rc::downgrade(self);
        drag.connect_drag_update(move |_, dx, _| {
            let Some(f) = me.upgrade() else { return };
            let start = f.state.borrow().grab.map(|g| g.2);
            if let Some(start) = start {
                f.drag_to(start + dx);
            }
        });
        let me = Rc::downgrade(self);
        drag.connect_drag_end(move |_, _, _| {
            if let Some(f) = me.upgrade() {
                f.state.borrow_mut().grab = None;
            }
        });
        self.strip.add_controller(drag);
    }

    /// Runs after every change of the numbers.
    pub fn connect_changed(&self, f: impl Fn() + 'static) {
        self.changed.replace(Some(Box::new(f)));
    }

    /// The exact length and shape from the file, then `then`; the frames and the sound come in after that.
    pub fn load(self: &Rc<Self>, then: impl FnOnce(&Rc<Film>) + 'static) {
        let (path, me) = (self.path(), Rc::downgrade(self));
        glib::spawn_future_local(async move {
            let p = path.clone();
            let probe = gio::spawn_blocking(move || trimmer::probe(&p)).await.ok().flatten();
            let Some(film) = me.upgrade() else { return };
            {
                let mut s = film.state.borrow_mut();
                if let Some(p) = probe {
                    s.duration = p.duration;
                    s.range = TrimRange::whole(p.duration);
                    if p.width > 0 && p.height > 0 {
                        s.aspect = f64::from(p.width) / f64::from(p.height);
                    }
                }
            }
            film.refresh();
            film.show_frames();
            then(&film);
            drop(film);
            let wave = gio::spawn_blocking(move || trimmer::wave(&path, BARS)).await.unwrap_or_default();
            if let Some(film) = me.upgrade() {
                film.state.borrow_mut().wave = wave;
                film.strip.queue_draw();
            }
        });
    }

    fn show_frames(self: &Rc<Self>) {
        self.frames_run.set(self.frames_run.get() + 1);
        glib::spawn_future_local(load_frames(Rc::downgrade(self), self.frames_run.get()));
    }

    // ---- the zoom ----

    fn view(&self, t: f64) -> Rect {
        self.zoom.as_ref().map_or(WHOLE, |z| z.view(t))
    }

    fn show_view(&self) {
        let now = self.state.borrow().now();
        self.media.look_at(self.view(now));
    }

    /// At once in the picture and in the strip.
    fn toggle_zoom(self: &Rc<Self>) {
        let Some(zoom) = self.zoom.as_ref().filter(|_| !self.is_saving()) else { return };
        zoom.set_on(!zoom.is_on());
        if let Some((button, knob)) = &*self.zoom_switch.borrow() {
            zoom::show_switch(button, knob, zoom.is_on());
        }
        self.show_view();
        self.show_frames();
    }

    // ---- what it knows ----

    fn width(&self) -> f64 {
        f64::from(self.strip.width_request()) - 2.0 * OUT.0
    }

    pub fn path(&self) -> PathBuf {
        self.state.borrow().path.clone()
    }

    pub fn aspect(&self) -> f64 {
        self.state.borrow().aspect
    }

    pub fn duration(&self) -> f64 {
        self.state.borrow().duration
    }

    pub fn range(&self) -> TrimRange {
        self.state.borrow().range
    }

    /// The part to keep, None for all of it.
    pub fn kept(&self) -> Option<TrimRange> {
        let s = self.state.borrow();
        let r = trim::clamp(s.range, s.duration);
        (s.duration > 0.0 && !trim::is_whole(r, s.duration)).then_some(r)
    }

    pub fn is_saving(&self) -> bool {
        self.state.borrow().saving
    }

    fn ask(&self, wish: Wish) {
        if !self.is_saving() {
            (self.wish)(wish);
        }
    }

    /// Whether the key was for the strip.
    pub fn key(self: &Rc<Self>, key: gdk::Key, mods: gdk::ModifierType) -> bool {
        let ctrl = mods.contains(gdk::ModifierType::CONTROL_MASK);
        match key {
            gdk::Key::Return | gdk::Key::KP_Enter => self.ask(Wish::Save),
            gdk::Key::Escape => self.ask(Wish::Whole),
            gdk::Key::BackSpace if ctrl => self.ask(Wish::Delete),
            gdk::Key::space => self.press_play(),
            gdk::Key::Left => self.step(-0.1),
            gdk::Key::Right => self.step(0.1),
            gdk::Key::i | gdk::Key::I if !ctrl => self.cut_here(true),
            gdk::Key::o | gdk::Key::O if !ctrl => self.cut_here(false),
            gdk::Key::z | gdk::Key::Z if !ctrl && self.zoom.is_some() => self.toggle_zoom(),
            _ => return false,
        }
        true
    }

    // ---- playing and looking ----

    /// Plays from the start without a sound: right after a recording nobody asked for noise.
    pub fn preview(self: &Rc<Self>) {
        self.media.set_muted(true);
        self.toggle();
    }

    pub fn press_play(self: &Rc<Self>) {
        self.media.set_muted(false);
        self.toggle();
    }

    fn toggle(self: &Rc<Self>) {
        if self.state.borrow().playing {
            self.pause();
            return;
        }
        let (from, playhead) = {
            let s = self.state.borrow();
            if s.saving || s.duration <= 0.0 {
                return;
            }
            (trim::play_from(s.playhead, s.range), s.playhead)
        };
        if from != playhead || self.media.is_ended() {
            self.look(from);
        }
        {
            let mut s = self.state.borrow_mut();
            (s.playing, s.heard) = (true, Instant::now());
        }
        self.media.play();
        self.refresh();
    }

    fn pause(&self) {
        self.media.pause();
        self.state.borrow_mut().playing = false;
        self.refresh();
    }

    /// The player says where it is. It stops, or starts again, at the end grip: what plays is what Save keeps.
    fn heard(self: &Rc<Self>) {
        let (playing, r) = {
            let s = self.state.borrow();
            (s.playing, s.range)
        };
        if !playing || self.media.is_seeking() {
            return;
        }
        let t = self.media.timestamp() as f64 / 1e6;
        if t < r.end && !self.media.is_ended() {
            let mut s = self.state.borrow_mut();
            (s.playhead, s.heard) = (t, Instant::now());
            drop(s);
            self.refresh();
            return;
        }
        if !self.loops.get() {
            self.pause();
            self.look(r.end);
            return;
        }
        self.look(r.start);
        // A player that came to the end of the file has to be told again, once it is back at the start.
        let me = Rc::downgrade(self);
        glib::timeout_add_local_once(Duration::from_millis(60), move || {
            if let Some(f) = me.upgrade().filter(|f| f.state.borrow().playing) {
                f.media.play();
            }
        });
    }

    /// Shows the frame at `t`.
    fn look(&self, t: f64) {
        let time = {
            let mut s = self.state.borrow_mut();
            s.playhead = t.clamp(0.0, s.duration.max(0.0));
            s.heard = Instant::now();
            s.playhead
        };
        self.media.seek((time * 1e6) as i64);
        self.show_view();
        self.refresh();
    }

    fn step(&self, seconds: f64) {
        if self.is_saving() {
            return;
        }
        self.pause();
        let at = self.state.borrow().playhead;
        self.look(at + seconds);
    }

    /// The part that stays begins or ends where the playhead is.
    fn cut_here(&self, start: bool) {
        if self.is_saving() {
            return;
        }
        {
            let mut s = self.state.borrow_mut();
            let (r, t, d) = (s.range, s.now(), s.duration);
            s.range = if start { trim::move_start(r, t, d) } else { trim::move_end(r, t, d) };
        }
        self.refresh();
    }

    /// The pointer moved to `x` while holding a grip or the playhead. A grip shows the frame it is on.
    fn drag_to(&self, x: f64) {
        let width = self.width();
        let at = {
            let mut s = self.state.borrow_mut();
            let Some((grab, offset, _)) = s.grab else { return };
            let t = trim::time_at_x(x + offset, width, s.duration);
            match grab {
                Grab::Start => {
                    s.range = trim::move_start(s.range, t, s.duration);
                    s.range.start
                }
                Grab::End => {
                    s.range = trim::move_end(s.range, t, s.duration);
                    s.range.end
                }
                Grab::Playhead => t,
            }
        };
        self.look(at);
    }

    // ---- saving ----

    pub fn begin_saving(&self) {
        self.pause();
        self.state.borrow_mut().saving = true;
        self.refresh();
    }

    pub fn end_saving(&self) {
        self.state.borrow_mut().saving = false;
        self.refresh();
    }

    pub fn stop(&self) {
        self.pause();
        self.media.close();
        self.changed.replace(None);
    }

    fn refresh(&self) {
        {
            let s = self.state.borrow();
            let tip = if s.playing { "Pause (Space)" } else { "Play (Space)" };
            if self.play.tooltip_text().as_deref() != Some(tip) {
                name(&self.play, tip);
                self.sign.queue_draw();
            }
            self.length.set_text(&naming::duration(s.range.length()));
            self.save.set_text(if s.saving { "Saving" } else { "Save" });
            self.pods.set_sensitive(!s.saving);
        }
        self.strip.queue_draw();
        if let Some(f) = &*self.changed.borrow() {
            f();
        }
    }

    // ---- the strip ----

    /// The frames with the sound under them: darker outside the part that stays, a grip in the accent at each end of it,
    /// a white playhead.
    fn draw(&self, cr: &Context, w: f64) {
        let s = self.state.borrow();
        let (sx, ex) = (trim::x_of(s.range.start, w, s.duration), trim::x_of(s.range.end, w, s.duration));
        cr.translate(OUT.0, OUT.1);
        cr.save().ok();
        rounded(cr, 0.0, 0.0, w, HEIGHT, 12.0);
        cr.clip();
        cr.set_source_rgb(0.13, 0.13, 0.13);
        cr.paint().ok();
        draw_frames(cr, &s.frames, w);
        draw_wave(cr, &s.wave, w);
        cr.set_source_rgba(14.0 / 255.0, 20.0 / 255.0, 27.0 / 255.0, 0.74);
        cr.rectangle(0.0, 0.0, sx.max(0.0), HEIGHT);
        cr.rectangle(ex, 0.0, (w - ex).max(0.0), HEIGHT);
        cr.fill().ok();
        cr.restore().ok();

        let (x, fw, fh) = (sx - 9.0, ex - sx + 18.0, HEIGHT + 2.0 * EDGE);
        let c = style::accent().shades().base;
        cr.set_fill_rule(FillRule::EvenOdd);
        rounded(cr, x, -EDGE, fw, fh, 13.0);
        rounded(cr, x + GRIP, 0.0, (fw - 2.0 * GRIP).max(0.0), HEIGHT, 4.0);
        cr.set_source_rgb(c.r, c.g, c.b);
        cr.fill().ok();
        cr.set_fill_rule(FillRule::Winding);
        cr.set_source_rgb(1.0, 1.0, 1.0);
        for gx in [x + (GRIP - 3.0) / 2.0, x + fw - (GRIP + 3.0) / 2.0] {
            rounded(cr, gx, HEIGHT / 2.0 - 8.0, 3.0, 16.0, 1.5);
        }
        cr.fill().ok();

        let px = trim::x_of(s.now(), w, s.duration) - 1.5;
        for (grow, alpha) in [(2.0, 0.16), (1.0, 0.3)] {
            cr.set_source_rgba(0.0, 0.0, 0.0, alpha);
            rounded(cr, px - grow, -OUT.1, 3.0 + 2.0 * grow, HEIGHT + 2.0 * OUT.1, 1.5 + grow);
            cr.fill().ok();
        }
        cr.set_source_rgb(1.0, 1.0, 1.0);
        rounded(cr, px, -OUT.1, 3.0, HEIGHT + 2.0 * OUT.1, 1.5);
        cr.fill().ok();
    }
}

impl State {
    fn now(&self) -> f64 {
        if !self.playing {
            return self.playhead;
        }
        // The player speaks about ten times a second.
        (self.playhead + self.heard.elapsed().as_secs_f64().min(0.25)).min(self.range.end)
    }
}

fn button(child: &impl IsA<gtk::Widget>, tip: &str) -> gtk::Button {
    let b = gtk::Button::builder().child(child).css_classes(["capio-btn"]).focus_on_click(false).build();
    name(&b, tip);
    b
}

/// The tip, and for a screen reader the same words without the key.
fn name(b: &gtk::Button, tip: &str) {
    b.set_tooltip_text(Some(tip));
    b.update_property(&[gtk::accessible::Property::Label(tip.split(" (").next().unwrap_or(tip))]);
}

fn draw_sign(a: &gtk::DrawingArea, cr: &Context, playing: bool) {
    let c = a.color();
    cr.set_source_rgba(c.red().into(), c.green().into(), c.blue().into(), c.alpha().into());
    if playing {
        rounded(cr, 5.0, 4.0, 3.6, 12.0, 1.2);
        rounded(cr, 11.4, 4.0, 3.6, 12.0, 1.2);
    } else {
        cr.set_line_join(gtk::cairo::LineJoin::Round);
        cr.set_line_width(1.6);
        cr.move_to(6.6, 4.8);
        cr.line_to(15.4, 10.0);
        cr.line_to(6.6, 15.2);
        cr.close_path();
        cr.stroke_preserve().ok();
    }
    cr.fill().ok();
}

fn rounded(cr: &Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    crate::capture::icons::rounded(cr, x, y, w, h, r.min(w / 2.0).min(h / 2.0));
}

/// Each frame fills its cell, cut to fit.
fn draw_frames(cr: &Context, frames: &[Option<ImageSurface>], w: f64) {
    let cell = w / frames.len().max(1) as f64;
    for (i, img) in frames.iter().enumerate().filter_map(|(i, f)| Some((i, f.as_ref()?))) {
        let (iw, ih) = (f64::from(img.width()), f64::from(img.height()));
        let k = (cell / iw).max(HEIGHT / ih);
        cr.save().ok();
        cr.rectangle(i as f64 * cell, 0.0, cell, HEIGHT);
        cr.clip();
        cr.translate((i as f64 + 0.5) * cell - iw * k / 2.0, (HEIGHT - ih * k) / 2.0);
        cr.scale(k, k);
        cr.set_source_surface(img, 0.0, 0.0).ok();
        cr.paint().ok();
        cr.restore().ok();
    }
}

fn draw_wave(cr: &Context, wave: &[f32], w: f64) {
    if wave.is_empty() {
        return;
    }
    let shade = LinearGradient::new(0.0, HEIGHT - 22.0, 0.0, HEIGHT);
    shade.add_color_stop_rgba(0.0, 8.0 / 255.0, 20.0 / 255.0, 28.0 / 255.0, 0.0);
    shade.add_color_stop_rgba(1.0, 8.0 / 255.0, 20.0 / 255.0, 28.0 / 255.0, 0.72);
    cr.set_source(&shade).ok();
    cr.rectangle(0.0, HEIGHT - 22.0, w, 22.0);
    cr.fill().ok();
    let step = w / wave.len() as f64;
    for (i, v) in wave.iter().enumerate() {
        let h = 2.0 * (1.2 + 7.0 * f64::from(*v));
        rounded(cr, (i as f64 + 0.5) * step - 1.0, HEIGHT - 10.0 - h / 2.0, 2.0, h, 1.0);
    }
    cr.set_source_rgba(1.0, 1.0, 1.0, 0.92);
    cr.fill().ok();
}

/// One frame at a time, each in its place as soon as it is there.
async fn load_frames(film: std::rc::Weak<Film>, run: u32) {
    let Some(f) = film.upgrade() else { return };
    let (path, duration, aspect) = (f.path(), f.duration(), f.aspect());
    let count = trim::frame_count(f.width(), HEIGHT, aspect);
    // The old ones stay until the new ones are there.
    f.state.borrow_mut().frames.resize(count, None);
    let moments: Vec<(f64, Rect)> = (0..count).map(|i| (i as f64 + 0.5) / count as f64 * duration).map(|t| (t, f.view(t))).collect();
    drop(f);
    let h = (HEIGHT * 2.0) as u32;
    let w = ((f64::from(h) * aspect).round() as u32).max(2) & !1;
    let (send, recv) = async_channel::unbounded::<(usize, Vec<u8>)>();
    std::thread::spawn(move || {
        for (i, (t, view)) in moments.into_iter().enumerate() {
            if let Some(bytes) = trimmer::frame_at(&path, t, w, h, &view)
                && send.send_blocking((i, bytes)).is_err()
            {
                return;
            }
        }
    });
    while let Ok((i, bytes)) = recv.recv().await {
        let Some(f) = film.upgrade().filter(|f| f.frames_run.get() == run) else { return };
        let surface = ImageSurface::create_for_data(bytes, Format::Rgb24, w as i32, h as i32, (w * 4) as i32).ok();
        if let Some(slot) = f.state.borrow_mut().frames.get_mut(i) {
            *slot = surface;
        }
        f.strip.queue_draw();
    }
}

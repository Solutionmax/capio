//! Mirrors Capio/TrimWindow.swift and TrimView.swift: drag the yellow handles to what stays, Save cuts it without
//! encoding again. Preview, play row, filmstrip, the numbers and the buttons. OWNER: record agent (C).
use super::trimmer;
use super::windows;
use crate::core::history::{naming, CaptureKind, CaptureRecord};
use crate::core::trim::{self, Grab, TrimRange};
use crate::{library, ui};
use gtk::prelude::*;
use gtk::{gdk, gio, glib};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use uuid::Uuid;

const SIZE: (i32, i32) = (900, 580);
/// Thumbnails across a strip of this many points; more is not needed to find a spot.
const STRIP_WIDTH: f64 = 820.0;
const STRIP_HEIGHT: f64 = 58.0;
/// Room above and below the strip for the playhead.
const HEAD: f64 = 4.0;
/// Width of the yellow handle on either side, and of the top and bottom edge.
const HANDLE: f64 = 14.0;
const EDGE: f64 = 3.0;
const YELLOW: (f64, f64, f64) = (1.0, 0xC9 as f64 / 255.0, 0x3C as f64 / 255.0);

const CSS: &str = r#"
.capio-trim-preview { background: rgba(0,0,0,0.06); border-radius: 4px; border: 0.5px solid rgba(0,0,0,0.25); }
.capio-trim-play { background: white; color: #1C1D21; border-radius: 15px; min-width: 30px; min-height: 30px; padding: 0;
  border: 0.5px solid rgba(0,0,0,0.25); box-shadow: none; }
.capio-trim-clock { font-family: monospace; font-size: 13px; font-weight: 600; }
.capio-trim-times { font-family: monospace; font-size: 12.5px; font-weight: 600; }
.capio-trim-note { font-size: 12px; opacity: 0.6; }
button.capio-trim-save { background: #5B5CF0; color: white; }
"#;

thread_local! {
    /// The open Trim Video windows; this map keeps each one alive until it closes.
    static OPEN: RefCell<HashMap<Uuid, Rc<TrimWindow>>> = RefCell::new(HashMap::new());
}

/// Opens Trim Video for a screencast in the overview. Save tells "Screencast trimmed".
pub fn open(record: &CaptureRecord) {
    show(record, false);
}

/// Opens Trim Video for a recording that was just kept (the scissors): when the window closes, trimmed or whole,
/// the recording gets its saved notice or its link (`library::finish`), like any new recording.
pub fn open_new(record: &CaptureRecord) {
    show(record, true);
}

fn show(record: &CaptureRecord, fresh: bool) {
    if record.kind != CaptureKind::Screencast {
        return;
    }
    if let Some(t) = OPEN.with(|o| o.borrow().get(&record.id).cloned()) {
        t.ui.window.present();
        return;
    }
    let path = library::path(record);
    if !path.exists() {
        ui::toast::error("The video is not there", "It was moved or deleted in Files.");
        if fresh {
            library::finish(record);
        }
        return;
    }
    let trim = TrimWindow::build(record.clone(), path, fresh);
    trim.ui.window.present();
    OPEN.with(|o| o.borrow_mut().insert(record.id, trim));
}

/// What the window shows: the player, the filmstrip, the handles and the numbers.
struct Model {
    record: CaptureRecord,
    path: PathBuf,
    /// The size on disk before trimming.
    bytes: i64,
    duration: f64,
    range: TrimRange,
    playhead: f64,
    playing: bool,
    saving: bool,
    aspect: f64,
    frames: Vec<Option<gtk::cairo::ImageSurface>>,
    grab: Option<(Grab, f64, f64)>,
    /// Just recorded: closing the window gives the saved notice (or the link).
    fresh: bool,
}

struct Widgets {
    window: gtk::Window,
    media: gtk::MediaFile,
    frame: gtk::AspectFrame,
    play: gtk::Button,
    clock: gtk::Label,
    strip: gtk::DrawingArea,
    times: [gtk::Label; 3],
    spinner: gtk::Spinner,
    buttons: gtk::Box,
}

struct TrimWindow {
    model: RefCell<Model>,
    ui: Widgets,
}

impl TrimWindow {
    fn build(record: CaptureRecord, path: PathBuf, fresh: bool) -> Rc<TrimWindow> {
        windows::load_css(CSS);
        let bytes = std::fs::metadata(&path).map(|m| m.len() as i64).unwrap_or(record.bytes);
        let duration = record.duration.unwrap_or(0.0);
        let aspect = if record.pixel_width > 0 && record.pixel_height > 0 {
            f64::from(record.pixel_width) / f64::from(record.pixel_height)
        } else {
            16.0 / 9.0
        };
        let ui = widgets(&record, &path, aspect);
        let model = Model {
            record,
            path,
            bytes,
            duration,
            range: TrimRange::whole(duration),
            playhead: 0.0,
            playing: false,
            saving: false,
            aspect,
            frames: Vec::new(),
            grab: None,
            fresh,
        };
        let this = Rc::new(TrimWindow { model: RefCell::new(model), ui });
        this.connect();
        this.refresh();
        this.load();
        this
    }

    fn connect(self: &Rc<Self>) {
        let w = Rc::downgrade(self);
        let with = move |f: fn(&Rc<TrimWindow>)| {
            let w = w.clone();
            move || {
                if let Some(t) = w.upgrade() {
                    f(&t);
                }
            }
        };
        let toggle = with(|t| t.toggle_play());
        self.ui.play.connect_clicked(move |_| toggle());
        let click = gtk::GestureClick::new();
        let toggle = with(|t| t.toggle_play());
        click.connect_released(move |_, _, _, _| toggle());
        self.ui.frame.add_controller(click);
        let tick = with(|t| t.tick());
        self.ui.media.connect_timestamp_notify(move |_| tick());
        let ended = with(|t| t.tick());
        self.ui.media.connect_ended_notify(move |_| ended());
        self.connect_strip();
        self.connect_keys();
        let w = Rc::downgrade(self);
        self.ui.window.connect_close_request(move |_| {
            let Some(t) = w.upgrade() else { return glib::Propagation::Proceed };
            // No closing halfway through a save: the cut is about to replace the file.
            if t.model.borrow().saving {
                return glib::Propagation::Stop;
            }
            t.closed();
            glib::Propagation::Proceed
        });
    }

    fn connect_strip(self: &Rc<Self>) {
        let w = Rc::downgrade(self);
        self.ui.strip.set_draw_func(move |_, cr, width, height| {
            if let Some(t) = w.upgrade() {
                t.draw_strip(cr, f64::from(width), f64::from(height));
            }
        });
        let drag = gtk::GestureDrag::new();
        let w = Rc::downgrade(self);
        drag.connect_drag_begin(move |_, x, _| {
            let Some(t) = w.upgrade() else { return };
            let width = f64::from(t.ui.strip.width());
            if t.model.borrow().playing {
                t.pause();
            }
            let (grab, offset) = {
                let m = t.model.borrow();
                trim::grab_at_x(x, m.range, width, m.duration)
            };
            t.model.borrow_mut().grab = Some((grab, offset, x));
            t.drag_to(x);
        });
        let w = Rc::downgrade(self);
        drag.connect_drag_update(move |_, dx, _| {
            let Some(t) = w.upgrade() else { return };
            let start = t.model.borrow().grab.map(|g| g.2);
            if let Some(start) = start {
                t.drag_to(start + dx);
            }
        });
        let w = Rc::downgrade(self);
        drag.connect_drag_end(move |_, _, _| {
            if let Some(t) = w.upgrade() {
                t.model.borrow_mut().grab = None;
            }
        });
        self.ui.strip.add_controller(drag);
    }

    fn connect_keys(self: &Rc<Self>) {
        let keys = gtk::EventControllerKey::new();
        let w = Rc::downgrade(self);
        keys.connect_key_pressed(move |_, key, _, _| {
            let Some(t) = w.upgrade() else { return glib::Propagation::Proceed };
            match key {
                gdk::Key::Escape => t.keep_whole(),
                gdk::Key::Return | gdk::Key::KP_Enter => t.save(),
                gdk::Key::space => t.toggle_play(),
                _ => return glib::Propagation::Proceed,
            }
            glib::Propagation::Stop
        });
        self.ui.window.add_controller(keys);
        let footer: Vec<gtk::Button> = buttons_of(&self.ui.buttons);
        if let [keep, save] = footer.as_slice() {
            let w = Rc::downgrade(self);
            keep.connect_clicked(move |_| {
                if let Some(t) = w.upgrade() {
                    t.keep_whole();
                }
            });
            let w = Rc::downgrade(self);
            save.connect_clicked(move |_| {
                if let Some(t) = w.upgrade() {
                    t.save();
                }
            });
        }
    }

    /// The exact length and picture shape from the file, then the filmstrip, off the main thread.
    fn load(self: &Rc<Self>) {
        let path = self.model.borrow().path.clone();
        let w = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let p = path.clone();
            let probe = gio::spawn_blocking(move || trimmer::probe(&p)).await.ok().flatten();
            let Some(t) = w.upgrade() else { return };
            if let Some(probe) = probe {
                let mut m = t.model.borrow_mut();
                m.duration = probe.duration;
                m.range = TrimRange::whole(probe.duration);
                if probe.width > 0 && probe.height > 0 {
                    m.aspect = f64::from(probe.width) / f64::from(probe.height);
                }
            }
            let (duration, aspect) = {
                let m = t.model.borrow();
                (m.duration, m.aspect)
            };
            t.ui.frame.set_ratio(aspect as f32);
            t.refresh();
            drop(t);
            load_frames(w, path, duration, aspect).await;
        });
    }

    // ---- playing and looking ----

    fn toggle_play(&self) {
        if self.model.borrow().playing {
            self.pause();
            return;
        }
        let (from, playhead) = {
            let m = self.model.borrow();
            if m.saving || m.duration <= 0.0 {
                return;
            }
            (trim::play_from(m.playhead, m.range), m.playhead)
        };
        if from != playhead {
            self.look(from);
        }
        self.model.borrow_mut().playing = true;
        self.ui.media.play();
        self.refresh();
    }

    fn pause(&self) {
        self.ui.media.pause();
        self.model.borrow_mut().playing = false;
        self.refresh();
    }

    /// Playback stops at the end handle, so what plays is what Save keeps.
    fn tick(&self) {
        let t = self.ui.media.timestamp() as f64 / 1e6;
        let (playing, end) = {
            let m = self.model.borrow();
            (m.playing, m.range.end)
        };
        if !playing {
            return;
        }
        self.model.borrow_mut().playhead = t;
        if t >= end || !self.ui.media.is_playing() || self.ui.media.is_ended() {
            self.pause();
            if t >= end {
                self.look(end);
            }
        }
        self.refresh();
    }

    /// Shows the frame at `t`, paused.
    fn look(&self, t: f64) {
        let time = {
            let mut m = self.model.borrow_mut();
            let time = t.clamp(0.0, m.duration.max(0.0));
            m.playhead = time;
            time
        };
        self.ui.media.seek((time * 1e6) as i64);
        self.refresh();
    }

    /// The pointer moved to `x` while holding a handle or the playhead.
    fn drag_to(&self, x: f64) {
        let width = f64::from(self.ui.strip.width());
        let (grab, look_at) = {
            let mut m = self.model.borrow_mut();
            let Some((grab, offset, _)) = m.grab else { return };
            let t = trim::time_at_x(x + offset, width, m.duration);
            match grab {
                Grab::Start => {
                    m.range = trim::move_start(m.range, t, m.duration);
                    (grab, m.range.start)
                }
                Grab::End => {
                    m.range = trim::move_end(m.range, t, m.duration);
                    (grab, m.range.end)
                }
                Grab::Playhead => (grab, t),
            }
        };
        let _ = grab;
        self.look(look_at);
    }

    // ---- the numbers ----

    fn refresh(&self) {
        let m = self.model.borrow();
        let icon = if m.playing { "media-playback-pause-symbolic" } else { "media-playback-start-symbolic" };
        self.ui.play.set_icon_name(icon);
        self.ui.play.set_tooltip_text(Some(if m.playing { "Pause (Space)" } else { "Play (Space)" }));
        self.ui.clock.set_markup(&format!(
            "{}<span fgalpha=\"55%\"> of {}</span>",
            naming::duration(m.playhead),
            naming::duration(m.duration)
        ));
        let (length, size, was) = trim::length_parts(m.range, m.bytes, m.duration);
        let dim = |s: &str| format!("<span fgalpha=\"72%\">{}</span>", glib::markup_escape_text(s));
        let [start, middle, end] = &self.ui.times;
        start.set_markup(&format!("{}{}", dim("Start "), naming::duration(m.range.start)));
        middle.set_markup(&format!("{}{}{}{}{}", dim("Length "), length, dim(" · "), size, dim(&format!(" (was {was})"))));
        end.set_markup(&format!("{}{}", dim("End "), naming::duration(m.range.end)));
        self.ui.spinner.set_visible(m.saving);
        self.ui.spinner.set_spinning(m.saving);
        self.ui.buttons.set_sensitive(!m.saving);
        drop(m);
        self.ui.strip.queue_draw();
    }

    /// The strip of frames: grey outside the part that stays, yellow handles at its ends, a white playhead.
    fn draw_strip(&self, cr: &gtk::cairo::Context, w: f64, full_h: f64) {
        let m = self.model.borrow();
        let h = full_h - 2.0 * HEAD;
        let sx = trim::x_of(m.range.start, w, m.duration);
        let ex = trim::x_of(m.range.end, w, m.duration);
        cr.save().ok();
        cr.translate(0.0, HEAD);
        rounded(cr, 0.0, 0.0, w, h, 7.0);
        cr.clip();
        cr.set_source_rgb(0xC9 as f64 / 255.0, 0xCE as f64 / 255.0, 0xD8 as f64 / 255.0);
        cr.paint().ok();
        draw_thumbnails(cr, &m.frames, w, h);
        cr.set_source_rgba(30.0 / 255.0, 30.0 / 255.0, 36.0 / 255.0, 0.55);
        cr.rectangle(0.0, 0.0, sx.max(0.0), h);
        cr.rectangle(ex, 0.0, (w - ex).max(0.0), h);
        cr.fill().ok();
        cr.reset_clip();
        // A very short part still gets room for both handles.
        let fw = (ex - sx).max(2.0 * HANDLE);
        let fx = ((sx + ex) / 2.0 - fw / 2.0).clamp(0.0, (w - fw).max(0.0));
        cr.set_fill_rule(gtk::cairo::FillRule::EvenOdd);
        rounded(cr, fx, 0.0, fw, h, 7.0);
        cr.rectangle(fx + HANDLE, EDGE, (fw - 2.0 * HANDLE).max(0.0), (h - 2.0 * EDGE).max(0.0));
        cr.set_source_rgb(YELLOW.0, YELLOW.1, YELLOW.2);
        cr.fill().ok();
        cr.set_fill_rule(gtk::cairo::FillRule::Winding);
        cr.set_source_rgb(0x6B as f64 / 255.0, 0x4E as f64 / 255.0, 0.0);
        for gx in [fx + (HANDLE - 3.0) / 2.0, fx + fw - HANDLE + (HANDLE - 3.0) / 2.0] {
            rounded(cr, gx, h / 2.0 - 8.0, 3.0, 16.0, 1.5);
            cr.fill().ok();
        }
        let px = trim::x_of(m.playhead, w, m.duration) - 1.5;
        cr.set_source_rgba(0.0, 0.0, 0.0, 0.45);
        rounded(cr, px - 0.5, -HEAD - 0.5, 4.0, h + 2.0 * HEAD + 1.0, 2.0);
        cr.fill().ok();
        cr.set_source_rgb(1.0, 1.0, 1.0);
        rounded(cr, px, -HEAD, 3.0, h + 2.0 * HEAD, 1.5);
        cr.fill().ok();
        cr.restore().ok();
    }

    // ---- keep and save ----

    fn keep_whole(&self) {
        if self.model.borrow().saving {
            return;
        }
        self.ui.window.close();
    }

    /// Save: the cut replaces the file, the history gets the new size and length.
    fn save(self: &Rc<Self>) {
        let (record, path, range, duration) = {
            let m = self.model.borrow();
            if m.saving {
                return;
            }
            (m.record.clone(), m.path.clone(), trim::clamp(m.range, m.duration), m.duration)
        };
        if duration <= 0.0 || trim::is_whole(range, duration) {
            self.keep_whole();
            return;
        }
        if !path.exists() {
            ui::toast::error("The video is not there", "It was moved or deleted while this window was open.");
            return;
        }
        if !library::begin_trim(record.id) {
            ui::toast::error("Still making the link", "Trim the video once the link is ready.");
            return;
        }
        self.pause();
        self.model.borrow_mut().saving = true;
        // Lets go of the file while the cut replaces it.
        self.ui.media.clear();
        self.refresh();
        let this = self.clone();
        glib::spawn_future_local(async move {
            let p = path.clone();
            let result = gio::spawn_blocking(move || trimmer::trim(&p, range))
                .await
                .unwrap_or_else(|_| Err("This video cannot be trimmed.".into()));
            library::end_trim(record.id);
            match result {
                Ok(done) => {
                    let updated = library::apply_trim(&record, done.bytes, done.duration);
                    let fresh = {
                        let mut m = this.model.borrow_mut();
                        m.saving = false;
                        m.fresh
                    };
                    // A new recording gets its saved notice when the window closes; an older one hears it was trimmed.
                    if let (Some(r), false) = (&updated, fresh) {
                        library::show_trimmed(r);
                    }
                    this.ui.window.close();
                }
                Err(e) => {
                    eprintln!("capio: trim failed: {e}");
                    this.model.borrow_mut().saving = false;
                    this.ui.media.set_filename(Some(&path));
                    let playhead = this.model.borrow().playhead;
                    this.look(playhead);
                    ui::toast::error("Could not trim the video", &format!("{e} The whole video is still there."));
                }
            }
        });
    }

    fn closed(&self) {
        self.ui.media.pause();
        self.ui.media.clear();
        let (id, fresh) = {
            let m = self.model.borrow();
            (m.record.id, m.fresh)
        };
        OPEN.with(|o| o.borrow_mut().remove(&id));
        // The latest record: with the new size and length after a Save. Gone when it was deleted meanwhile.
        if let Some(record) = fresh.then(|| library::record(id)).flatten() {
            library::finish(&record);
        }
    }
}

fn buttons_of(row: &gtk::Box) -> Vec<gtk::Button> {
    let mut out = Vec::new();
    let mut child = row.first_child();
    while let Some(c) = child {
        if let Ok(b) = c.clone().downcast::<gtk::Button>() {
            out.push(b);
        }
        child = c.next_sibling();
    }
    out
}

fn widgets(record: &CaptureRecord, path: &std::path::Path, aspect: f64) -> Widgets {
    let window = gtk::Window::new();
    if let Some(app) = gio::Application::default().and_then(|a| a.downcast::<gtk::Application>().ok()) {
        window.set_application(Some(&app));
    }
    window.set_title(Some(&format!("Trim Video · {}", naming::title(record))));
    window.set_default_size(SIZE.0, SIZE.1);
    window.set_size_request(640, 440);
    let media = gtk::MediaFile::for_filename(path);
    let picture = gtk::Picture::for_paintable(&media);
    picture.set_content_fit(gtk::ContentFit::Contain);
    let frame = gtk::AspectFrame::new(0.5, 0.5, aspect as f32, false);
    frame.set_child(Some(&picture));
    frame.add_css_class("capio-trim-preview");
    frame.set_overflow(gtk::Overflow::Hidden);
    frame.set_vexpand(true);
    frame.set_margin_top(24);
    let play = gtk::Button::from_icon_name("media-playback-start-symbolic");
    play.add_css_class("capio-trim-play");
    play.set_valign(gtk::Align::Center);
    let clock = gtk::Label::new(None);
    clock.add_css_class("capio-trim-clock");
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    row.set_margin_top(18);
    row.append(&play);
    row.append(&clock);
    let strip = gtk::DrawingArea::new();
    strip.set_content_height((STRIP_HEIGHT + 2.0 * HEAD) as i32);
    strip.set_hexpand(true);
    strip.set_margin_top(12 - HEAD as i32);
    let times: [gtk::Label; 3] = [0.0f32, 0.5, 1.0].map(|x| {
        let l = gtk::Label::new(None);
        l.add_css_class("capio-trim-times");
        l.set_xalign(x);
        l.set_hexpand(x != 0.5);
        l
    });
    let numbers = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    numbers.set_margin_top(9 - HEAD as i32);
    for l in &times {
        numbers.append(l);
    }
    let (footer, spinner, buttons) = footer(record);
    let column = gtk::Box::new(gtk::Orientation::Vertical, 0);
    column.set_margin_start(40);
    column.set_margin_end(40);
    for w in [frame.upcast_ref::<gtk::Widget>(), row.upcast_ref(), strip.upcast_ref(), numbers.upcast_ref(), footer.upcast_ref()] {
        column.append(w);
    }
    window.set_child(Some(&column));
    Widgets { window, media, frame, play, clock, strip, times, spinner, buttons }
}

fn footer(record: &CaptureRecord) -> (gtk::Box, gtk::Spinner, gtk::Box) {
    let footer = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    footer.set_margin_top(12);
    footer.set_margin_bottom(14);
    if record.link.is_some() {
        let icon = gtk::Image::from_icon_name("insert-link-symbolic");
        let note = gtk::Label::new(Some("This video has a link. The link keeps the old video; create a new link after saving."));
        note.set_wrap(true);
        note.set_lines(2);
        note.set_xalign(0.0);
        for w in [icon.upcast_ref::<gtk::Widget>(), note.upcast_ref()] {
            w.add_css_class("capio-trim-note");
            footer.append(w);
        }
    }
    let spacer = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    spacer.set_hexpand(true);
    footer.append(&spacer);
    let spinner = gtk::Spinner::new();
    spinner.set_visible(false);
    footer.append(&spinner);
    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    let keep = gtk::Button::with_label("Keep Whole Video");
    keep.set_tooltip_text(Some("Keep everything (Esc)"));
    let save = gtk::Button::with_label("Save");
    save.add_css_class("suggested-action");
    save.add_css_class("capio-trim-save");
    save.set_tooltip_text(Some("Save the trimmed video (Return)"));
    buttons.append(&keep);
    buttons.append(&save);
    footer.append(&buttons);
    (footer, spinner, buttons)
}

fn rounded(cr: &gtk::cairo::Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    use std::f64::consts::PI;
    let r = r.min(w / 2.0).min(h / 2.0);
    cr.new_sub_path();
    cr.arc(x + w - r, y + r, r, -PI / 2.0, 0.0);
    cr.arc(x + w - r, y + h - r, r, 0.0, PI / 2.0);
    cr.arc(x + r, y + h - r, r, PI / 2.0, PI);
    cr.arc(x + r, y + r, r, PI, 1.5 * PI);
    cr.close_path();
}

/// Each thumbnail fills its cell (cut to fit), with a thin line between them.
fn draw_thumbnails(cr: &gtk::cairo::Context, frames: &[Option<gtk::cairo::ImageSurface>], w: f64, h: f64) {
    let n = frames.len().max(1) as f64;
    let cell = w / n;
    for (i, frame) in frames.iter().enumerate() {
        let x = i as f64 * cell;
        if let Some(img) = frame {
            let (iw, ih) = (f64::from(img.width()), f64::from(img.height()));
            let scale = (cell / iw).max(h / ih);
            cr.save().ok();
            cr.rectangle(x, 0.0, cell, h);
            cr.clip();
            cr.translate(x + (cell - iw * scale) / 2.0, (h - ih * scale) / 2.0);
            cr.scale(scale, scale);
            cr.set_source_surface(img, 0.0, 0.0).ok();
            cr.paint().ok();
            cr.restore().ok();
        }
        cr.set_source_rgba(0.0, 0.0, 0.0, 0.12);
        cr.rectangle(x + cell - 1.0, 0.0, 1.0, h);
        cr.fill().ok();
    }
}

/// The filmstrip, one thumbnail at a time, each in its place as soon as it is there.
async fn load_frames(window: std::rc::Weak<TrimWindow>, path: PathBuf, duration: f64, aspect: f64) {
    let count = trim::frame_count(STRIP_WIDTH, STRIP_HEIGHT, aspect);
    if let Some(t) = window.upgrade() {
        t.model.borrow_mut().frames = vec![None; count];
    }
    let h = (STRIP_HEIGHT * 2.0) as u32;
    let w = (((STRIP_HEIGHT * 2.0 * aspect).round() as u32).max(2)) & !1;
    let (send, recv) = async_channel::unbounded::<(usize, Vec<u8>)>();
    std::thread::spawn(move || {
        for i in 0..count {
            let t = (i as f64 + 0.5) / count as f64 * duration;
            if let Some(bytes) = trimmer::frame_at(&path, t, w, h) {
                if send.send_blocking((i, bytes)).is_err() {
                    return;
                }
            }
        }
    });
    while let Ok((i, bytes)) = recv.recv().await {
        let Some(t) = window.upgrade() else { return };
        let surface = gtk::cairo::ImageSurface::create_for_data(bytes, gtk::cairo::Format::Rgb24, w as i32, h as i32, (w * 4) as i32).ok();
        if let Some(slot) = t.model.borrow_mut().frames.get_mut(i) {
            *slot = surface;
        }
        t.ui.strip.queue_draw();
    }
}

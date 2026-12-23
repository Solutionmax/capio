//! Mirrors Capio/TrimWindow.swift and TrimView.swift, the Trim Video window: a large picture, the strip under it and the
//! numbers. Save cuts the video without encoding it again.
use super::film::{Film, Wish};
use super::trimmer;
use super::windows;
use crate::core::history::{naming, CaptureKind, CaptureRecord};
use crate::core::trim;
use crate::{library, ui};
use gtk::prelude::*;
use gtk::{gio, glib};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::{Rc, Weak};
use uuid::Uuid;

const SIZE: (i32, i32) = (960, 680);
const STRIP: f64 = 520.0;

const CSS: &str = "
window.capio-trimmer { color: @pane_ink; background: linear-gradient(@pane_top, @pane_low); font-family: Inter, \"Adwaita Sans\", Cantarell, Ubuntu, sans-serif; }
.capio-trimmer .preview { background: rgba(0,0,0,0.06); border-radius: 14px; box-shadow: 0 0 0 1px rgba(0,0,0,0.2), 0 10px 26px rgba(0,0,0,0.24); }
.capio-trimmer .numbers { font-size: 12.5px; font-weight: 500; }
.capio-trimmer .note { font-size: 12px; color: @pane_mute; }
";

thread_local! {
    /// The open windows; this map keeps each one alive until it closes.
    static OPEN: RefCell<HashMap<Uuid, Rc<TrimWindow>>> = RefCell::new(HashMap::new());
}

struct TrimWindow {
    window: gtk::Window,
    film: Rc<Film>,
    record: CaptureRecord,
    /// The size on disk before trimming.
    bytes: i64,
    numbers: gtk::Label,
}

/// Opens Trim Video for a screencast of the overview or the card.
pub fn open(record: &CaptureRecord) {
    if record.kind != CaptureKind::Screencast {
        return;
    }
    if let Some(t) = OPEN.with(|o| o.borrow().get(&record.id).cloned()) {
        t.window.present();
        return;
    }
    let path = library::path(record);
    if !path.exists() {
        ui::toast::error("The video is not there", "It was moved or deleted in Files.");
        return;
    }
    windows::load_css(CSS);
    let trim = Rc::new_cyclic(|me: &Weak<TrimWindow>| {
        let window = gtk::Window::new();
        if let Some(app) = gio::Application::default().and_downcast::<gtk::Application>() {
            window.set_application(Some(&app));
        }
        window.set_title(Some(&format!("Trim Video · {}", naming::title(record))));
        window.set_default_size(SIZE.0, SIZE.1);
        window.add_css_class("capio-trimmer");
        let wishes = me.clone();
        let film = Film::new(&path, record.duration.unwrap_or(0.0), STRIP, None, move |wish| {
            let Some(t) = wishes.upgrade() else { return };
            match wish {
                Wish::Save => t.save(),
                Wish::Whole => t.window.close(),
                Wish::Delete => {
                    t.window.close();
                    library::delete(&t.record);
                }
            }
        });
        let bytes = std::fs::metadata(&path).map(|m| m.len() as i64).unwrap_or(record.bytes);
        TrimWindow { window, film, record: record.clone(), bytes, numbers: gtk::Label::new(None) }
    });
    trim.build();
    trim.window.present();
    OPEN.with(|o| o.borrow_mut().insert(record.id, trim));
}

impl TrimWindow {
    fn build(self: &Rc<Self>) {
        let picture = gtk::Picture::for_paintable(&self.film.media);
        picture.set_content_fit(gtk::ContentFit::Contain);
        let r = &self.record;
        let aspect = if r.pixel_width > 0 && r.pixel_height > 0 { f64::from(r.pixel_width) / f64::from(r.pixel_height) } else { 16.0 / 9.0 };
        let frame = gtk::AspectFrame::new(0.5, 0.5, aspect as f32, false);
        let preview = gtk::Box::new(gtk::Orientation::Vertical, 0);
        preview.add_css_class("preview");
        preview.set_overflow(gtk::Overflow::Hidden);
        picture.set_vexpand(true);
        preview.append(&picture);
        frame.set_child(Some(&preview));
        frame.set_vexpand(true);
        frame.set_margin_top(22);
        let click = gtk::GestureClick::new();
        let film = Rc::downgrade(&self.film);
        click.connect_released(move |_, _, _, _| {
            if let Some(f) = film.upgrade() {
                f.press_play();
            }
        });
        frame.add_controller(click);

        self.film.pods.set_halign(gtk::Align::Center);
        self.film.pods.set_margin_top(20);
        self.numbers.add_css_class("numbers");
        self.numbers.add_css_class("num");
        self.numbers.set_margin_top(14);
        let says = if r.link.is_some() { "This video has a link. The link keeps the old video; make a new one after saving." } else { " " };
        let note = gtk::Label::new(Some(says));
        note.add_css_class("note");
        note.set_margin_top(6);
        note.set_margin_bottom(16);
        let column = gtk::Box::new(gtk::Orientation::Vertical, 0);
        column.set_margin_start(32);
        column.set_margin_end(32);
        for w in [frame.upcast_ref::<gtk::Widget>(), self.film.pods.upcast_ref(), self.numbers.upcast_ref(), note.upcast_ref()] {
            column.append(w);
        }
        self.window.set_child(Some(&column));

        let me = Rc::downgrade(self);
        self.film.connect_changed(move || {
            if let Some(t) = me.upgrade() {
                t.tell();
            }
        });
        self.film.load(move |f| frame.set_ratio(f.aspect() as f32));
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let film = Rc::downgrade(&self.film);
        keys.connect_key_pressed(move |_, key, _, mods| film.upgrade().is_some_and(|f| f.key(key, mods)).into());
        self.window.add_controller(keys);
        let me = Rc::downgrade(self);
        self.window.connect_close_request(move |_| {
            let Some(t) = me.upgrade() else { return glib::Propagation::Proceed };
            // No closing halfway through a save: the cut is about to replace the file.
            if t.film.is_saving() {
                return glib::Propagation::Stop;
            }
            t.film.stop();
            OPEN.with(|o| o.borrow_mut().remove(&t.record.id));
            glib::Propagation::Proceed
        });
    }

    fn tell(&self) {
        let (r, d) = (self.film.range(), self.film.duration());
        let (length, size, was) = trim::length_parts(r, self.bytes, d);
        let dim = |s: &str| format!("<span fgalpha=\"62%\">{}</span>", glib::markup_escape_text(s));
        let (from, to, all) = (naming::duration(r.start), naming::duration(r.end), naming::duration(d));
        let words = [dim("From "), from, dim(" to "), to, dim("      Length "), length, dim(&format!(" of {all}")), dim("      About "), size, dim(&format!(", was {was}"))];
        self.numbers.set_markup(&words.concat());
    }

    /// The cut replaces the file, the history gets the new size and length.
    fn save(self: &Rc<Self>) {
        let Some(range) = self.film.kept() else {
            self.window.close();
            return;
        };
        let (record, path) = (self.record.clone(), self.film.path());
        if !path.exists() {
            ui::toast::error("The video is not there", "It was moved or deleted while this window was open.");
            return;
        }
        if !library::begin_trim(record.id) {
            ui::toast::error("Still making the link", "Trim the video once the link is ready.");
            return;
        }
        self.film.begin_saving();
        let this = self.clone();
        glib::spawn_future_local(async move {
            let result = trimmer::trim_later(path, range).await;
            library::end_trim(record.id);
            this.film.end_saving();
            match result {
                Ok(done) => {
                    if let Some(r) = library::apply_trim(&record, done.bytes, done.duration) {
                        library::show_trimmed(&r);
                    }
                    this.window.close();
                }
                Err(e) => {
                    eprintln!("capio: trim failed: {e}");
                    ui::toast::error("Could not trim the video", &format!("{e} The whole video is still there."));
                }
            }
        });
    }
}

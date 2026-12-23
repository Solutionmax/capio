//! Mirrors Capio/TextCard.swift: the white card with copied text, at the top right where the card with a picture comes too. On
//! the clipboard at once, never in the history. It only has the keyboard while you change the words. `text_card_view` makes
//! what you see.
use super::text_card_view::{LINE, View};
use super::toast::{self, Phase};
use super::{clipboard, desktop};
use crate::capture::export;
use crate::capture::text_flight::{self, Piece};
use crate::core::geometry::{Rect, SelectionMath};
use crate::core::grabbed::GrabbedText;
use crate::core::read_text;
use crate::{clips, prefs};
use gtk::prelude::*;
use gtk::{gdk, glib};
use image::RgbaImage;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

const STAYS: f64 = 9.0;

/// Where the words were: the frozen picture with its pixels to a point, the area in it, and that same area on the desktop.
pub struct Taken<'a> {
    pub picture: &'a RgbaImage,
    pub scale: f64,
    pub area: Rect,
    pub place: Rect,
}

struct TextCard {
    grabbed: GrabbedText,
    view: View,
    /// The words with their lines, also while they are shown as one.
    full: RefCell<String>,
    /// What was copied last.
    copied: RefCell<String>,
    keeps_lines: Cell<bool>,
    is_typing: Cell<bool>,
}

pub fn show(grabbed: GrabbedText, taken: &Taken) {
    let keeps_lines = prefs::get().keep_lines;
    let full = grabbed.text();
    let text = if keeps_lines || grabbed.lines.is_empty() { full.clone() } else { read_text::one_line(&full) };
    clipboard::copy_text(&text);
    let picture = grabbed.code.as_ref().and_then(|c| export::crop(taken.picture, &SelectionMath::pixel_rect(&c.frame.inset(-3.0, -3.0), taken.scale)));
    let card = Rc::new(TextCard {
        view: View::new(&grabbed, &text, picture.as_ref(), keeps_lines),
        grabbed,
        full: RefCell::new(full),
        copied: RefCell::new(text.clone()),
        keeps_lines: Cell::new(keeps_lines),
        is_typing: Cell::new(false),
    });
    card.connect();
    let says = format!("Copied, {}", card.grabbed.count(&text));
    // The window of the card is what keeps it.
    let me = card.clone();
    let gone = move || {
        text_flight::cancel();
        if me.stop_typing() {
            me.put(me.view.text());
        }
    };
    let Some(place) = toast::show_own(&card.view.widget, STAYS, gone) else {
        let start: String = text.chars().take(120).collect();
        toast::tell(Phase::Grabbed(says, start, card.grabbed.link().map(String::from)));
        return;
    };
    card.watch_window();
    card.view.widget.announce(&says, gtk::AccessibleAnnouncementPriority::Medium);
    let view = card.view.clone();
    let pieces = card.pieces(taken, &place);
    text_flight::launch(pieces, taken.place, move |share| view.arrived(share));
}

impl TextCard {
    /// The lines and the code cut out of the picture, and where each goes on the card at `card`.
    fn pieces(&self, taken: &Taken, card: &Rect) -> Vec<Piece> {
        let (text, code) = (self.view.words_place(card), self.view.code_place(card));
        let count = self.grabbed.lines.len().min(text_flight::MOST);
        let rows = (text.h / LINE) as usize;
        let cut = |r: Rect, to: Rect, is_code: bool| {
            let image = export::crop(taken.picture, &SelectionMath::pixel_rect(&r, taken.scale))?;
            Some(Piece { image, from: r.offset(taken.place.x - taken.area.x, taken.place.y - taken.area.y), to, is_code })
        };
        let line = |(i, l): (usize, &read_text::TextLine)| {
            let r = l.frame().inset(-2.0, -1.0);
            let row = text_flight::row_of(i, count, rows, !self.keeps_lines.get());
            cut(r, text_flight::line_place((r.w, r.h), &text, row, LINE), false)
        };
        let lines = self.grabbed.lines.iter().take(count).enumerate().filter_map(line);
        lines.chain(self.grabbed.code.as_ref().and_then(|c| cut(c.frame, code, true))).collect()
    }

    fn connect(self: &Rc<Self>) {
        if let Some(b) = &self.view.open {
            b.connect_clicked(self.on(TextCard::open));
        }
        self.view.trash.connect_clicked(self.on(TextCard::delete));
        if let Some((lines, one)) = &self.view.shape {
            lines.connect_clicked(self.on(|c| c.keep(true)));
            one.connect_clicked(self.on(|c| c.keep(false)));
        }
        let press = gtk::GestureClick::new();
        press.set_propagation_phase(gtk::PropagationPhase::Capture);
        let begin = self.on(TextCard::begin_typing);
        press.connect_pressed(move |_, _, _, _| begin(&()));
        self.view.words.add_controller(press);
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let me = Rc::downgrade(self);
        keys.connect_key_pressed(move |_, key, _, state| {
            let is_done = key == gdk::Key::Escape
                || (matches!(key, gdk::Key::Return | gdk::Key::KP_Enter) && state.contains(gdk::ModifierType::CONTROL_MASK));
            let Some(c) = me.upgrade().filter(|c| c.is_typing.get() && is_done) else { return glib::Propagation::Proceed };
            c.end_typing();
            toast::give_back_keyboard(&c.view.widget);
            glib::Propagation::Stop
        });
        self.view.words.add_controller(keys);
        self.view.words.buffer().connect_changed(self.on(|c| {
            if c.is_typing.get() {
                c.full.replace(c.view.text());
                c.fit();
            }
        }));
    }

    /// What a signal of something on the card does. It does not keep the card: that goes with its window.
    fn on<T>(self: &Rc<Self>, run: fn(&TextCard)) -> impl Fn(&T) + 'static + use<T> {
        let me = Rc::downgrade(self);
        move |_| {
            if let Some(c) = me.upgrade() {
                run(&c);
            }
        }
    }

    /// A click in another window ends the typing too.
    fn watch_window(self: &Rc<Self>) {
        let Some(window) = self.view.widget.root().and_downcast::<gtk::Window>() else { return };
        let me = Rc::downgrade(self);
        window.connect_is_active_notify(move |w| {
            if let Some(c) = me.upgrade().filter(|_| !w.is_active()) {
                c.end_typing();
            }
        });
    }

    fn fit(&self) {
        self.view.fit(&self.grabbed);
        toast::refit(&self.view.widget);
    }

    // ---- the words ----

    /// Lines, or one line: on the clipboard at once, and remembered.
    fn keep(&self, lines: bool) {
        if self.keeps_lines.get() == lines {
            return;
        }
        self.end_typing();
        prefs::set(|p| p.keep_lines = lines);
        self.keeps_lines.set(lines);
        self.view.pick(lines);
        let full = self.full.borrow().clone();
        let next = if lines { full } else { read_text::one_line(&full) };
        self.view.set_text(&next);
        self.fit();
        self.put(next);
        toast::stay(&self.view.widget, STAYS / 2.0);
    }

    fn begin_typing(&self) {
        if !self.is_typing.replace(true) {
            toast::set_typing(true);
            self.view.set_typing(true);
        }
    }

    /// What was changed is copied when you leave it.
    fn end_typing(&self) {
        if self.stop_typing() {
            self.put(self.view.text());
            if !toast::set_typing(false) {
                toast::stay(&self.view.widget, STAYS);
            }
        }
    }

    fn stop_typing(&self) -> bool {
        let was = self.is_typing.replace(false);
        if was {
            self.view.set_typing(false);
        }
        was
    }

    /// The newest version on the clipboard, and not the one before it in the list as well.
    fn put(&self, next: String) {
        if next.is_empty() || *self.copied.borrow() == next {
            return;
        }
        clips::forget(&self.copied.borrow());
        clipboard::copy_text(&next);
        self.copied.replace(next);
    }

    /// Off the card, off the clipboard and out of the list.
    fn delete(&self) {
        self.stop_typing();
        let copied = self.copied.borrow().clone();
        clips::forget(&copied);
        clipboard::clear_text(copied);
        toast::done();
    }

    fn open(&self) {
        if let Some(link) = self.grabbed.link() {
            desktop::open_uri(link);
        }
        toast::done();
    }
}

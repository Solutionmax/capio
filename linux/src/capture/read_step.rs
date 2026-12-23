//! Mirrors Capio/ReadStep.swift: what stands on a frozen screen while choosing. The private details in the selection with
//! their pill, and the words for Text. Reading takes a while, so it starts at once, in the background; nothing waits for it.
use super::canvas_drawing::{self, tag_frame};
use super::hide_model;
use super::hide_pill::Ask;
use super::overlay::Overlay;
use super::reading::Reading;
use super::{Mode, taking};
use crate::core::private_details::PrivateChoice;
use gtk::glib;
use std::rc::Rc;
use std::time::Duration;

/// Hide at once waits until you have seen what you selected.
const LOOK: Duration = Duration::from_millis(420);

impl Overlay {
    /// Starts to read when somebody needs it: not a letter is read when nobody asked for it.
    pub fn read(&self) {
        let choice = taking::choice();
        let needs = {
            let c = self.canvas.borrow();
            match c.mode {
                Mode::Text => true,
                // An offer shows in the pill, and a quick one has none.
                Mode::Capture => choice == PrivateChoice::Hide || (choice == PrivateChoice::Offer && !c.quick),
                Mode::FullPage | Mode::Screencast | Mode::Gif => false,
            }
        };
        if needs {
            self.start_reading();
        }
    }

    pub fn start_reading(&self) {
        let (image, scale) = self.canvas.borrow().picture();
        let me = self.weak();
        self.reader.start(image, scale, move |read| {
            if let Some(o) = me.upgrade() {
                o.was_read(read);
            }
        });
    }

    fn was_read(&self, read: Rc<Reading>) {
        self.canvas.borrow_mut().reading = Some(read);
        self.words_came();
        self.follow();
    }

    /// For Text the words light up, and what is under the pointer may be a block now.
    pub fn words_came(&self) {
        let is_text = {
            let mut c = self.canvas.borrow_mut();
            c.words_came();
            c.mode == Mode::Text && c.reading.is_some()
        };
        *self.words.borrow_mut() = is_text.then(|| canvas_drawing::words(&self.canvas.borrow())).flatten();
        self.look_again();
        self.redraw();
    }

    /// The selection came, moved, changed or went.
    pub fn follow(&self) {
        if let Some(old) = self.soon.take() {
            old.remove();
        }
        let selection = {
            let c = self.canvas.borrow();
            let is_off = c.mode != Mode::Capture || c.quick || c.counting || c.is_selecting() || taking::choice() == PrivateChoice::Off;
            c.selection.filter(|_| !is_off)
        };
        let Some(s) = selection else {
            self.pill.hide();
            return;
        };
        self.read();
        let Some(read) = self.canvas.borrow().reading.clone() else { return };
        self.canvas.borrow_mut().hide.look(hide_model::inside(&s, &read.details));
        // A copy: what the pill does with its buttons may ask for the canvas.
        let (hide, tag, bounds) = {
            let c = self.canvas.borrow();
            (c.hide.clone(), tag_frame(&c, &s), c.bounds)
        };
        if hide.found() == 0 {
            self.pill.hide();
            return;
        }
        self.pill.show(&hide, s, tag, bounds);
        if hide.is_on() || !hide.wants_covers() {
            return;
        }
        let me = self.weak();
        let soon = glib::timeout_add_local_once(LOOK, move || {
            if let Some(o) = me.upgrade() {
                o.soon.take();
                o.asked(Ask::Hide);
            }
        });
        self.soon.set(Some(soon));
    }

    /// The buttons of the pill.
    pub fn asked(&self, ask: Ask) {
        self.canvas.borrow_mut().asked(ask);
        // A ring is nothing the rest has to know about.
        if matches!(ask, Ask::Aim(_)) { self.redraw() } else { self.changed() }
    }

    /// The overlay goes: nothing comes by itself any more, and nothing is read that nobody waits for.
    pub fn stop_reading(&self) {
        if let Some(old) = self.soon.take() {
            old.remove();
        }
        if !self.is_kept.get() {
            self.reader.reset();
        }
    }
}

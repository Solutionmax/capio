//! The keys of the clipboard list, and what they do.
use super::{DIGITS, EDGE, HIGH, PITCH, Panel};
use crate::clips;
use crate::core::clips::Clip;
use crate::ui::clip_row::spoken;
use gtk::gdk;
use gtk::prelude::*;
use std::rc::Rc;
use uuid::Uuid;

impl Panel {
    /// Whether the key is dealt with; the rest goes to the search field.
    pub(super) fn key(self: &Rc<Self>, key: gdk::Key, mods: gdk::ModifierType, is_repeat: bool) -> bool {
        use gdk::Key;
        let mods = mods & (gdk::ModifierType::CONTROL_MASK | gdk::ModifierType::ALT_MASK | gdk::ModifierType::SHIFT_MASK);
        let (plain, control) = (mods.is_empty(), mods == gdk::ModifierType::CONTROL_MASK);
        let shift = mods == gdk::ModifierType::SHIFT_MASK;
        // A button that Tab went to does its own thing.
        let on_button = gtk::prelude::GtkWindowExt::focus(&self.pane.window).is_some_and(|w| w.is::<gtk::Button>());
        let is_searching = !self.state.borrow().query.is_empty();
        let digit = key.to_unicode().and_then(|c| c.to_digit(10)).filter(|d| (1..=DIGITS as u32).contains(d));
        match (key, digit) {
            (Key::Escape, _) if is_searching => self.search.set_text(""),
            (Key::Escape, _) => self.pane.close(),
            (Key::Down, _) => self.step(1),
            (Key::Up, _) => self.step(-1),
            (Key::Return | Key::KP_Enter, _) if (plain || shift) && !on_button => self.take(self.picked()),
            (Key::BackSpace, _) | (Key::Delete, _) if control || (key == Key::Delete && plain && !is_searching) => {
                if let Some(c) = self.picked().filter(|_| !is_repeat) {
                    clips::remove(c.id);
                }
            }
            (Key::p, _) if control => self.pin_picked(),
            // 1 to 9: that row at once. With Ctrl also while something is typed.
            (_, Some(n)) if control || (plain && !is_searching) => {
                let clip = self.state.borrow().shown.get(n as usize - 1).cloned();
                self.take(clip);
            }
            _ => return false,
        }
        true
    }

    pub(super) fn clip(&self, id: Uuid) -> Option<Clip> {
        self.state.borrow().shown.iter().find(|c| c.id == id).cloned()
    }

    pub(super) fn picked(&self) -> Option<Clip> {
        let s = self.state.borrow();
        s.shown.get(s.picked).cloned()
    }

    pub(super) fn pin_picked(&self) {
        if let Some(c) = self.picked() {
            clips::toggle_pin(c.id);
        }
    }

    pub(super) fn pick(self: &Rc<Self>, i: Option<usize>) {
        if let Some(i) = i.filter(|i| *i != self.state.borrow().picked) {
            self.state.borrow_mut().picked = i;
            self.show_picked();
        }
    }

    /// A row up or down, and it comes in sight.
    pub(super) fn step(self: &Rc<Self>, by: isize) {
        let (now, count) = (self.state.borrow().picked, self.state.borrow().shown.len());
        let Some(last) = count.checked_sub(1) else { return };
        let next = now.saturating_add_signed(by).min(last);
        self.pick(Some(next));
        let y = next as f64 * PITCH;
        self.scroller.vadjustment().clamp_page(y, y + HIGH + 2.0 * EDGE);
        if let Some(c) = self.picked() {
            self.scroller.announce(&spoken(&c), gtk::AccessibleAnnouncementPriority::Medium);
        }
    }

    /// The list goes, and the clip goes on the clipboard and into the window you were in.
    pub(super) fn take(&self, clip: Option<Clip>) {
        if let Some(clip) = clip.filter(|_| self.pane.is_open()) {
            self.pane.close();
            clips::paste(&clip);
        }
    }
}

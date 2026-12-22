//! The keys of the overview.
use super::Shelf;
use crate::core::history::CaptureRecord;
use crate::ui::shelf_card::{Wish, spoken};
use gtk::gdk;
use gtk::prelude::*;
use std::rc::Rc;

impl Shelf {
    /// Whether the key is dealt with; the rest goes to the search field.
    pub(super) fn key(self: &Rc<Self>, key: gdk::Key, mods: gdk::ModifierType, is_repeat: bool) -> bool {
        use gdk::Key;
        let mods = mods & (gdk::ModifierType::CONTROL_MASK | gdk::ModifierType::ALT_MASK | gdk::ModifierType::SHIFT_MASK);
        let (plain, control) = (mods.is_empty(), mods == gdk::ModifierType::CONTROL_MASK);
        // A button that Tab went to does its own thing.
        let on_button = gtk::prelude::GtkWindowExt::focus(&self.pane.window).is_some_and(|w| w.is::<gtk::Button>());
        let is_searching = !self.state.borrow().query.is_empty();
        let picked = self.picked();
        match key {
            Key::Escape if is_searching => self.head.search.set_text(""),
            Key::Escape => self.close(),
            Key::Left if plain => self.step(-1),
            Key::Right if plain => self.step(1),
            Key::Down if plain && picked.is_none() => self.step(1),
            Key::Down if plain => {}
            Key::Up if plain => {
                self.state.borrow_mut().picked = None;
                self.mark();
            }
            Key::Return | Key::KP_Enter if plain && !on_button => {
                let first = self.state.borrow().plan.cards.first().map(|c| c.record.clone());
                if let Some(r) = picked.or(first) {
                    self.wished(Wish::Look, r.id);
                }
            }
            Key::space if plain && !is_searching && !on_button && picked.is_some() => self.wish_picked(Wish::Look),
            // Backspace while something is typed corrects that, also with a card picked.
            Key::BackSpace if picked.is_some() && (control || (plain && !is_searching)) => {
                if !is_repeat {
                    self.wish_picked(Wish::Delete);
                }
            }
            Key::Delete if picked.is_some() && plain => {
                if !is_repeat {
                    self.wish_picked(Wish::Delete);
                }
            }
            Key::c if control && picked.is_some() => self.wish_picked(Wish::Copy),
            Key::Menu => self.menu_picked(),
            Key::F10 if mods == gdk::ModifierType::SHIFT_MASK => self.menu_picked(),
            _ => return false,
        }
        true
    }

    fn picked(&self) -> Option<CaptureRecord> {
        let s = self.state.borrow();
        s.plan.cards.iter().find(|c| Some(c.record.id) == s.picked).map(|c| c.record.clone())
    }

    fn wish_picked(self: &Rc<Self>, wish: Wish) {
        if let Some(r) = self.picked() {
            self.wished(wish, r.id);
        }
    }

    fn menu_picked(&self) {
        if let Some(r) = self.picked() {
            self.row.menu(r.id);
        }
    }

    fn step(self: &Rc<Self>, d: isize) {
        let mut s = self.state.borrow_mut();
        let Some(last) = s.plan.cards.len().checked_sub(1) else { return };
        let now = s.plan.cards.iter().position(|c| Some(c.record.id) == s.picked);
        let next = now.map_or(0, |n| n.saturating_add_signed(d)).min(last);
        s.picked = Some(s.plan.cards[next].record.id);
        drop(s);
        self.row.reveal(next);
        self.mark();
        if let Some(r) = self.picked() {
            self.pane.window.announce(&spoken(&r), gtk::AccessibleAnnouncementPriority::Medium);
        }
    }
}

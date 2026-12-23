//! The keys of the large view.
use super::Look;
use super::pods::Do;
use crate::capture::canvas::Key as DrawKey;
use gtk::gdk;
use gtk::prelude::*;
use std::rc::Rc;

/// One press of an arrow key along a long picture.
const ARROW: f64 = 60.0;

impl Look {
    /// Whether the key is dealt with.
    pub(super) fn key(self: &Rc<Self>, key: gdk::Key, mods: gdk::ModifierType) -> bool {
        use gdk::Key;
        let focus = gtk::prelude::GtkWindowExt::focus(&self.window);
        // Someone types a text mark or the code of a colour.
        if self.leaving.get() || focus.as_ref().is_some_and(|w| w.is::<gtk::Text>()) {
            return false;
        }
        let (control, shift) = (mods.contains(gdk::ModifierType::CONTROL_MASK), mods.contains(gdk::ModifierType::SHIFT_MASK));
        let letter = key.to_lower().to_unicode().filter(|_| !mods.intersects(gdk::ModifierType::ALT_MASK | gdk::ModifierType::SUPER_MASK));
        if self.asks.get() {
            return self.answer(key, control, letter);
        }
        if self.picture.as_ref().is_some_and(|p| draw_key(key, control, letter).is_some_and(|k| p.hide_key(k))) {
            return true;
        }
        if self.picture.as_ref().is_some_and(|p| draw_key(key, control, letter).is_some_and(|k| p.model.key(k, shift))) {
            return true;
        }
        // A button that Tab went to does its own thing.
        let on_button = focus.as_ref().is_some_and(|w| w.is::<gtk::Button>());
        if matches!(key, Key::Left | Key::Right) && focus.is_some_and(|w| w.is::<gtk::Range>()) {
            return false;
        }
        let page = self.target.get().h * 0.9;
        match key {
            Key::Escape if self.background.as_ref().is_some_and(|b| b.is_open()) => self.background.iter().for_each(|b| b.close()),
            Key::Escape => self.cancel(),
            _ if letter == Some('g') && !control && self.background.is_some() => self.act(Do::Background),
            Key::Return | Key::KP_Enter if !on_button => self.act(Do::Done),
            Key::space if !on_button => if self.video().is_some() { self.act(Do::Toggle) } else { self.cancel() },
            Key::Delete => self.act(Do::Delete),
            Key::BackSpace if control => self.act(Do::Delete),
            Key::Left => self.step(if shift { -5.0 } else { -1.0 }),
            Key::Right => self.step(if shift { 5.0 } else { 1.0 }),
            Key::Up => self.scroll(-ARROW),
            Key::Down => self.scroll(ARROW),
            Key::Page_Up => self.scroll(-page),
            Key::Page_Down => self.scroll(page),
            _ => match letter.filter(|_| control) {
                Some('c') => self.act(Do::Copy),
                Some('s') if self.picture.is_some() => self.act(Do::Done),
                Some('w') => self.cancel(),
                _ => return false,
            },
        }
        true
    }

    /// While the question is up only its own keys do something; Tab goes to its buttons.
    fn answer(self: &Rc<Self>, key: gdk::Key, control: bool, letter: Option<char>) -> bool {
        match key {
            gdk::Key::Tab | gdk::Key::ISO_Left_Tab | gdk::Key::space => return false,
            gdk::Key::Return | gdk::Key::KP_Enter => {
                if gtk::prelude::GtkWindowExt::focus(&self.window).is_some_and(|w| w.is::<gtk::Button>()) {
                    return false;
                }
                self.ask(false);
            }
            gdk::Key::Escape => self.ask(false),
            _ if control && letter == Some('d') => self.close(None),
            _ => {}
        }
        true
    }
}

/// The key as the drawing tools know it.
fn draw_key(key: gdk::Key, control: bool, letter: Option<char>) -> Option<DrawKey> {
    Some(match key {
        gdk::Key::Escape => DrawKey::Escape,
        gdk::Key::Left => DrawKey::Left,
        gdk::Key::Right => DrawKey::Right,
        gdk::Key::Up => DrawKey::Up,
        gdk::Key::Down => DrawKey::Down,
        _ if control => DrawKey::Ctrl(letter?),
        _ => DrawKey::Char(letter?),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_letter_draws_and_with_control_it_does_something_else() {
        assert_eq!(draw_key(gdk::Key::a, false, Some('a')), Some(DrawKey::Char('a')));
        assert_eq!(draw_key(gdk::Key::c, true, Some('c')), Some(DrawKey::Ctrl('c')));
        assert_eq!(draw_key(gdk::Key::Left, false, None), Some(DrawKey::Left));
        assert_eq!(draw_key(gdk::Key::F5, false, None), None);
    }
}

//! How many steps there are and what to do with them (`StepHead` in Capio/StepPaneView.swift): over the page, next to the
//! buttons of the window.
use super::parts::{self, Sign};
use super::pane::Done;
use crate::core::step_guide::{StepModel, count};
use crate::ui::pane_parts::{label, say};
use gtk::prelude::*;
use std::rc::Rc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Undo,
    Hide,
    Copy,
    Pdf,
    Picture,
    Discard,
    Keep,
}

pub const CSS: &str = "
.guide-head .count { font-size: 14px; font-weight: 600; font-feature-settings: \"tnum\"; }
.guide-head .long { font-size: 13px; color: @pane_mute; }
.guide-head .ask { font-size: 15px; font-weight: 600; }
.guide-head .under { color: @pane_mute; }
button.guide-do { all: unset; min-height: 36px; padding: 0 14px 0 11px; border-radius: 18px; font-size: 14px; font-weight: 600;
  background-color: alpha(@pane_ink, 0.08); transition: background-color 120ms ease-out, transform 160ms cubic-bezier(0.3, 1.6, 0.5, 1); }
button.guide-do:hover { background-color: alpha(@pane_ink, 0.16); }
button.guide-do.on { background-color: alpha(@accent, 0.42); }
button.guide-do:active { transform: scale(0.96); }
button.guide-do:disabled { opacity: 0.45; }
button.guide-do:focus-visible { outline: 2px solid @accent_text; outline-offset: 2px; }
.guide-head button.capio-go { min-height: 38px; border-radius: 19px; }
";

/// Things that are not in the guide itself.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct State {
    pub asks: bool,
    pub is_making: bool,
    pub is_reading: bool,
    pub is_too_long: bool,
    pub done: Option<Done>,
}

struct Do {
    root: gtk::Button,
    icon: gtk::Box,
    words: gtk::Label,
}

pub struct Head {
    pub root: gtk::Box,
    buttons: gtk::Box,
    question: gtk::Box,
    count: gtk::Label,
    undo: gtk::Button,
    spinner: gtk::Spinner,
    private: Do,
    long: gtk::Label,
    copy: Do,
    pdf: Do,
    go: gtk::Button,
}

impl Head {
    pub fn new(on_act: impl Fn(Act) + 'static) -> Head {
        let on: Rc<dyn Fn(Act)> = Rc::new(on_act);
        let count = label("", "count");
        let undo = gtk::Button::builder().child(&parts::UNDO.image(20)).focus_on_click(false).build();
        undo.add_css_class("capio-btn");
        say(&undo, "Undo  Ctrl Z");
        let spinner = gtk::Spinner::new();
        let long = label("Too long for one picture", "long");
        let (private, copy, pdf) = (Do::new(parts::HIDE), Do::new(parts::COPY), Do::new(parts::SHEET));
        say(&copy.root, "As one long picture, to paste in a mail  Ctrl C");
        say(&pdf.root, "Save as PDF on sheets of A4, in your Capio folder  Ctrl Shift S");
        let go = go();
        let buttons = row();
        let free = gtk::Box::builder().hexpand(true).build();
        let all: [&gtk::Widget; 9] = [
            count.upcast_ref(),
            undo.upcast_ref(),
            free.upcast_ref(),
            spinner.upcast_ref(),
            private.root.upcast_ref(),
            long.upcast_ref(),
            copy.root.upcast_ref(),
            pdf.root.upcast_ref(),
            go.upcast_ref(),
        ];
        all.iter().for_each(|w| buttons.append(*w));
        for (b, act) in [(&undo, Act::Undo), (&private.root, Act::Hide), (&copy.root, Act::Copy), (&pdf.root, Act::Pdf)] {
            press(b, &on, act);
        }
        let question = question(&on);
        let root = gtk::Box::builder().hexpand(true).valign(gtk::Align::Center).build();
        root.add_css_class("guide-head");
        root.append(&buttons);
        root.append(&question);
        let head = Head { root, buttons, question, count, undo, spinner, private, long, copy, pdf, go };
        // Too long for one picture: the big button is the PDF then.
        let long = head.long.clone();
        head.go.connect_clicked(move |_| on(if long.is_visible() { Act::Pdf } else { Act::Picture }));
        head
    }

    pub fn show(&self, m: &StepModel, state: State) {
        let State { asks, is_making, is_reading, is_too_long, done } = state;
        self.buttons.set_visible(!asks);
        self.question.set_visible(asks);
        self.count.set_text(&count(m.guide.steps.len()));
        self.undo.set_visible(m.can_undo());
        self.spinner.set_visible(is_making);
        self.spinner.set_spinning(is_making);
        self.private.words.set_text(&private_words(m, is_reading));
        say(
            &self.private.root,
            if m.hides {
                "Show them again  H. Click a cover to open only that one. Capio can miss one, so look before you share"
            } else {
                "Covers addresses, phone numbers, keys and accounts in all steps  H"
            },
        );
        if m.hides { self.private.root.add_css_class("on") } else { self.private.root.remove_css_class("on") }
        self.private.root.update_state(&[gtk::accessible::State::Pressed(if m.hides { gtk::AccessibleTristate::True } else { gtk::AccessibleTristate::False })]);
        self.long.set_visible(is_too_long);
        self.copy.root.set_visible(!is_too_long);
        self.pdf.root.set_visible(!is_too_long);
        self.copy.done(parts::COPY, done == Some(Done::Copied), "Copy", "Copied");
        self.pdf.done(parts::SHEET, done == Some(Done::Pdf), "PDF", "Saved");
        let (words, tip, is_saved) = if is_too_long {
            ("Save as PDF", "On sheets of A4, in your Capio folder  Ctrl Shift S", done == Some(Done::Pdf))
        } else {
            ("Save as picture", "One long picture between your captures, ready for a link  Ctrl S", done == Some(Done::Picture))
        };
        self.go.set_label(if is_saved { "Saved" } else { words });
        say(&self.go, tip);
        for b in [&self.copy.root, &self.pdf.root, &self.go] {
            b.set_sensitive(!m.guide.steps.is_empty());
        }
    }
}

impl Do {
    fn new(sign: Sign) -> Do {
        let (icon, words) = (gtk::Box::builder().valign(gtk::Align::Center).build(), label("", ""));
        icon.append(&sign.image(18));
        let inner = gtk::Box::new(gtk::Orientation::Horizontal, 7);
        inner.append(&icon);
        inner.append(&words);
        let root = gtk::Button::builder().child(&inner).focus_on_click(false).valign(gtk::Align::Center).build();
        root.add_css_class("guide-do");
        Do { root, icon, words }
    }

    fn done(&self, sign: Sign, is_done: bool, words: &str, after: &str) {
        let next = if is_done { after } else { words };
        if self.words.text() == next {
            return;
        }
        self.words.set_text(next);
        self.icon.first_child().iter().for_each(|c| self.icon.remove(c));
        self.icon.append(&if is_done { parts::CHECK } else { sign }.image(18));
    }
}

/// How many private details there are, and whether they are covered.
fn private_words(m: &StepModel, is_reading: bool) -> String {
    match (m.hides, m.covered_count(), m.private_count()) {
        (true, ..) if is_reading => "Looking".into(),
        (true, ..) if !m.may_leave() => "Not all covered".into(),
        (true, 0, _) => "Nothing to hide".into(),
        (true, n, _) => format!("{n} hidden"),
        (false, _, 0) => "Hide private details".into(),
        (false, _, 1) => "Hide 1 private detail".into(),
        (false, _, n) => format!("Hide {n} private details"),
    }
}

fn row() -> gtk::Box {
    gtk::Box::builder().spacing(6).hexpand(true).build()
}

fn go() -> gtk::Button {
    let b = gtk::Button::builder().focus_on_click(false).valign(gtk::Align::Center).margin_start(4).build();
    b.add_css_class("capio-go");
    b
}

fn press(b: &gtk::Button, on: &Rc<dyn Fn(Act)>, act: Act) {
    let on = on.clone();
    b.connect_clicked(move |_| on(act));
}

fn question(on: &Rc<dyn Fn(Act)>) -> gtk::Box {
    let discard = Do::new(parts::TRASH);
    discard.words.set_text("Discard");
    say(&discard.root, "Throw all steps away  Ctrl D");
    press(&discard.root, on, Act::Discard);
    let keep = go();
    let inner = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    inner.append(&gtk::Label::new(Some("Keep it")));
    inner.append(&label("⏎", "key"));
    keep.set_child(Some(&inner));
    say(&keep, "Go back to the guide  Return");
    press(&keep, on, Act::Keep);
    let row = row();
    row.append(&label("Discard this guide?", "ask"));
    row.append(&label("It is not saved yet.", "under"));
    row.append(&gtk::Box::builder().hexpand(true).build());
    row.append(&discard.root);
    row.append(&keep);
    row
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::geometry::{Point, Rect, Size};
    use crate::core::private_details::{PrivateDetail, PrivateKind};
    use crate::core::step_guide::{GuideStep, StepShot};
    use crate::core::step_layout::StepPress;
    use std::collections::HashMap;

    #[test]
    fn the_button_never_says_that_all_is_covered_when_it_is_not() {
        let step = |id| {
            let shot = StepShot { file: "/nowhere.png".into(), size: Size::new(800.0, 600.0), scale: 1.0 };
            GuideStep::new(id, StepPress::Click, shot, Point::new(4.0, 4.0), "", vec![])
        };
        let mut m = StepModel::new(vec![step(1), step(2)], HashMap::new());
        assert_eq!(private_words(&m, true), "Hide private details");
        m.hide(true);
        assert_eq!(private_words(&m, true), "Looking");
        m.found(1, vec![]);
        assert_eq!(private_words(&m, false), "Not all covered", "the second one could not be read");
        m.found(2, vec![PrivateDetail { kind: PrivateKind::Email, text: "a@b.test".into(), frame: Rect::new(0.0, 0.0, 9.0, 9.0) }]);
        assert_eq!(private_words(&m, false), "1 hidden");
        m.hide(false);
        assert_eq!(private_words(&m, false), "Hide 1 private detail");
    }
}

//! What can be done with one step: on its picture while the pointer is there (`StepTools` in Capio/StepPaneView.swift).
use super::parts::{self, Sign};
use crate::capture::glass;
use gtk::prelude::*;
use std::rc::Rc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Whole,
    Note,
    Up,
    Down,
    Delete,
}

pub const CSS: &str = "
.guide-tools { padding: 4px; border-radius: 21px; }
.guide-tools button.capio-btn { min-width: 34px; min-height: 34px; border-radius: 17px; font-size: 13.5px; }
.guide-tools button.capio-btn.text { padding: 0 12px; }
";

pub struct StepTools {
    pub root: gtk::Box,
    whole: gtk::Button,
    up: gtk::Button,
    down: gtk::Button,
}

impl StepTools {
    pub fn new(on_press: impl Fn(Tool) + 'static) -> StepTools {
        let on_press: Rc<dyn Fn(Tool)> = Rc::new(on_press);
        let root = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        root.add_css_class("capio-hud");
        root.add_css_class("guide-tools");
        root.set_halign(gtk::Align::End);
        root.set_valign(gtk::Align::Start);
        let add = |b: gtk::Button, what: Tool| {
            let press = on_press.clone();
            b.connect_clicked(move |_| press(what));
            root.append(&b);
            b
        };
        let sign = |s: Sign, tip: &str| glass::button(&s.image(18), tip);
        let whole = gtk::Button::builder().focus_on_click(false).build();
        whole.add_css_class("capio-btn");
        whole.add_css_class("text");
        let whole = add(whole, Tool::Whole);
        add(sign(parts::NOTE, "Note under the title  N"), Tool::Note);
        let up = add(sign(parts::UP, "Up  Ctrl Up"), Tool::Up);
        let down = add(sign(parts::DOWN, "Down  Ctrl Down"), Tool::Down);
        add(sign(parts::TRASH, "Delete this step  Backspace"), Tool::Delete);
        StepTools { root, whole, up, down }
    }

    /// `is_whole`: None when a close up makes no difference.
    pub fn show(&self, is_whole: Option<bool>, is_first: bool, is_last: bool) {
        self.whole.set_visible(is_whole.is_some());
        let (title, tip) = if is_whole == Some(true) { ("Close up", "Only the part round the click  W") } else { ("Whole window", "All of the window  W") };
        self.whole.set_label(title);
        glass::tip(&self.whole, tip);
        self.up.set_sensitive(!is_first);
        self.down.set_sensitive(!is_last);
    }
}

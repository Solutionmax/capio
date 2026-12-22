//! Small windows that float over the screen while recording: undecorated, transparent, placed by the helper.
use gtk::prelude::*;
use gtk::gio;
use std::cell::RefCell;
use std::collections::HashSet;

const CSS: &str = "window.capio-overlay { background: transparent; box-shadow: none; }";

thread_local! {
    static LOADED: RefCell<HashSet<usize>> = RefCell::new(HashSet::new());
}

/// Adds a part's CSS once.
pub fn load_css(css: &'static str) {
    let key = css.as_ptr() as usize;
    if LOADED.with(|l| l.borrow_mut().insert(key)) {
        crate::ui::style::add(css);
    }
}

/// An undecorated, transparent window with a tag the helper finds it by.
pub fn overlay_window(tag: &str) -> gtk::Window {
    load_css(CSS);
    let window = gtk::Window::new();
    if let Some(app) = gio::Application::default().and_then(|a| a.downcast::<gtk::Application>().ok()) {
        window.set_application(Some(&app));
    }
    window.set_decorated(false);
    window.set_resizable(false);
    window.add_css_class("capio-overlay");
    crate::helper::tag(&window, tag);
    window
}

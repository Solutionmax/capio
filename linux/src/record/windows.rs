//! Small windows that float over the screen while recording: undecorated, transparent, placed by the helper.
use gtk::prelude::*;
use gtk::{gdk, gio};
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

/// Clicks go through the window to what is under it.
pub fn click_through(window: &gtk::Window) {
    let empty = |w: &gtk::Window| {
        if let Some(surface) = w.surface() {
            surface.set_input_region(Some(&gtk::cairo::Region::create()));
        }
    };
    window.connect_realize(empty);
    if window.is_realized() {
        empty(window);
    }
}

/// Press and drag anywhere on the window moves it (the compositor does the moving).
pub fn movable(window: &gtk::Window) {
    let press = gtk::GestureClick::new();
    press.set_button(gdk::BUTTON_PRIMARY);
    let target = window.downgrade();
    press.connect_pressed(move |gesture, _, x, y| {
        let Some(window) = target.upgrade() else { return };
        // A press on a button is that button's click, not a drag of the window.
        let mut hit = window.pick(x, y, gtk::PickFlags::DEFAULT);
        while let Some(w) = hit {
            if w.is::<gtk::Button>() {
                return;
            }
            hit = w.parent();
        }
        let (Some(surface), Some(device)) = (window.surface(), gesture.current_event_device()) else { return };
        let Ok(toplevel) = surface.downcast::<gdk::Toplevel>() else { return };
        toplevel.begin_move(&device, gesture.current_button() as i32, x, y, gesture.current_event_time());
    });
    window.add_controller(press);
}

/// Where a monitor is, in global logical pixels.
pub fn monitor_spot(monitor: &gdk::Monitor) -> (i32, i32, i32, i32) {
    let g = monitor.geometry();
    (g.x(), g.y(), g.width(), g.height())
}

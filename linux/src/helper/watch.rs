//! What the helper sees while you record or make a step guide: clicks, the window as it was right before each of them, and
//! (only on the screen, never in here) the shortcuts you press.
use super::{bus, call, has, GUIDE_SINCE, IFACE, NAME, PATH};
use crate::core::geometry::Rect;
use gtk::prelude::*;
use gtk::{gio, glib};
use std::path::PathBuf;

/// A click that was not on Capio itself.
#[derive(Clone, Debug, PartialEq)]
pub struct Click {
    /// Counts from 1 for each watch.
    pub number: u32,
    /// In global logical pixels.
    pub at: (i32, i32),
    pub is_right: bool,
    /// On the clock of `glib::monotonic_time`, in milliseconds.
    pub time_ms: f64,
}

/// The window of a click, as it was right before it.
#[derive(Clone, Debug)]
pub struct Picture {
    /// The number of its click.
    pub number: u32,
    /// In Capio's runtime folder; the next watch writes over it. None when it failed.
    pub file: Option<PathBuf>,
    /// What it shows, in global logical pixels.
    pub frame: Rect,
    /// The app the window is of, or "" for the desktop.
    pub app: String,
}

/// Watches for as long as it is there.
pub struct Watch(#[allow(dead_code)] Vec<gio::SignalSubscription>);

impl Drop for Watch {
    fn drop(&mut self) {
        call("WatchClicks", Some(&(false, false).to_variant()));
    }
}

/// Whether the helper that runs now can do this; an older one stays until the next login.
pub fn can_watch() -> bool {
    has(GUIDE_SINCE)
}

/// Starts telling where the mouse is pressed and where a drag ends, with the time as in `Click`. One watch at a time; None without
/// a helper that can.
pub fn presses(on_press: impl Fn((i32, i32), f64) + 'static) -> Option<Watch> {
    let bus = bus().filter(|_| can_watch())?;
    let on_press = std::rc::Rc::new(on_press);
    let also = on_press.clone();
    let all = vec![
        listen(&bus, "Clicked", move |v| click(v).into_iter().for_each(|c| on_press(c.at, c.time_ms))),
        listen(&bus, "Dragged", move |v| v.get::<(i32, i32, f64)>().into_iter().for_each(|(x, y, t)| also((x, y), t))),
    ];
    call("WatchClicks", Some(&(true, false).to_variant()))?;
    Some(Watch(all))
}

/// Every click, and a picture for each, which comes a moment after it.
pub fn clicks_with_pictures(on_click: impl Fn(Click) + 'static, on_picture: impl Fn(Picture) + 'static) -> Option<Watch> {
    let bus = bus().filter(|_| can_watch())?;
    let all = vec![
        listen(&bus, "Clicked", move |v| click(v).into_iter().for_each(&on_click)),
        listen(&bus, "Pictured", move |v| picture(v).into_iter().for_each(&on_picture)),
    ];
    call("WatchClicks", Some(&(true, true).to_variant()))?;
    Some(Watch(all))
}

fn listen(bus: &gio::DBusConnection, signal: &str, f: impl Fn(&glib::Variant) + 'static) -> gio::SignalSubscription {
    bus.subscribe_to_signal(Some(NAME), Some(IFACE), Some(signal), Some(PATH), None, gio::DBusSignalFlags::NONE, move |s| f(s.parameters))
}

fn click(v: &glib::Variant) -> Option<Click> {
    let (number, x, y, button, time_ms) = v.get::<(u32, i32, i32, u32, f64)>()?;
    Some(Click { number, at: (x, y), is_right: button == gtk::gdk::BUTTON_SECONDARY, time_ms })
}

fn picture(v: &glib::Variant) -> Option<Picture> {
    let (number, path, x, y, w, h, app) = v.get::<(u32, String, i32, i32, i32, i32, String)>()?;
    let frame = Rect::new(x.into(), y.into(), w.into(), h.into());
    Some(Picture { number, file: (!path.is_empty()).then(|| path.into()), frame, app })
}

/// A number in the accent that jumps up on the screen for a moment: this click is a step.
pub fn pop(at: (i32, i32), text: &str) {
    let accent = crate::core::look::hex_text(crate::ui::style::accent().shades().base);
    call("Pop", Some(&(at.0, at.1, text, accent).to_variant()));
}

/// Which shortcuts the helper can see.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeysReach {
    All,
    /// Ubuntu 24.04: only while a text field has the keyboard.
    TextFields,
    /// The screen reader has the keyboard, or the helper is older.
    Nothing,
}

/// Shows the shortcuts you press at the bottom of `area` until `hide_keys`: the shell draws them, so they are in the video.
pub fn show_keys(area: &Rect) -> KeysReach {
    keys(true, area)
}

pub fn hide_keys() {
    keys(false, &Rect::new(0.0, 0.0, 0.0, 0.0));
}

/// What `show_keys` would answer now.
pub fn keys_reach() -> KeysReach {
    if can_watch() { reach(call("KeysReach", None)) } else { KeysReach::Nothing }
}

/// Why no key can be shown now, in words. None when it works.
pub fn keys_problem() -> Option<&'static str> {
    if !super::available() {
        return Some("This needs the Capio helper of GNOME.");
    }
    if !can_watch() {
        return Some("Log out and back in once. Ubuntu starts the new Capio helper then.");
    }
    (keys_reach() == KeysReach::Nothing).then_some("The screen reader has the keyboard, so Capio cannot see your keys.")
}

fn keys(on: bool, a: &Rect) -> KeysReach {
    if !can_watch() {
        return KeysReach::Nothing;
    }
    let args = (on, a.x as i32, a.y as i32, a.w as i32, a.h as i32).to_variant();
    reach(call("ShowKeys", Some(&args)))
}

fn reach(answer: Option<glib::Variant>) -> KeysReach {
    let answer = answer.and_then(|v| v.get::<(String,)>());
    match answer.as_ref().map(|(s,)| s.as_str()) {
        Some("all") => KeysReach::All,
        Some("fields") => KeysReach::TextFields,
        _ => KeysReach::Nothing,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_answers_of_the_helper_are_read() {
        let c = click(&(3u32, 40i32, -5i32, 3u32, 12.5f64).to_variant());
        assert_eq!(c, Some(Click { number: 3, at: (40, -5), is_right: true, time_ms: 12.5 }));
        let p = picture(&(3u32, "/run/user/1000/capio/step-3.png", 1i32, 2i32, 700i32, 520i32, "Files").to_variant()).expect("a picture");
        assert_eq!((p.number, p.file.is_some(), p.frame.w, p.app.as_str()), (3, true, 700.0, "Files"));
        assert!(picture(&(4u32, "", 0i32, 0i32, 0i32, 0i32, "").to_variant()).expect("no picture").file.is_none());
        assert!(click(&("else",).to_variant()).is_none());
    }
}

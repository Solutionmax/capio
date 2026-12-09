//! Talks to the Capio helper in the top bar (a GNOME Shell extension, `helper/` in this repo).
//! Wayland lets no app place its own windows or keep them on top; the helper does that for Capio, plus the
//! window under the mouse, click rings and the top bar button. Without the helper every call is a no-op and
//! windows land where Ubuntu puts them. OWNER: main (me).
use crate::core::geometry::Rect;
use gtk::gio;
use gtk::glib;
use gtk::prelude::*;
use std::cell::Cell;

const NAME: &str = "net.solutionmax.CapioHelper";
const PATH: &str = "/net/solutionmax/CapioHelper";
const IFACE: &str = "net.solutionmax.CapioHelper";
const TIMEOUT_MS: i32 = 800;

thread_local! {
    static CHECKED: Cell<Option<(bool, std::time::Instant)>> = const { Cell::new(None) };
}

fn bus() -> Option<gio::DBusConnection> {
    gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE).ok()
}

fn call(method: &str, args: Option<&glib::Variant>) -> Option<glib::Variant> {
    if !available() {
        return None;
    }
    let reply = bus()?.call_sync(
        Some(NAME),
        PATH,
        IFACE,
        method,
        args,
        None,
        gio::DBusCallFlags::NONE,
        TIMEOUT_MS,
        gio::Cancellable::NONE,
    );
    match reply {
        Ok(v) => Some(v),
        Err(e) => {
            eprintln!("capio: helper {method}: {e}");
            None
        }
    }
}

/// Runs `f` each time the helper appears on the bus: after sign in, and after GNOME re-enables extensions
/// when the screen is unlocked (the shell turns them off while locked, which drops the shortcuts).
pub fn on_appear(f: impl Fn() + 'static) {
    let _ = gio::bus_watch_name(
        gio::BusType::Session,
        NAME,
        gio::BusNameWatcherFlags::NONE,
        move |_, _, _| {
            CHECKED.with(|c| c.set(Some((true, std::time::Instant::now()))));
            f();
        },
        |_, _| CHECKED.with(|c| c.set(Some((false, std::time::Instant::now())))),
    );
}

/// Whether the helper runs (checked at most every 5 seconds).
pub fn available() -> bool {
    if let Some((on, at)) = CHECKED.with(Cell::get) {
        if at.elapsed().as_secs() < 5 {
            return on;
        }
    }
    let on = bus()
        .and_then(|b| {
            b.call_sync(
                Some("org.freedesktop.DBus"),
                "/org/freedesktop/DBus",
                "org.freedesktop.DBus",
                "NameHasOwner",
                Some(&(NAME,).to_variant()),
                None,
                gio::DBusCallFlags::NONE,
                TIMEOUT_MS,
                gio::Cancellable::NONE,
            )
            .ok()
        })
        .and_then(|v| v.get::<(bool,)>())
        .map(|(b,)| b)
        .unwrap_or(false);
    CHECKED.with(|c| c.set(Some((on, std::time::Instant::now()))));
    on
}

/// A unique title per window, so the helper can find it. Undecorated windows never show it.
pub fn tag(window: &impl IsA<gtk::Window>, tag: &str) {
    window.set_title(Some(&format!("capio:{tag}")));
}

/// Puts a window at (x, y) in global logical pixels and keeps it on top, as soon as it is on screen.
/// The window needs a tag (see `tag`). Retries a few times while mutter has not mapped it yet.
pub fn place(window: &impl IsA<gtk::Window>, x: i32, y: i32) {
    let window = window.upcast_ref::<gtk::Window>().clone();
    let attempt = move |tries: u32| -> glib::ControlFlow {
        let Some(title) = window.title() else { return glib::ControlFlow::Break };
        let done = call("Place", Some(&(title.as_str(), x, y, true).to_variant()))
            .and_then(|v| v.get::<(bool,)>())
            .map(|(b,)| b)
            .unwrap_or(true);
        if done || tries >= 20 { glib::ControlFlow::Break } else { glib::ControlFlow::Continue }
    };
    if !available() {
        return;
    }
    let tries = Cell::new(0u32);
    glib::timeout_add_local(std::time::Duration::from_millis(40), move || {
        tries.set(tries.get() + 1);
        attempt(tries.get())
    });
}

/// Keeps a tagged window above all others (or not).
pub fn keep_above(window: &impl IsA<gtk::Window>, on: bool) {
    if let Some(title) = window.title() {
        call("Above", Some(&(title.as_str(), on).to_variant()));
    }
}

/// Gives a tagged window the keyboard. Wayland does not focus a window that appears without a click,
/// so the overlay (Esc, Return) and the overview call this right after they are shown.
pub fn focus(window: &impl IsA<gtk::Window>) {
    let window = window.upcast_ref::<gtk::Window>().clone();
    if !available() {
        return;
    }
    let tries = Cell::new(0u32);
    glib::timeout_add_local(std::time::Duration::from_millis(40), move || {
        tries.set(tries.get() + 1);
        let Some(title) = window.title() else { return glib::ControlFlow::Break };
        let done = call("Focus", Some(&(title.as_str(),).to_variant()))
            .and_then(|v| v.get::<(bool,)>())
            .map(|(b,)| b)
            .unwrap_or(true);
        if done || tries.get() >= 20 { glib::ControlFlow::Break } else { glib::ControlFlow::Continue }
    });
}

/// The window under the mouse right now: its frame in global logical pixels and its title. Raises it first,
/// so a screenshot sees all of it. None without the helper or over the desktop.
pub fn window_under_pointer() -> Option<(Rect, String)> {
    let v = call("WindowUnderPointer", None)?;
    let (found, x, y, w, h, title) = v.get::<(bool, i32, i32, i32, i32, String)>()?;
    found.then(|| (Rect { x: x.into(), y: y.into(), w: w.into(), h: h.into() }, title))
}

/// The frame of the window under the mouse without raising it, for the highlight while choosing.
pub fn window_frame_under_pointer() -> Option<Rect> {
    let v = call("FrameUnderPointer", None)?;
    let (found, x, y, w, h) = v.get::<(bool, i32, i32, i32, i32)>()?;
    found.then(|| Rect { x: x.into(), y: y.into(), w: w.into(), h: h.into() })
}

/// The mouse in global logical pixels.
pub fn pointer() -> Option<(i32, i32)> {
    call("Pointer", None)?.get::<(i32, i32)>()
}

/// Rings around mouse clicks on screen (so they end up in a screencast).
pub fn click_rings(on: bool) {
    call("ClickRings", Some(&(on,).to_variant()));
}

/// Red icon in the top bar while recording.
pub fn set_recording(on: bool) {
    call("SetRecording", Some(&(on,).to_variant()));
}

/// The time shown next to the red dot in the top bar while recording, like "1:05". Call once a second.
pub fn recording_time(text: &str) {
    call("RecordingTime", Some(&(text,).to_variant()));
}

/// All monitors written as a PNG to `path` (in Capio's runtime folder) by the shell itself: no portal question and
/// no shutter sound. False without the helper or when the shell could not take it.
pub async fn screenshot(path: &std::path::Path) -> bool {
    let Some(bus) = bus().filter(|_| available()) else { return false };
    let args = (path.to_string_lossy().to_string(),).to_variant();
    let reply = bus
        .call_future(Some(NAME), PATH, IFACE, "Screenshot", Some(&args), None, gio::DBusCallFlags::NONE, SCREENSHOT_MS)
        .await;
    match reply {
        Ok(_) => true,
        Err(e) => {
            eprintln!("capio: helper Screenshot: {e}");
            // An older helper is still running: GNOME loads the new one only at the next login.
            if gio::DBusError::remote_error(&e).as_deref() == Some("org.freedesktop.DBus.Error.UnknownMethod") {
                ask_for_login_once();
            }
            false
        }
    }
}

/// Once per run: the installed helper is newer than the one GNOME runs.
fn ask_for_login_once() {
    thread_local! { static ASKED: Cell<bool> = const { Cell::new(false) }; }
    if !ASKED.with(|a| a.replace(true)) {
        crate::ui::toast::show_info(
            "Log out and back in once",
            "Ubuntu still runs the previous Capio helper. After your next login, screenshots are quick again.",
        );
    }
}

/// A 5K screen takes the shell a moment to write.
const SCREENSHOT_MS: i32 = 10_000;

/// Bottom middle of the Capio button in the top bar, for the overview.
pub fn panel_anchor() -> Option<(i32, i32)> {
    call("PanelAnchor", None)?.get::<(i32, i32)>()
}

thread_local! {
    /// Actions whose shortcut GNOME would not give the helper (another app or Ubuntu itself holds the keys).
    static REFUSED: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Hands the shortcuts to the helper, which owns the global key grabs. Accelerators in GTK format.
pub fn set_shortcuts(pairs: &[(String, String)]) {
    let list: Vec<(String, String)> = pairs.to_vec();
    let answer = call("SetShortcuts", Some(&(list,).to_variant())).and_then(|v| v.get::<(Vec<(String, bool)>,)>());
    let refused = answer.map(|(r,)| r.into_iter().filter(|(_, ok)| !ok).map(|(name, _)| name).collect()).unwrap_or_default();
    REFUSED.with(|r| *r.borrow_mut() = refused);
}

/// True when the last hand over could not grab this action's shortcut.
pub fn shortcut_refused(action: &str) -> bool {
    REFUSED.with(|r| r.borrow().iter().any(|name| name == action))
}

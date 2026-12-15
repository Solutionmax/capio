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
    let name = window.title().unwrap_or_default();
    let attempt = move |tries: u32| -> glib::ControlFlow {
        let Some(title) = window.title() else { return glib::ControlFlow::Break };
        let done = call("Place", Some(&(title.as_str(), x, y, true).to_variant()))
            .and_then(|v| v.get::<(bool,)>())
            .map(|(b,)| b)
            .unwrap_or(true);
        if !done && tries >= 20 {
            eprintln!("capio: helper found no window {title} to place");
        }
        if done || tries >= 20 { glib::ControlFlow::Break } else { glib::ControlFlow::Continue }
    };
    if !available() {
        eprintln!("capio: no top bar helper, {name} stays where Ubuntu puts it");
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

/// The first helper that keeps GNOME drawing the desktop under Capio's fullscreen overlay.
const LIVE_SINCE: &str = "0.9.5";

/// True when the overlay may go see through over the live screen (the ready step of a recording). An older
/// helper, or none, would show black there on a real graphics card: GNOME hands a fullscreen window straight
/// to the screen. Then the overlay keeps the frozen picture.
pub fn shows_live() -> bool {
    let version = call("Version", None).and_then(|v| v.get::<(String,)>()).map(|(v,)| v);
    let live = version.is_some_and(|v| !crate::core::updater::is_newer(LIVE_SINCE, &v));
    if !live && std::path::Path::new("/usr/share/gnome-shell/extensions").join(crate::HELPER_UUID).exists() {
        ask_for_login_once();
    }
    live
}

/// Once per run: the installed helper is newer than the one GNOME runs.
fn ask_for_login_once() {
    thread_local! { static ASKED: Cell<bool> = const { Cell::new(false) }; }
    if !ASKED.with(|a| a.replace(true)) {
        crate::ui::toast::show_info(
            "Log out and back in once",
            "Ubuntu still runs the previous Capio helper. After your next login screenshots are quick, they \
             always reach the clipboard, and you see the live screen while you set up a recording.",
        );
    }
}

/// Text on the clipboard through the shell, as `mime` (text/plain, or text/uri-list for a file that pastes as an
/// attachment). False without the helper: the caller then sets it itself, which Ubuntu only accepts while a
/// Capio window has the keyboard.
pub fn copy(mime: &str, text: &str) -> bool {
    clipboard_call("Copy", &(mime, text).to_variant())
}

/// The bytes of the file at `path` on the clipboard as `mime`, through the shell. False without the helper.
pub fn copy_file(mime: &str, path: &std::path::Path) -> bool {
    clipboard_call("CopyFile", &(mime, path.to_string_lossy().as_ref()).to_variant())
}

fn clipboard_call(method: &str, args: &glib::Variant) -> bool {
    let Some(bus) = bus().filter(|_| available()) else { return false };
    let reply = bus.call_sync(
        Some(NAME),
        PATH,
        IFACE,
        method,
        Some(args),
        None,
        gio::DBusCallFlags::NONE,
        CLIPBOARD_MS,
        gio::Cancellable::NONE,
    );
    match reply {
        Ok(_) => true,
        Err(e) => {
            eprintln!("capio: helper {method}: {e}");
            if gio::DBusError::remote_error(&e).as_deref() == Some("org.freedesktop.DBus.Error.UnknownMethod") {
                ask_for_login_once();
            }
            false
        }
    }
}

/// Tells the helper to report clipboard changes (or to stop). False without a helper that knows how.
pub fn watch_clipboard(on: bool) -> bool {
    clipboard_call("WatchClipboard", &(on,).to_variant())
}

/// Runs `f` each time the helper says the clipboard changed. The signal carries no content: see `clipboard`.
pub fn on_clipboard_changed(f: impl Fn() + 'static) {
    let Some(bus) = bus() else { return };
    #[allow(deprecated)] // the id is kept for the whole run; Capio never unsubscribes
    let id = bus.signal_subscribe(
        Some(NAME),
        Some(IFACE),
        Some("ClipboardChanged"),
        Some(PATH),
        None,
        gio::DBusSignalFlags::NONE,
        move |_, _, _, _, _, _| f(),
    );
    std::mem::forget(id);
}

/// What is on the clipboard now: ("text", the text, app), ("image", "", app) with the PNG written to `image`,
/// ("secret", "", app) for a password when `skip_secrets`, or ("none", "", ""). None without the helper.
pub async fn clipboard(image: &std::path::Path, skip_secrets: bool) -> Option<(String, String, String)> {
    let bus = bus().filter(|_| available())?;
    let args = (image.to_string_lossy().to_string(), skip_secrets).to_variant();
    bus.call_future(Some(NAME), PATH, IFACE, "Clipboard", Some(&args), None, gio::DBusCallFlags::NONE, CLIPBOARD_MS)
        .await
        .map_err(|e| eprintln!("capio: helper Clipboard: {e}"))
        .ok()?
        .get::<(String, String, String)>()
}

/// Types the paste keys into the app that gets the keyboard back after Capio's list closes.
pub fn paste() -> bool {
    clipboard_call("Paste", &().to_variant())
}

/// The shell reads a large screenshot from disk before it answers.
const CLIPBOARD_MS: i32 = 3_000;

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

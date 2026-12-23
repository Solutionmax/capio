//! Talks to the Capio helper in the top bar (a GNOME Shell extension, `helper/` in this repo).
//! Wayland lets no app place its own windows or keep them on top; the helper does that for Capio, plus the
//! window under the mouse, click rings and the top bar button. Without the helper every call is a no-op and
//! windows land where Ubuntu puts them. OWNER: main (me).
use crate::core::geometry::Rect;
use crate::library::SourceApp;
use gtk::gio;
use gtk::glib;
use gtk::prelude::*;
use std::cell::Cell;

pub mod watch;

const NAME: &str = "net.solutionmax.CapioHelper";
const PATH: &str = "/net/solutionmax/CapioHelper";
const IFACE: &str = "net.solutionmax.CapioHelper";
const TIMEOUT_MS: i32 = 800;

thread_local! {
    static CHECKED: Cell<Option<(bool, std::time::Instant)>> = const { Cell::new(None) };
    /// What the helper on the bus says its version is, until it leaves.
    static RUNS: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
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
            RUNS.take();
            f();
        },
        |_, _| {
            CHECKED.with(|c| c.set(Some((false, std::time::Instant::now()))));
            RUNS.take();
        },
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

/// Where a window is, in global logical pixels, without its shadow.
pub fn frame(window: &impl IsA<gtk::Window>) -> Option<Rect> {
    let title = window.upcast_ref::<gtk::Window>().title()?;
    let (found, x, y, w, h) = call("Frame", Some(&(title.as_str(),).to_variant()))?.get::<(bool, i32, i32, i32, i32)>()?;
    found.then(|| Rect::new(x.into(), y.into(), w.into(), h.into()))
}

/// Whether GNOME shows this window: it gives one a place of its own at that moment, and it has no width before it.
/// Yes without a helper that can tell.
fn is_shown(title: &str) -> bool {
    let frame = call("Frame", Some(&(title,).to_variant())).and_then(|v| v.get::<(bool, i32, i32, i32, i32)>());
    frame.is_none_or(|(found, _, _, w, _)| found && w > 0)
}

/// Puts a tagged window at (x, y) in global logical pixels and keeps it on top. `placed` runs once GNOME shows it there (or
/// where Ubuntu puts it, without the helper), and can make it visible.
pub fn place_then(window: &gtk::Window, x: i32, y: i32, placed: impl FnOnce() + 'static) {
    const EVERY: std::time::Duration = std::time::Duration::from_millis(16);
    const TRIES: u32 = 200;
    if !available() {
        glib::idle_add_local_once(placed);
        return;
    }
    let (window, tries, placed) = (window.downgrade(), Cell::new(0), Cell::new(Some(placed)));
    // After GTK's own work: the question takes GNOME a frame to answer, and the window must get drawn meanwhile.
    glib::timeout_add_local_full(EVERY, glib::Priority::DEFAULT_IDLE, move || {
        let Some(title) = window.upgrade().and_then(|w| w.title()) else { return glib::ControlFlow::Break };
        tries.set(tries.get() + 1);
        if !is_shown(&title) && tries.get() < TRIES {
            return glib::ControlFlow::Continue;
        }
        call("Place", Some(&(title.as_str(), x, y, true).to_variant()));
        if let Some(f) = placed.take() {
            f();
        }
        glib::ControlFlow::Break
    });
}

/// Only `reach` of a window takes clicks, the rest lets them through. Now and a few times after: GTK takes it back.
pub fn set_reach(window: &gtk::Window, reach: gtk::cairo::RectangleInt) {
    let tell = move |w: &gtk::Window| {
        if let Some(s) = w.surface() {
            s.set_input_region(Some(&gtk::cairo::Region::create_rectangle(&reach)));
        }
    };
    tell(window);
    let frames = Cell::new(0);
    window.add_tick_callback(move |w, _| {
        tell(w);
        w.queue_draw();
        frames.set(frames.get() + 1);
        if frames.get() < 4 { glib::ControlFlow::Continue } else { glib::ControlFlow::Break }
    });
}

/// GNOME remembers which window is under the mouse, also when that window (`changed`) starts or stops to let clicks through.
/// Another one that comes and goes makes it look again, once GNOME heard of the change: that goes along with a frame.
pub fn look_again_under_the_mouse(changed: &gtk::Window) {
    if !available() {
        return;
    }
    let frames = Cell::new(0);
    changed.add_tick_callback(move |_, _| {
        frames.set(frames.get() + 1);
        if frames.get() < 3 {
            return glib::ControlFlow::Continue;
        }
        let speck = crate::record::windows::overlay_window("overlay-flight-speck");
        speck.set_default_size(1, 1);
        let gone = speck.clone();
        present_at(&speck, 0, 0, gtk::cairo::RectangleInt::new(0, 0, 0, 0), move || gone.destroy());
        glib::ControlFlow::Break
    });
}

/// Shows a tagged window at (x, y) and keeps it on top. Only `reach` of it takes clicks, the rest lets them through.
/// `then` runs once it is there, or at once without the helper.
pub fn present_at(window: &gtk::Window, x: i32, y: i32, reach: gtk::cairo::RectangleInt, then: impl FnOnce() + 'static) {
    // Before it is on the screen: GNOME remembers what was under the mouse.
    WidgetExt::realize(window);
    set_reach(window, reach);
    window.present();
    let (window, tries, then) = (window.downgrade(), Cell::new(0), Cell::new(Some(then)));
    let done = Cell::new(!available());
    glib::timeout_add_local(std::time::Duration::from_millis(16), move || {
        let Some(title) = window.upgrade().and_then(|w| w.title()) else { return glib::ControlFlow::Break };
        let place = || call("Place", Some(&(title.as_str(), x, y, true).to_variant())).and_then(|v| v.get::<(bool,)>());
        tries.set(tries.get() + 1);
        if done.get() {
            // At least one frame later, so it is really there. And once more, for when GNOME gave it a place of its own.
            if available() && !is_shown(&title) && tries.get() <= 60 {
                return glib::ControlFlow::Continue;
            }
            place();
            if let Some(f) = then.take() {
                f();
            }
            return glib::ControlFlow::Break;
        }
        let placed = place();
        done.set(placed.is_none_or(|(b,)| b) || tries.get() > 60);
        glib::ControlFlow::Continue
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
    // Until it has had it for a moment: another window of ours that leaves just then hands the keyboard on. And once more at
    // the end: GNOME forgets to put a window on top when another one goes at that very moment, so it had the keyboard but
    // stood under the app.
    let (tries, has) = (Cell::new(0u32), Cell::new(0u32));
    glib::timeout_add_local(std::time::Duration::from_millis(40), move || {
        tries.set(tries.get() + 1);
        has.set(if window.is_active() { has.get() + 1 } else { 0 });
        let Some(title) = window.title().filter(|_| has.get() < 4 && tries.get() < 25) else { return glib::ControlFlow::Break };
        if matches!(has.get(), 0 | 3) && call("Focus", Some(&(title.as_str(),).to_variant())).is_none() {
            return glib::ControlFlow::Break;
        }
        glib::ControlFlow::Continue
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

/// The topmost window at a point, never one of Capio's, and the app it belongs to. None over the desktop, and with a
/// helper from before 1.0.
pub fn window_at(x: f64, y: f64) -> Option<(Rect, SourceApp)> {
    if !has(PAGE_SINCE) {
        return None;
    }
    let v = call("WindowAt", Some(&(x.round() as i32, y.round() as i32).to_variant()))?;
    let (found, x, y, w, h, name, id) = v.get::<(bool, i32, i32, i32, i32, String, String)>()?;
    found.then(|| (Rect::new(x.into(), y.into(), w.into(), h.into()), SourceApp { name, id }))
}

/// Turns the wheel over a point, `points` down (up when negative), and puts the mouse back where the user has it.
pub async fn scroll_at(x: i32, y: i32, points: f64) -> bool {
    answered("ScrollAt", (x, y, points).to_variant()).await
}

/// `area` as a PNG in Capio's runtime folder, without any of Capio's panels in it.
pub async fn screenshot_area(path: &std::path::Path, area: &Rect) -> bool {
    let (x, y, w, h) = (area.x as i32, area.y as i32, area.w as i32, area.h as i32);
    answered("ScreenshotArea", (path.to_string_lossy().as_ref(), x, y, w, h).to_variant()).await
}

/// A call that takes the shell a moment and has no answer but that it worked.
async fn answered(method: &str, args: glib::Variant) -> bool {
    let Some(bus) = bus().filter(|_| available()) else { return false };
    let flags = gio::DBusCallFlags::NONE;
    let reply = bus.call_future(Some(NAME), PATH, IFACE, method, Some(&args), None, flags, SCREENSHOT_MS).await;
    reply.map_err(|e| eprintln!("capio: helper {method}: {e}")).is_ok()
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

/// The top bar icon closes round its dot for a moment, in the accent ("#5B5CF0"): a capture landed.
pub fn captured() {
    if has(PAGE_SINCE) {
        call("Captured", Some(&(crate::core::look::hex_text(crate::ui::style::accent().shades().lit),).to_variant()));
    }
}

/// A dot on the top bar icon while an update waits.
pub fn set_update(waits: bool) {
    if has(PAGE_SINCE) {
        let accent = crate::core::look::hex_text(crate::ui::style::accent().shades().lit);
        call("SetUpdate", Some(&(waits, accent).to_variant()));
    }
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

/// The first helper that scrolls a page, takes a picture of an area, and moves the top bar icon.
const PAGE_SINCE: &str = "1.0.0";

/// The first helper that knows the shortcuts of 1.1, takes a picture at every click, and tells which shortcuts are pressed.
const GUIDE_SINCE: &str = "1.1.0";

/// Whether the helper that runs now is this version or newer. GNOME loads a new one only at the next login.
fn has(since: &str) -> bool {
    // Asked once: the pointer over a window needs it for every step.
    let version = RUNS.with_borrow(Clone::clone).filter(|_| available());
    let version = version.or_else(|| call("Version", None).and_then(|v| v.get::<(String,)>()).map(|(v,)| v));
    RUNS.set(version.clone());
    version.is_some_and(|v| !crate::core::updater::is_newer(since, &v))
}

/// Whether full page works now; says what to do when it does not.
pub fn can_scroll() -> bool {
    has_or_tells(PAGE_SINCE, "Full page", "Only Ubuntu with GNOME lets Capio scroll a page.")
}

/// Whether a step guide can be made now; says what to do when it cannot.
pub fn can_guide() -> bool {
    has_or_tells(GUIDE_SINCE, "The step guide", "Only Ubuntu with GNOME lets Capio see where you click.")
}

fn has_or_tells(since: &str, what: &str, why: &str) -> bool {
    if has(since) {
        return true;
    }
    if std::path::Path::new("/usr/share/gnome-shell/extensions").join(crate::HELPER_UUID).exists() {
        crate::ui::toast::show_info(
            "Log out and back in once",
            &format!("{what} needs the new Capio helper in the top bar. Ubuntu starts it at your next login."),
        );
    } else {
        crate::ui::toast::show_error(&format!("{what} needs the Capio helper"), why);
    }
    false
}

/// True when the overlay may go see through over the live screen (the ready step of a recording). An older
/// helper, or none, would show black there on a real graphics card: GNOME hands a fullscreen window straight
/// to the screen. Then the overlay keeps the frozen picture.
pub fn shows_live() -> bool {
    let live = has(LIVE_SINCE);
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

/// The screen with this point on it, without the top bar and the dock. None with a helper from before 1.0.
pub fn work_area(x: i32, y: i32) -> Option<Rect> {
    let (x, y, w, h) = call("WorkArea", Some(&(x, y).to_variant()))?.get::<(i32, i32, i32, i32)>()?;
    Some(Rect { x: x.into(), y: y.into(), w: w.into(), h: h.into() })
}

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
    let refused = answer.map(|(r,)| r.into_iter().filter(|(name, ok)| !ok && is_known(name)).map(|(name, _)| name).collect()).unwrap_or_default();
    REFUSED.with(|r| *r.borrow_mut() = refused);
}

/// Whether the helper that runs now has this action at all: an older one refuses what it does not know, and that is no clash.
fn is_known(action: &str) -> bool {
    match action {
        "full-page" => has(PAGE_SINCE),
        "text" | "again" | "guide" => has(GUIDE_SINCE),
        _ => true,
    }
}

/// True when the last hand over could not grab this action's shortcut.
pub fn shortcut_refused(action: &str) -> bool {
    REFUSED.with(|r| r.borrow().iter().any(|name| name == action))
}

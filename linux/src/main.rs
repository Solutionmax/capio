//! Capio for Ubuntu: one program in the background, with an icon in the top bar.
//! Actions come from the top bar (helper button or tray icon), the shortcuts (through the helper) and the
//! command line (`capio --area`), all as GApplication actions on net.solutionmax.capio.
mod capture;
mod clips;
mod core;
mod helper;
mod library;
mod prefs;
mod record;
mod tray;
mod ui;

use gtk::gio;
use gtk::glib;
use gtk::prelude::*;

pub const APP_ID: &str = "net.solutionmax.capio";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Every action Capio answers to. Shortcut actions first, in the order of Settings.
const ACTIONS: [&str; 17] = [
    "area", "quick", "window", "again", "full-page", "text", "guide", "screencast", "gif", "history", "settings", "check-updates", "open-folder", "stop",
    "quit", "clipboard", "guide-escape",
];

/// Test entry points, only with CAPIO_DEBUG set: record a fixed area without the overlay, or take the full page in
/// CAPIO_DEBUG="x,y,w,h".
const DEBUG_ACTIONS: [&str; 3] = ["debug-record", "debug-gif", "debug-page"];

fn main() -> glib::ExitCode {
    if std::env::args().any(|a| a == "--version") {
        println!("Capio {VERSION}");
        return glib::ExitCode::SUCCESS;
    }
    // Every window, also one opened without the GtkApplication, reports Capio's id: the dock shows the Capio icon.
    glib::set_prgname(Some(APP_ID));
    gst::init().expect("GStreamer");
    let app = gtk::Application::builder()
        .application_id(APP_ID)
        .flags(gio::ApplicationFlags::HANDLES_COMMAND_LINE)
        .build();
    app.connect_startup(startup);
    app.connect_command_line(|app, cmd| {
        let args: Vec<String> = cmd.arguments().iter().map(|a| a.to_string_lossy().into_owned()).collect();
        if let Some(action) = action_from_args(&args) {
            app.activate_action(action, None);
        }
        glib::ExitCode::SUCCESS
    });
    app.connect_activate(|_| {});
    // Every window goes while all is still there to answer its last signals; left to the end of the process they panic.
    app.connect_shutdown(|_| {
        for w in gtk::Window::list_toplevels().into_iter().filter_map(|w| w.downcast::<gtk::Window>().ok()) {
            w.destroy();
        }
    });
    app.run()
}

/// `capio --area` → "area". Nothing (or --background) means just run in the background.
fn action_from_args(args: &[String]) -> Option<&'static str> {
    args.iter().skip(1).find_map(|a| {
        let name = a.strip_prefix("--")?;
        ACTIONS.iter().copied().find(|x| *x == name)
    })
}

fn startup(app: &gtk::Application) {
    std::mem::forget(app.hold()); // a menu bar app: runs until Quit
    ui::style::load();
    let debug = std::env::var_os("CAPIO_DEBUG").is_some();
    for name in ACTIONS.iter().chain(if debug { DEBUG_ACTIONS.iter() } else { [].iter() }).copied() {
        let action = gio::SimpleAction::new(name, None);
        let app_weak = app.downgrade();
        action.connect_activate(move |_, _| {
            if let Some(app) = app_weak.upgrade() {
                run(&app, name);
            }
        });
        app.add_action(&action);
    }
    capture::frozen::restore_event_sounds();
    quit_when_told();
    first_run();
    library::start();
    clips::start();
    ui::update::start();
    helper::on_appear(push_shortcuts);
    prefs::connect_changed(push_changed_shortcuts);
    tray::start(app);
}

/// A 640 x 400 area in the middle of the first monitor, recorded with the saved options.
fn debug_record(kind: core::history::CaptureKind) {
    let Some(monitor) = gtk::gdk::Display::default()
        .and_then(|d| d.monitors().item(0))
        .and_then(|m| m.downcast::<gtk::gdk::Monitor>().ok())
    else {
        return;
    };
    let g = monitor.geometry();
    let rect = core::geometry::Rect {
        x: f64::from(g.width() - 640) / 2.0,
        y: f64::from(g.height() - 400) / 2.0,
        w: 640.0,
        h: 400.0,
    };
    let options = core::recording_choices::RecordingOptions::from_prefs(&prefs::get());
    record::start(record::Request { kind, monitor, rect, options, camera: None, cover: Box::new(|| {}) });
}

/// The page under a fixed area; how every step went goes to the log.
fn debug_page() {
    let n: Vec<f64> = std::env::var("CAPIO_DEBUG").unwrap_or_default().split(',').filter_map(|v| v.parse().ok()).collect();
    let Some((monitor, frame)) = capture::frozen::monitors().into_iter().next().filter(|_| n.len() == 4) else { return };
    let area = core::geometry::Rect::new(n[0], n[1], n[2], n[3]);
    let app = helper::window_at(area.mid_x(), area.mid_y()).map(|(_, app)| app);
    eprintln!("capio: page of {app:?}");
    let start = std::time::Instant::now();
    capture::page::start(capture::page::Request { monitor, frame, area, app }, move |steps| {
        eprintln!("capio: page took {:.1} s: {}", start.elapsed().as_secs_f64(), steps.join(", "));
    });
}

pub(crate) const HELPER_UUID: &str = "capio@solutionmax.net";

/// First start after installing: open at login (like the Mac app), and turn the top bar helper on for this user.
/// GNOME loads a newly enabled system extension at the next sign in.
fn first_run() {
    if !prefs::config_dir().join("settings.json").exists() {
        prefs::set_open_at_login(true);
        prefs::set(|_| {});
    }
    enable_helper();
}

fn enable_helper() {
    let installed = std::path::Path::new("/usr/share/gnome-shell/extensions").join(HELPER_UUID).exists();
    let schema = gio::SettingsSchemaSource::default().and_then(|s| s.lookup("org.gnome.shell", true));
    if !installed || schema.is_none() || helper::available() {
        return;
    }
    let shell = gio::Settings::new("org.gnome.shell");
    let enabled: Vec<String> = shell.strv("enabled-extensions").iter().map(|s| s.to_string()).collect();
    let disabled: Vec<String> = shell.strv("disabled-extensions").iter().map(|s| s.to_string()).collect();
    if !enabled.iter().any(|u| u == HELPER_UUID) {
        let list: Vec<&str> = enabled.iter().map(String::as_str).chain([HELPER_UUID]).collect();
        let _ = shell.set_strv("enabled-extensions", list);
    }
    if disabled.iter().any(|u| u == HELPER_UUID) {
        let list: Vec<&str> = disabled.iter().map(String::as_str).filter(|u| *u != HELPER_UUID).collect();
        let _ = shell.set_strv("disabled-extensions", list);
    }
}

fn run(app: &gtk::Application, action: &str) {
    if std::env::var_os("CAPIO_DEBUG").is_some() {
        eprintln!("capio: action {action}");
    }
    if QUITTING.get() {
        return;
    }
    // While it counts your clicks nothing else starts; the same keys end it.
    if ui::guide::is_running() && !matches!(action, "quit" | "stop") {
        match action {
            "guide" => ui::guide::finish(),
            "guide-escape" => ui::guide::escape(),
            _ => {}
        }
        return;
    }
    // What Capio has on the screen would be in the picture; what is asked for goes on once that is gone.
    let captures = matches!(action, "area" | "quick" | "window" | "again" | "full-page" | "text" | "guide" | "screencast" | "gif") && !record::is_recording();
    if captures {
        let (app, again) = (app.clone(), action.to_string());
        if ui::shelf::clear(move || run(&app, &again)) || !ui::guide::leave() {
            return;
        }
    }
    match action {
        "debug-record" => debug_record(core::history::CaptureKind::Screencast),
        "debug-gif" => debug_record(core::history::CaptureKind::Gif),
        "debug-page" => debug_page(),
        "area" => capture::start(capture::Mode::Capture, false),
        "quick" => capture::start(capture::Mode::Capture, true),
        "window" => capture::capture_window(),
        "full-page" => capture::start(capture::Mode::FullPage, false),
        "text" => capture::more::grab_text(),
        "again" => capture::more::same_area(),
        "guide" if !capture::is_busy() => ui::guide::start(),
        "guide" | "guide-escape" => {}
        // Same shortcut again stops, like on the Mac.
        "screencast" | "gif" if record::is_recording() => record::stop(),
        "screencast" => capture::start(capture::Mode::Screencast, false),
        "gif" => capture::start(capture::Mode::Gif, false),
        "stop" => record::stop(),
        "history" => ui::shelf::toggle(),
        "clipboard" => ui::clip_panel::toggle(),
        "settings" => ui::settings_window::show(None),
        "check-updates" => ui::update::check_now(),
        "open-folder" => open_folder(),
        "quit" => quit(false),
        other => eprintln!("capio: unknown action {other}"),
    }
}

/// Quits once nothing is lost by it: marks in the large view are asked about, a recording and a full page are finished and
/// saved, a link or a cut gets a minute, a delete that waits for Undo is done. `is_told`: by the system, where nobody can answer a question.
pub(crate) fn quit(is_told: bool) {
    /// Making a GIF of a long recording takes minutes; a server that does not answer is not worth more than this.
    const SAVE_SECS: u64 = 300;
    const WORK_SECS: u64 = 60;
    const DELETE_SECS: u64 = 10;
    if is_told {
        ui::look::keep();
        ui::guide::keep();
    }
    if !ui::look::leave() || !ui::guide::leave() || QUITTING.replace(true) {
        return;
    }
    let Some(app) = gio::Application::default() else { return };
    ui::shelf::flush();
    capture::page::finish_for_quit();
    let records = record::finish_for_quit();
    if records {
        ui::toast::working("Saving your recording…");
    }
    let start = std::time::Instant::now();
    let is_done = move || {
        let waited = start.elapsed().as_secs();
        let saves = (records && record::is_recording()) || capture::page::is_running() || library::is_saving();
        !(saves && waited < SAVE_SECS || library::is_working() && waited < WORK_SECS || library::is_deleting() && waited < DELETE_SECS)
    };
    if is_done() {
        app.quit();
        return;
    }
    if !records {
        ui::toast::working("Finishing up…");
    }
    glib::timeout_add_local(std::time::Duration::from_millis(100), move || {
        if !is_done() {
            return glib::ControlFlow::Continue;
        }
        app.quit();
        glib::ControlFlow::Break
    });
}

/// Logging out and `kill` end Capio the same way as Quit.
fn quit_when_told() {
    const HANGUP: i32 = 1;
    const INTERRUPT: i32 = 2;
    const TERMINATE: i32 = 15;
    for signal in [HANGUP, INTERRUPT, TERMINATE] {
        glib_unix::unix_signal_add_local(signal, || {
            quit(true);
            glib::ControlFlow::Continue
        });
    }
}

fn open_folder() {
    let folder = prefs::folder();
    if let Err(e) = std::fs::create_dir_all(&folder) {
        eprintln!("capio: {e}");
    }
    let uri = gio::File::for_path(&folder).uri();
    if let Err(e) = gio::AppInfo::launch_default_for_uri(&uri, gio::AppLaunchContext::NONE) {
        eprintln!("capio: open folder: {e}");
    }
}

/// The helper owns the global shortcuts; it gets the current set at start and after every change.
pub(crate) fn shortcut_pairs() -> Vec<(String, String)> {
    let clips = prefs::get().clip_on;
    prefs::DEFAULT_SHORTCUTS
        .iter()
        // Without the clipboard history its keys stay free for other apps.
        .map(|(a, _)| (a.to_string(), if *a == "clipboard" && !clips { String::new() } else { prefs::shortcut(a) }))
        // Esc, also when another app has the keyboard, for as long as a guide watches the clicks there.
        .chain(ui::guide::wants_escape().then(|| ("guide-escape".into(), "Escape".into())))
        .collect()
}

thread_local! {
    static QUITTING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// What the helper was last given: other settings change far more often than the shortcuts.
    static PUSHED_SHORTCUTS: std::cell::RefCell<Vec<(String, String)>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// All shortcuts to the helper (it just appeared, or they changed).
fn push_shortcuts() {
    let pairs = shortcut_pairs();
    helper::set_shortcuts(&pairs);
    PUSHED_SHORTCUTS.with(|p| *p.borrow_mut() = pairs);
}

pub(crate) fn push_changed_shortcuts() {
    if PUSHED_SHORTCUTS.with(|p| *p.borrow() != shortcut_pairs()) {
        push_shortcuts();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_line_flags_map_to_actions() {
        let args = |s: &[&str]| s.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert_eq!(action_from_args(&args(&["capio", "--area"])), Some("area"));
        assert_eq!(action_from_args(&args(&["capio", "--background"])), None);
        assert_eq!(action_from_args(&args(&["capio", "--rm-rf"])), None);
        assert_eq!(action_from_args(&args(&["capio"])), None);
    }
}

//! Mirrors Capio/Updates.swift: looks for a new Capio when the app starts and once a day, and walks the user through
//! installing it. The window is in update_view.rs.
//! Installing runs `pkexec /usr/lib/capio/install-update` on the verified .deb (Ubuntu asks for the password), then a new Capio
//! starts once this one is gone. When Ubuntu does not install it, the old version simply keeps running.
use crate::core::updater::{self, UpdateFailure, UpdateInfo};
use crate::core::update_notes::short;
use crate::ui::clear_window::at_quit;
use crate::ui::update_view::UpdateView;
use crate::ui::{background, toast};
use crate::{VERSION, prefs};
use chrono::{Local, Utc};
use gtk::gio;
use gtk::glib;
use gtk::prelude::*;
use std::cell::RefCell;
use std::os::unix::process::CommandExt;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

const FIRST_CHECK_SECS: u32 = 10;
const TICK_SECS: u32 = 300;
const DAY_SECS: i64 = 86_400;
const RETRY: Duration = Duration::from_secs(3_600);
const BUSY_WAIT_SECS: u32 = 5;

#[derive(Clone, Debug, PartialEq)]
pub enum Phase {
    Checking,
    Available(UpdateInfo),
    Downloading(UpdateInfo, f64),
    Ready(UpdateInfo),
    Installing(UpdateInfo),
    UpToDate,
    Failed(String, String),
}

struct State {
    phase: Phase,
    view: Option<Rc<UpdateView>>,
    found: Option<UpdateInfo>,
    prepared: Option<(UpdateInfo, updater::Verified)>,
    cancel: Option<Arc<AtomicBool>>,
    install_on_quit: bool,
    started: Instant,
    next_try: Instant,
    first: bool,
    watchers: Vec<Rc<dyn Fn() -> glib::ControlFlow>>,
}

impl Default for State {
    fn default() -> Self {
        State {
            phase: Phase::Checking,
            view: None,
            found: None,
            prepared: None,
            cancel: None,
            install_on_quit: false,
            started: Instant::now(),
            next_try: Instant::now(),
            first: true,
            watchers: Vec::new(),
        }
    }
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

fn with<T>(f: impl FnOnce(&mut State) -> T) -> T {
    STATE.with(|s| f(&mut s.borrow_mut()))
}

/// True while the user selects an area, records or draws, or while something is being saved; nothing pops up or restarts then.
fn is_busy() -> bool {
    crate::record::is_recording() || crate::capture::is_busy() || crate::library::is_busy() || crate::ui::look::has_unsaved() || crate::ui::guide::is_busy()
}

fn window_open() -> bool {
    with(|s| s.view.as_ref().is_some_and(|v| v.window().is_visible()))
}

/// Starts the check at launch and once a day (when Settings allow it).
pub fn start() {
    if std::env::args().any(|a| a == "--updated") {
        toast::show_updated(VERSION);
    }
    if let Some(app) = gio::Application::default() {
        app.connect_shutdown(|_| install_when_quitting());
    }
    glib::timeout_add_seconds_local_once(FIRST_CHECK_SECS, || {
        tick();
        glib::timeout_add_seconds_local(TICK_SECS, || {
            tick();
            glib::ControlFlow::Continue
        });
    });
}

fn tick() {
    let last = prefs::get().last_update_check;
    let day_old = last.is_none_or(|t| (Utc::now() - t).num_seconds() >= DAY_SECS);
    let (first, waiting, idle) =
        with(|s| (s.first, Instant::now() < s.next_try, s.cancel.is_none() && s.prepared.is_none()));
    // Nothing new is looked for while a download runs or a checked update waits to be installed.
    if (first || day_old) && prefs::get().auto_check && !waiting && idle && !window_open() && !is_busy() {
        with(|s| s.first = false);
        check(false);
    }
}

/// Check now, from the menu or Settings; tells the result even when up to date.
pub fn check_now() {
    if let Some((info, _)) = with(|s| s.prepared.clone()) {
        show(Phase::Ready(info));
        return;
    }
    // A download is under way, also one that started by itself: show that one.
    let downloading = with(|s| s.cancel.is_some() && matches!(s.phase, Phase::Downloading(..)));
    if downloading {
        let phase = with(|s| s.phase.clone());
        show(phase);
        return;
    }
    show(Phase::Checking);
    check(true);
}

fn check(manual: bool) {
    let done = background::spawn(|| updater::check(VERSION));
    glib::spawn_future_local(async move {
        let result = done.recv().await.unwrap_or(Err(UpdateFailure::Unavailable));
        match result {
            Ok(info) => {
                prefs::set(|p| p.last_update_check = Some(Utc::now()));
                with(|s| s.found = info.clone());
                changed();
                let Some(info) = info else {
                    if manual {
                        show(Phase::UpToDate);
                    }
                    return;
                };
                if manual {
                    show(Phase::Available(info));
                } else if prefs::get().skipped_version.as_deref() != Some(info.version.as_str()) {
                    if prefs::get().auto_install { download(info, true) } else { show(Phase::Available(info)) }
                }
            }
            Err(e) => {
                with(|s| s.next_try = Instant::now() + RETRY);
                eprintln!("capio: update check failed: {e}");
                if manual {
                    show(Phase::Failed("Could not check for updates".into(), e.to_string()));
                }
            }
        }
    });
}

// ---- Buttons ----

pub fn install() {
    if let Phase::Available(info) = with(|s| s.phase.clone()) {
        download(info, false);
    }
}

pub fn skip() {
    if let Phase::Available(info) = with(|s| s.phase.clone()) {
        prefs::set(|p| p.skipped_version = Some(info.version.clone()));
        toast::show_info(&format!("Version {} skipped", short(&info.version)), "It stays in Settings, Updates");
    }
    close();
}

pub fn close() {
    if let Some(v) = with(|s| s.view.clone()) {
        v.window().close();
    }
}

pub fn cancel_download() {
    if let Some(c) = with(|s| s.cancel.take()) {
        c.store(true, Ordering::Relaxed);
    }
    close();
}

pub fn install_on_quit() {
    with(|s| s.install_on_quit = true);
    close();
}

/// Install on Quit: Ubuntu installs once Capio is gone, and Capio stays closed.
fn install_when_quitting() {
    let Some((_, update)) = with(|s| if s.install_on_quit { s.prepared.take() } else { None }) else { return };
    let command = updater::install_command(&update);
    // pkexec goes when the program that started it does: a shell stays with it.
    let shell = std::process::Command::new("sh").args(["-c", "\"$@\"; exit $?", "sh"]).args(&command).process_group(0).spawn();
    if let Err(e) = shell {
        eprintln!("capio: install on quit: {e}");
    }
}

/// Installs the verified package, then a new Capio starts once this one has quit.
pub fn relaunch() {
    if is_busy() {
        toast::show_info("Capio is still busy", "Restart it once your capture is saved.");
        return;
    }
    let Some((info, update)) = with(|s| s.prepared.take()) else { return };
    show(Phase::Installing(info.clone()));
    let command = updater::install_command(&update);
    let done = background::spawn(move || {
        std::process::Command::new(&command[0]).args(&command[1..]).status().map(|s| s.success()).unwrap_or(false)
    });
    glib::spawn_future_local(async move {
        if !done.recv().await.unwrap_or(false) {
            // Asked again later: the verified file is still there.
            with(|s| s.prepared = Some((info, update)));
            changed();
            show(Phase::Failed("The update could not be installed".into(), UpdateFailure::NotInstalled.to_string()));
            return;
        }
        // Something may have been started while Ubuntu asked for the password.
        while is_busy() {
            glib::timeout_future_seconds(1).await;
        }
        let pid = std::process::id();
        let script = format!("while kill -0 {pid} 2>/dev/null; do sleep 0.2; done; exec /usr/bin/capio --updated");
        if let Err(e) = std::process::Command::new("sh").args(["-c", &script]).spawn() {
            eprintln!("capio: restart after update: {e}");
        }
        crate::quit(false);
    });
}

// ---- Download ----

fn download(info: UpdateInfo, silent: bool) {
    if with(|s| s.cancel.is_some() || s.prepared.is_some()) {
        return;
    }
    let cancel = Arc::new(AtomicBool::new(false));
    with(|s| {
        s.started = Instant::now();
        s.cancel = Some(cancel.clone());
    });
    if silent {
        with(|s| s.phase = Phase::Downloading(info.clone(), 0.0));
    } else {
        show(Phase::Downloading(info.clone(), 0.0));
    }
    let (progress_in, progress_out) = async_channel::unbounded::<f64>();
    let wanted = info.clone();
    let stop = cancel.clone();
    let done = background::spawn(move || {
        let folder = updater::new_download_folder().map_err(|_| UpdateFailure::Unavailable)?;
        updater::download(&wanted, &folder, &|f| { let _ = progress_in.try_send(f); }, &stop)
    });
    let shown = info.clone();
    glib::spawn_future_local(async move {
        while let Ok(f) = progress_out.recv().await {
            let current = with(|s| matches!(&s.phase, Phase::Downloading(i, _) if *i == shown));
            if current {
                with(|s| s.phase = Phase::Downloading(shown.clone(), f));
                render();
            }
        }
    });
    glib::spawn_future_local(async move {
        let result = done.recv().await.unwrap_or(Err(UpdateFailure::Unavailable));
        // Cancelled meanwhile: whoever cancelled already let go.
        if cancel.load(Ordering::Relaxed) {
            if let Ok(file) = result {
                let _ = file.file.parent().map(std::fs::remove_dir_all);
            }
            return;
        }
        with(|s| s.cancel = None);
        match result {
            Ok(file) => ready(info, file, silent),
            Err(e) => {
                eprintln!("capio: update failed: {e}");
                if !silent || window_open() {
                    show(Phase::Failed("The update could not be installed".into(), e.to_string()));
                }
            }
        }
    });
}

fn ready(info: UpdateInfo, file: updater::Verified, silent: bool) {
    with(|s| s.prepared = Some((info.clone(), file)));
    changed();
    // By itself only when nobody is looking at the window; otherwise the user picks the moment.
    if !silent || window_open() {
        show(Phase::Ready(info));
        return;
    }
    // Never restart under a selection or a recording.
    glib::timeout_add_seconds_local(BUSY_WAIT_SECS, move || {
        if is_busy() {
            return glib::ControlFlow::Continue;
        }
        // The user may have opened the window meanwhile and chosen Install on Quit.
        let still = with(|s| !s.install_on_quit && s.prepared.as_ref().is_some_and(|(i, _)| *i == info));
        if still && !window_open() {
            relaunch();
        }
        glib::ControlFlow::Break
    });
}

/// How long the download that runs now will take, in words.
pub fn time_left_at(fraction: f64) -> String {
    time_left(with(|s| s.started.elapsed().as_secs_f64()), fraction)
}

/// "about 4 seconds" from how fast the download went so far; empty until there is something to go on.
fn time_left(elapsed: f64, fraction: f64) -> String {
    if fraction <= 0.05 || elapsed <= 0.5 {
        return String::new();
    }
    let left = (elapsed * (1.0 - fraction) / fraction).ceil() as i64;
    if left >= 90 {
        format!("about {} minutes", left / 60)
    } else {
        format!("about {} second{}", left.max(1), if left > 1 { "s" } else { "" })
    }
}

// ---- What Settings, the overview and the top bar say ----

/// The version that waits; None when there is none or it was skipped.
pub fn waiting() -> Option<String> {
    let (prepared, found) = with(|s| (s.prepared.as_ref().map(|(i, _)| i.version.clone()), s.found.as_ref().map(|i| i.version.clone())));
    prepared.or_else(|| found.filter(|v| prefs::get().skipped_version.as_ref() != Some(v)))
}

/// The line under the version in Settings.
pub fn status() -> String {
    let (prepared, found) = with(|s| (s.prepared.as_ref().map(|(i, _)| i.version.clone()), s.found.clone()));
    if let Some(v) = prepared {
        return format!("Version {} is ready to install", short(&v));
    }
    if let Some(info) = found {
        return format!("Version {} is there", short(&info.version));
    }
    if updater::release_key().is_none() || updater::feed_url().is_none() {
        return "Updates are not set up for this build".into();
    }
    let Some(checked) = prefs::get().last_update_check else { return "Not checked yet".into() };
    let local = checked.with_timezone(&Local);
    let today = Local::now().date_naive();
    let day = match (today - local.date_naive()).num_days() {
        0 => "today".to_string(),
        1 => "yesterday".to_string(),
        _ => local.format("%-d %b %Y").to_string(),
    };
    format!("You have the newest version. Checked {day} at {}", local.format("%H:%M"))
}

/// Runs `f` when `waiting` or `status` may say something else, until it answers `Break`.
pub fn connect_status(f: impl Fn() -> glib::ControlFlow + 'static) {
    with(|s| s.watchers.push(Rc::new(f)));
}

fn changed() {
    crate::helper::set_update(waiting().is_some());
    let watchers = with(|s| s.watchers.clone());
    let gone: Vec<_> = watchers.into_iter().filter(|f| f().is_break()).collect();
    with(|s| s.watchers.retain(|f| !gone.iter().any(|g| Rc::ptr_eq(f, g))));
}

// ---- Window ----

fn show(next: Phase) {
    with(|s| s.phase = next);
    changed();
    let view = with(|s| s.view.clone()).unwrap_or_else(make_view);
    render();
    view.open();
}

fn render() {
    let (view, phase) = with(|s| (s.view.clone(), s.phase.clone()));
    if let Some(v) = view {
        v.show(&phase);
    }
}

fn make_view() -> Rc<UpdateView> {
    let view = UpdateView::new();
    // Closing during a download is Cancel; everywhere else it is Later.
    view.window().connect_close_request(|_| {
        if matches!(with(|s| s.phase.clone()), Phase::Downloading(..))
            && let Some(c) = with(|s| s.cancel.take())
        {
            c.store(true, Ordering::Relaxed);
        }
        changed();
        glib::Propagation::Proceed
    });
    at_quit(|| {
        if let Some(v) = with(|s| s.view.take()) {
            v.window().destroy();
        }
    });
    with(|s| s.view = Some(view.clone()));
    view
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn download_words() {
        assert_eq!(time_left(1.0, 0.02), "", "too early to say");
        assert_eq!(time_left(2.0, 0.5), "about 2 seconds");
        assert_eq!(time_left(0.6, 0.9), "about 1 second");
        assert_eq!(time_left(60.0, 0.25), "about 3 minutes");
    }
}

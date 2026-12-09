//! Mirrors Capio/Updates.swift: check, popup, verify, install. OWNER: data agent (A).
//! Installing runs `pkexec /usr/lib/capio/install-update` on the verified .deb (Ubuntu asks for the password), then a new Capio
//! starts once this one is gone. When Ubuntu does not install it, the old version simply keeps running.
use crate::core::updater::{self, UpdateFailure, UpdateInfo};
use crate::ui::{background, toast};
use crate::{helper, prefs, VERSION};
use chrono::{Local, Utc};
use gtk::gio;
use gtk::glib;
use gtk::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

const FIRST_CHECK_SECS: u32 = 10;
const TICK_SECS: u32 = 300;
const DAY_SECS: i64 = 86_400;
const RETRY: Duration = Duration::from_secs(3_600);
const BUSY_WAIT_SECS: u32 = 5;
const WIDTH: i32 = 480;

#[derive(Clone, Debug, PartialEq)]
enum Phase {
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
    window: Option<gtk::Window>,
    found: Option<UpdateInfo>,
    prepared: Option<(UpdateInfo, updater::Verified)>,
    cancel: Option<Arc<AtomicBool>>,
    install_on_quit: bool,
    started: Instant,
    next_try: Instant,
    first: bool,
    watchers: Vec<Rc<dyn Fn()>>,
}

impl Default for State {
    fn default() -> Self {
        State {
            phase: Phase::Checking,
            window: None,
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

/// True while the user selects an area or records; nothing pops up or restarts then.
fn is_busy() -> bool {
    crate::record::is_recording() || crate::capture::is_busy()
}

fn window_open() -> bool {
    with(|s| s.window.as_ref().is_some_and(|w| w.is_visible()))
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

fn install() {
    if let Phase::Available(info) = with(|s| s.phase.clone()) {
        download(info, false);
    }
}

fn skip() {
    if let Phase::Available(info) = with(|s| s.phase.clone()) {
        prefs::set(|p| p.skipped_version = Some(info.version));
    }
    close();
}

fn close() {
    if let Some(w) = with(|s| s.window.clone()) {
        w.close();
    }
}

fn cancel_download() {
    if let Some(c) = with(|s| s.cancel.take()) {
        c.store(true, Ordering::Relaxed);
    }
    close();
}

fn install_on_quit() {
    with(|s| s.install_on_quit = true);
    close();
}

/// Install on Quit: Ubuntu installs once Capio is gone, and Capio stays closed.
fn install_when_quitting() {
    let Some((_, update)) = with(|s| if s.install_on_quit { s.prepared.take() } else { None }) else { return };
    let command = updater::install_command(&update);
    if let Err(e) = std::process::Command::new(&command[0]).args(&command[1..]).spawn() {
        eprintln!("capio: install on quit: {e}");
    }
}

/// Installs the verified package, then a new Capio starts once this one has quit.
fn relaunch() {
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
        let pid = std::process::id();
        let script = format!("while kill -0 {pid} 2>/dev/null; do sleep 0.2; done; exec /usr/bin/capio --updated");
        if let Err(e) = std::process::Command::new("sh").args(["-c", &script]).spawn() {
            eprintln!("capio: restart after update: {e}");
        }
        if let Some(app) = gio::Application::default() {
            app.quit();
        }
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

fn megabytes(bytes: u64) -> String {
    format!("{:.1} MB", bytes as f64 / 1_000_000.0)
}

// ---- Status line for Settings ----

/// The line under the version in Settings.
pub fn status() -> String {
    let (prepared, found) = with(|s| (s.prepared.as_ref().map(|(i, _)| i.version.clone()), s.found.clone()));
    if let Some(v) = prepared {
        return format!("Capio {v} is ready to install");
    }
    if let Some(info) = found {
        return format!("Capio {} is available", info.version);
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
    format!("Up to date · checked {day} at {}", local.format("%H:%M"))
}

/// Runs `f` when the status line changes.
pub fn connect_status(f: impl Fn() + 'static) {
    with(|s| s.watchers.push(Rc::new(f)));
}

fn changed() {
    let watchers = with(|s| s.watchers.clone());
    watchers.iter().for_each(|f| f());
}

// ---- Window ----

fn show(next: Phase) {
    with(|s| s.phase = next);
    changed();
    let window = with(|s| s.window.clone()).unwrap_or_else(make_window);
    render();
    window.present();
    helper::focus(&window);
}

fn make_window() -> gtk::Window {
    let w = gtk::Window::builder()
        .title("Software Update")
        .resizable(false)
        .default_width(WIDTH)
        .icon_name("net.solutionmax.capio")
        .hide_on_close(true)
        .build();
    if let Some(app) = gio::Application::default().and_then(|a| a.downcast::<gtk::Application>().ok()) {
        w.set_application(Some(&app));
    }
    // The close button during a download is Cancel; everywhere else it is Remind Me Later.
    w.connect_close_request(|_| {
        if matches!(with(|s| s.phase.clone()), Phase::Downloading(..))
            && let Some(c) = with(|s| s.cancel.take())
        {
            c.store(true, Ordering::Relaxed);
        }
        changed();
        glib::Propagation::Proceed
    });
    with(|s| s.window = Some(w.clone()));
    w
}

fn title(text: &str) -> gtk::Label {
    let l = gtk::Label::builder().label(text).xalign(0.0).wrap(true).build();
    l.add_css_class("title-4");
    l
}

fn text(t: &str) -> gtk::Label {
    let l = gtk::Label::builder().label(t).xalign(0.0).wrap(true).max_width_chars(48).build();
    l.add_css_class("dim-label");
    l
}

fn button(label: &str, run: impl Fn() + 'static, main: bool) -> gtk::Button {
    let b = gtk::Button::with_label(label);
    if main {
        b.add_css_class("suggested-action");
    }
    b.connect_clicked(move |_| run());
    b
}

fn buttons(left: Option<gtk::Button>, right: &[gtk::Button]) -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    row.set_margin_top(4);
    if let Some(l) = left {
        row.append(&l);
    }
    let space = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    space.set_hexpand(true);
    row.append(&space);
    right.iter().for_each(|b| row.append(b));
    row
}

fn render() {
    let Some(window) = with(|s| s.window.clone()) else { return };
    let phase = with(|s| s.phase.clone());
    let outer = gtk::Box::new(gtk::Orientation::Horizontal, 16);
    outer.set_margin_top(20);
    outer.set_margin_bottom(20);
    outer.set_margin_start(20);
    outer.set_margin_end(20);
    let icon = gtk::Image::from_icon_name("net.solutionmax.capio");
    icon.set_pixel_size(56);
    icon.set_valign(gtk::Align::Start);
    outer.append(&icon);
    let col = gtk::Box::new(gtk::Orientation::Vertical, 10);
    col.set_hexpand(true);
    content(&col, &phase);
    outer.append(&col);
    window.set_child(Some(&outer));
    // The main button answers Return.
    let mut child = col.last_child().and_then(|r| r.last_child());
    while let Some(c) = child {
        if c.has_css_class("suggested-action") {
            window.set_default_widget(Some(&c));
            break;
        }
        child = c.prev_sibling();
    }
}

fn content(col: &gtk::Box, phase: &Phase) {
    match phase {
        Phase::Checking => {
            col.append(&title("Checking for updates…"));
            let bar = gtk::ProgressBar::new();
            bar.pulse();
            col.append(&bar);
        }
        Phase::Available(info) => available(col, info),
        Phase::Downloading(info, fraction) => {
            col.append(&title(&format!("Downloading Capio {}", info.version)));
            col.append(&gtk::ProgressBar::builder().fraction(*fraction).build());
            let amount = if info.size > 0 {
                format!("{} of {}", megabytes((info.size as f64 * fraction) as u64), megabytes(info.size))
            } else {
                format!("{} %", (fraction * 100.0) as i32)
            };
            let elapsed = with(|s| s.started.elapsed().as_secs_f64());
            let line = buttons(None, &[]);
            line.prepend(&text(&amount));
            line.append(&text(&time_left(elapsed, *fraction)));
            col.append(&line);
            col.append(&buttons(None, &[button("Cancel", cancel_download, false)]));
        }
        Phase::Ready(info) => {
            col.append(&title(&format!("Capio {} is ready to install", info.version)));
            col.append(&gtk::Label::builder().label("\u{2714} Downloaded\n\u{2714} Signature checked").xalign(0.0).build());
            col.append(&text("Ubuntu asks for your password, puts the new version in place and Capio opens again."));
            col.append(&buttons(
                None,
                &[button("Install on Quit", install_on_quit, false), button("Install and Relaunch", relaunch, true)],
            ));
        }
        Phase::Installing(info) => {
            col.append(&title(&format!("Installing Capio {}", info.version)));
            col.append(&text("Type your password when Ubuntu asks for it. Capio opens again by itself."));
        }
        Phase::UpToDate => {
            col.append(&title("Capio is up to date"));
            col.append(&text(&format!("{VERSION} is the newest version.")));
            col.append(&buttons(None, &[button("OK", close, true)]));
        }
        Phase::Failed(what, why) => {
            col.append(&title(what));
            col.append(&text(why));
            col.append(&buttons(None, &[button("OK", close, true)]));
        }
    }
}

fn available(col: &gtk::Box, info: &UpdateInfo) {
    col.append(&title("A new version of Capio is available"));
    col.append(&text(&format!(
        "Capio {} is out. You have {VERSION}. It takes a few seconds and Capio opens again where you were.",
        info.version
    )));
    col.append(&text(&format!("{} · signed by SolutionMAX", megabytes(info.size))));
    if !info.notes.is_empty() {
        let notes = gtk::Box::new(gtk::Orientation::Vertical, 6);
        notes.add_css_class("card");
        notes.set_margin_top(2);
        let head = gtk::Label::builder().label(format!("What's new in {}", info.version)).xalign(0.0).build();
        head.add_css_class("heading");
        notes.append(&head);
        for n in &info.notes {
            notes.append(&gtk::Label::builder().label(format!("\u{2022} {n}")).xalign(0.0).wrap(true).build());
        }
        let padded = gtk::Frame::builder().child(&notes).build();
        notes.set_margin_top(10);
        notes.set_margin_bottom(10);
        notes.set_margin_start(12);
        notes.set_margin_end(12);
        col.append(&padded);
    }
    let auto = gtk::CheckButton::with_label("Install updates automatically from now on");
    auto.set_active(prefs::get().auto_install);
    auto.connect_toggled(|c| prefs::set(|p| p.auto_install = c.is_active()));
    col.append(&auto);
    col.append(&buttons(
        Some(button("Skip This Version", skip, false)),
        &[button("Remind Me Later", close, false), button("Install Update", install, true)],
    ));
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
        assert_eq!(megabytes(2_100_000), "2.1 MB");
    }
}

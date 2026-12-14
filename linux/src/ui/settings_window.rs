//! Mirrors Capio/SettingsView.swift and PermissionsView.swift: six tabs. OWNER: data agent (A).
//! Panes live in settings_media.rs (Screencasts), settings_sharing.rs, settings_shortcuts.rs and
//! settings_clipboard.rs.
use crate::ui::quality_hints;
use crate::{helper, prefs};
use gtk::gio;
use gtk::glib;
use gtk::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;

const TABS: [(&str, &str, &str); 6] = [
    ("general", "General", "emblem-system-symbolic"),
    ("screenshots", "Screenshots", "camera-photo-symbolic"),
    ("screencasts", "Screencasts", "camera-video-symbolic"),
    ("sharing", "Sharing", "emblem-shared-symbolic"),
    ("shortcuts", "Shortcuts", "input-keyboard-symbolic"),
    ("clipboard", "Clipboard", "edit-paste-symbolic"),
];
const HELPER_DIR: &str = "/usr/share/gnome-shell/extensions/capio@solutionmax.net";

struct Settings {
    window: gtk::Window,
    stack: gtk::Stack,
    buttons: Vec<(&'static str, gtk::ToggleButton)>,
}

thread_local! {
    static SETTINGS: RefCell<Option<Settings>> = const { RefCell::new(None) };
}

const CSS: &str = r#"
.capio-settings .set-tabs { padding: 8px 0 10px; border-bottom: 1px solid alpha(@theme_fg_color, 0.1); }
.capio-settings .set-tabs button { padding: 4px 10px; min-width: 76px; border-radius: 8px; }
.capio-settings .set-tabs button:checked { background: alpha(@capio_accent, 0.14); color: @capio_accent; }
.capio-settings .set-tabs label { font-size: 12px; }
.capio-settings list.set-group { border-radius: 10px; border: 1px solid alpha(@theme_fg_color, 0.13);
  background: @theme_base_color; margin-top: 10px; }
.capio-settings list.set-group > row { padding: 8px 10px; min-height: 30px; }
.capio-settings list.set-group > row:not(:last-child) { border-bottom: 1px solid alpha(@theme_fg_color, 0.09); }
.capio-settings .set-head { font-weight: 700; margin: 16px 2px 0; }
.capio-settings .set-sub { font-size: 11.5px; color: alpha(@theme_fg_color, 0.6); }
.capio-settings .set-foot { font-size: 11.5px; color: alpha(@theme_fg_color, 0.62); margin: 6px 2px 0; }
.capio-settings .set-mono { font-family: monospace; }
.capio-settings .set-ok { color: #22A06B; }
.capio-settings .set-wait { color: #E0A100; }
.capio-settings .set-bad { color: #D92D20; }
.capio-settings .set-warn { color: #D97706; }
.capio-settings .set-key { font-family: monospace; font-weight: 700; min-width: 124px; }
.capio-settings .set-key.listening { box-shadow: inset 0 0 0 2px @capio_accent; font-weight: 400; }
.capio-settings .set-fixed { color: alpha(@theme_fg_color, 0.62); }
"#;

/// Opens Settings, on `tab` ("general", "screenshots", "screencasts", "sharing", "shortcuts", "clipboard") if given.
pub fn show(tab: Option<&str>) {
    let fresh = SETTINGS.with(|s| s.borrow().as_ref().is_none_or(|s| !s.window.is_visible()));
    if fresh {
        // Built again on every opening, so it shows what changed elsewhere (the countdown chip, the folder).
        let first = SETTINGS.with(|s| s.borrow().is_none());
        // First time without a key: start on Sharing, since that is what is missing.
        let initial = tab.unwrap_or(if first && prefs::api_key().is_none() { "sharing" } else { "general" });
        build(initial);
    } else if let Some(tab) = tab {
        select(tab);
    }
    let Some(window) = SETTINGS.with(|s| s.borrow().as_ref().map(|s| s.window.clone())) else { return };
    window.present();
    helper::focus(&window);
}

fn select(tab: &str) {
    SETTINGS.with(|s| {
        let s = s.borrow();
        let Some(s) = s.as_ref() else { return };
        s.buttons.iter().filter(|(n, _)| *n == tab).for_each(|(_, b)| b.set_active(true));
        s.stack.set_visible_child_name(tab);
    });
}

fn build(initial: &str) {
    let old = SETTINGS.with(|s| s.borrow_mut().take());
    if let Some(old) = old {
        old.window.destroy();
    }
    crate::ui::style::add(CSS);
    let window = gtk::Window::builder()
        .title("Capio Settings")
        .default_width(540)
        .default_height(760)
        .icon_name("net.solutionmax.capio")
        .build();
    if let Some(app) = gio::Application::default().and_then(|a| a.downcast::<gtk::Application>().ok()) {
        window.set_application(Some(&app));
    }
    window.add_css_class("capio-settings");
    let header = gtk::HeaderBar::new();
    window.set_titlebar(Some(&header));

    let stack = gtk::Stack::builder().transition_type(gtk::StackTransitionType::Crossfade).vhomogeneous(false).build();
    let tabs = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    tabs.add_css_class("set-tabs");
    tabs.set_halign(gtk::Align::Fill);
    let centred = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    centred.set_halign(gtk::Align::Center);
    centred.set_hexpand(true);
    tabs.append(&centred);
    let mut buttons = Vec::new();
    let mut group: Option<gtk::ToggleButton> = None;
    for (name, title, icon) in TABS {
        let content = gtk::Box::new(gtk::Orientation::Vertical, 3);
        content.append(&gtk::Image::from_icon_name(icon));
        content.append(&gtk::Label::new(Some(title)));
        let b = gtk::ToggleButton::builder().child(&content).has_frame(false).build();
        if let Some(g) = &group {
            b.set_group(Some(g));
        } else {
            group = Some(b.clone());
        }
        let stack_ref = stack.clone();
        b.connect_toggled(move |b| {
            if b.is_active() {
                stack_ref.set_visible_child_name(name);
            }
        });
        centred.append(&b);
        buttons.push((name, b));
        let page = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .child(&pane(name, &window))
            .build();
        stack.add_named(&page, Some(name));
    }
    stack.connect_visible_child_name_notify(|_| crate::ui::settings_shortcuts::stop_listening());
    let body = gtk::Box::new(gtk::Orientation::Vertical, 0);
    body.append(&tabs);
    body.append(&stack);
    window.set_child(Some(&body));
    window.connect_close_request(|_| {
        crate::ui::settings_shortcuts::stop_listening();
        glib::Propagation::Proceed
    });
    SETTINGS.with(|s| *s.borrow_mut() = Some(Settings { window, stack, buttons }));
    select(initial);
}

fn pane(name: &str, window: &gtk::Window) -> gtk::Box {
    match name {
        "screenshots" => screenshots_pane(),
        "screencasts" => crate::ui::settings_media::pane(),
        "sharing" => crate::ui::settings_sharing::pane(),
        "shortcuts" => crate::ui::settings_shortcuts::pane(window),
        "clipboard" => crate::ui::settings_clipboard::pane(window),
        _ => general_pane(window),
    }
}

// ---- Building blocks, shared with the other panes ----

pub(crate) fn page() -> gtk::Box {
    let b = gtk::Box::new(gtk::Orientation::Vertical, 0);
    b.set_margin_top(4);
    b.set_margin_bottom(18);
    b.set_margin_start(16);
    b.set_margin_end(16);
    b
}

pub(crate) fn heading(text: &str) -> gtk::Label {
    let l = gtk::Label::builder().label(text).xalign(0.0).build();
    l.add_css_class("set-head");
    l
}

pub(crate) fn footnote(text: &str) -> gtk::Label {
    let l = gtk::Label::builder().label(text).xalign(0.0).wrap(true).build();
    l.add_css_class("set-foot");
    l
}

/// A rounded group of rows, like a grouped Form on the Mac.
pub(crate) fn group(rows: &[gtk::Widget]) -> gtk::ListBox {
    let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).build();
    list.add_css_class("set-group");
    for r in rows {
        let row = gtk::ListBoxRow::builder().child(r).activatable(false).focusable(false).build();
        list.append(&row);
    }
    list
}

/// Title with an optional grey line under it on the left, the control on the right.
pub(crate) fn row(title: &str, sub: Option<&gtk::Label>, control: &impl IsA<gtk::Widget>) -> gtk::Widget {
    let line = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    let words = gtk::Box::new(gtk::Orientation::Vertical, 1);
    words.set_hexpand(true);
    words.set_valign(gtk::Align::Center);
    words.append(&gtk::Label::builder().label(title).xalign(0.0).wrap(true).build());
    if let Some(sub) = sub {
        words.append(sub);
    }
    line.append(&words);
    control.set_valign(gtk::Align::Center);
    line.append(control);
    line.upcast()
}

pub(crate) fn sub(text: &str) -> gtk::Label {
    let l = gtk::Label::builder().label(text).xalign(0.0).wrap(true).build();
    l.add_css_class("set-sub");
    l
}

pub(crate) fn switch(on: bool, changed: impl Fn(bool) + 'static) -> gtk::Switch {
    let s = gtk::Switch::builder().active(on).valign(gtk::Align::Center).build();
    s.connect_active_notify(move |s| changed(s.is_active()));
    s
}

/// One row of choices next to each other, like the segmented pickers on the Mac.
pub(crate) fn choices<T: Clone + PartialEq + 'static>(
    options: &[(T, String)],
    current: &T,
    changed: impl Fn(T) + 'static,
) -> gtk::Box {
    let bar = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    bar.add_css_class("linked");
    let changed = Rc::new(changed);
    let mut first: Option<gtk::ToggleButton> = None;
    for (value, title) in options {
        let b = gtk::ToggleButton::with_label(title);
        match &first {
            Some(f) => b.set_group(Some(f)),
            None => first = Some(b.clone()),
        }
        b.set_active(value == current);
        let (value, changed) = (value.clone(), changed.clone());
        b.connect_toggled(move |b| {
            if b.is_active() {
                changed(value.clone());
            }
        });
        bar.append(&b);
    }
    bar
}

/// A coloured dot and a word: green allowed, yellow waiting, red missing.
pub(crate) fn status(text: &str, css: &str) -> gtk::Box {
    let b = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let dot = gtk::Label::new(Some("\u{25CF}"));
    dot.add_css_class(css);
    b.append(&dot);
    b.append(&gtk::Label::new(Some(text)));
    b
}

// ---- General ----

fn general_pane(window: &gtk::Window) -> gtk::Box {
    let page = page();
    let folder_sub = sub(&prefs::folder_display());
    folder_sub.add_css_class("set-mono");
    let choose = gtk::Button::with_label("Choose…");
    let (parent, label) = (window.clone(), folder_sub.clone());
    choose.connect_clicked(move |_| choose_folder(&parent, &label));
    let login = switch(prefs::opens_at_login(), prefs::set_open_at_login);
    page.append(&group(&[row("Captures folder", Some(&folder_sub), &choose), row("Open Capio at login", None, &login)]));

    page.append(&heading("Permissions"));
    let screen = if prefs::get().screencast_token.is_some() {
        status("Allowed", "set-ok")
    } else {
        status("Not asked yet", "set-wait")
    };
    let shots = match crate::capture::frozen::screenshot_permission().as_deref() {
        // The top bar helper takes screenshots inside GNOME: Ubuntu does not ask then.
        _ if helper::available() => status("Allowed", "set-ok"),
        Some("yes") => status("Allowed", "set-ok"),
        Some("no") => status("Asks again", "set-wait"),
        _ => status("Not asked yet", "set-wait"),
    };
    page.append(&group(&[
        row("Screenshots", Some(&sub("Ubuntu asks at the first screenshot")), &shots),
        row("Screen and audio recording", Some(&sub("Ubuntu asks once, Capio remembers it")), &screen),
        // ponytail: Ubuntu does not gate microphone and camera for installed apps; a portal check if Capio ever ships as a Snap.
        row("Microphone", None, &status("Allowed", "set-ok")),
        row("Camera", Some(&sub("Only needed for the webcam bubble")), &status("Allowed", "set-ok")),
        row(
            "Top bar helper",
            Some(&sub("Places the Capio panels, keeps the bar on top, click rings")),
            &helper_status(),
        ),
    ]));

    page.append(&heading("Updates"));
    let p = prefs::get();
    let auto_check = switch(p.auto_check, |on| prefs::set(|p| p.auto_check = on));
    let install_sub = sub(install_words(p.auto_install));
    let words = install_sub.clone();
    let auto_install = switch(p.auto_install, move |on| {
        prefs::set(|p| p.auto_install = on);
        words.set_text(install_words(on));
    });
    let version_sub = sub(&crate::ui::update::status());
    let check = gtk::Button::with_label("Check Now");
    check.connect_clicked(|_| crate::ui::update::check_now());
    let line = version_sub.downgrade();
    crate::ui::update::connect_status(move || {
        if let Some(l) = line.upgrade() {
            l.set_text(&crate::ui::update::status());
        }
    });
    page.append(&group(&[
        row("Check for updates automatically", Some(&sub("When Capio starts and once a day")), &auto_check),
        row("Install updates automatically", Some(&install_sub), &auto_install),
        row(&format!("Version {}", crate::VERSION), Some(&version_sub), &check),
    ]));
    page
}

fn install_words(on: bool) -> &'static str {
    if on { "On: Capio installs a new version when you are not capturing" } else { "Off: Capio asks first" }
}

fn helper_status() -> gtk::Box {
    if helper::available() {
        status("On", "set-ok")
    } else if std::path::Path::new(HELPER_DIR).exists() {
        status("Sign in again", "set-wait")
    } else {
        status("Not installed", "set-bad")
    }
}

fn choose_folder(parent: &gtk::Window, label: &gtk::Label) {
    let dialog = gtk::FileDialog::builder()
        .title("Captures folder")
        .accept_label("Use Folder")
        .initial_folder(&gio::File::for_path(prefs::folder()))
        .modal(true)
        .build();
    let label = label.clone();
    dialog.select_folder(Some(parent), gio::Cancellable::NONE, move |picked| {
        let Some(path) = picked.ok().and_then(|f| f.path()) else { return };
        prefs::set(|p| p.folder = path.to_string_lossy().into_owned());
        label.set_text(&prefs::folder_display());
    });
}

// ---- Screenshots ----

const COLOURS: [&str; 5] = ["Indigo", "Red", "Yellow", "Green", "Pink"];

fn screenshots_pane() -> gtk::Box {
    let page = page();
    let p = prefs::get();
    let sound = switch(p.screenshot_sound, |on| prefs::set(|p| p.screenshot_sound = on));
    let colour = gtk::DropDown::from_strings(&COLOURS);
    colour.set_selected(p.draw_color.min(COLOURS.len() - 1) as u32);
    colour.connect_selected_notify(|d| prefs::set(|p| p.draw_color = d.selected() as usize));
    page.append(&group(&[
        row("Play a sound when a screenshot is taken", None, &sound),
        row("Drawing colour to start with", None, &colour),
    ]));
    page.append(&footnote("While drawing, 1 to 5 switch the colour."));

    page.append(&heading("Window screenshots"));
    let shadow = switch(p.window_shadow, |on| prefs::set(|p| p.window_shadow = on));
    page.append(&group(&[row("Include the window shadow", None, &shadow)]));
    page.append(&footnote("For Window screenshot. PNG keeps the shadow see through; with JPEG the shadow sits on white."));

    let hint = footnote(&quality_hints::image_hint(&p.image_format, &p.image_size));
    let refresh = {
        let hint = hint.clone();
        move || {
            let p = prefs::get();
            hint.set_text(&quality_hints::image_hint(&p.image_format, &p.image_size));
        }
    };
    use crate::core::quality::{ImageFormat, ImageSize};
    let formats = ImageFormat::ALL.map(|f| (f.stored().to_string(), f.title().to_string()));
    let sizes = ImageSize::ALL.map(|s| (s.stored().to_string(), s.title().to_string()));
    let again = refresh.clone();
    let format = choices(&formats, &p.image_format, move |v| {
        prefs::set(|p| p.image_format = v);
        again();
    });
    let size = choices(&sizes, &p.image_size, move |v| {
        prefs::set(|p| p.image_size = v);
        refresh();
    });
    page.append(&group(&[row("Format", None, &format), row("Size", None, &size)]));
    page.append(&hint);
    page
}

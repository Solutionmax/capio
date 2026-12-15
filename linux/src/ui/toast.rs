//! Mirrors Capio/Toast.swift: the notice after a capture and after a link, top right. OWNER: data agent (A).
//! Without the top bar helper the window cannot be placed or kept on top; then a normal Ubuntu notification
//! carries the same words.
use crate::core::history::{CaptureKind, CaptureRecord, naming};
use crate::helper;
use gtk::gdk;
use gtk::gio;
use gtk::glib;
use gtk::prelude::*;
use std::cell::RefCell;
use uuid::Uuid;

const CARD_WIDTH: i32 = 372;
const WORKING_DETAIL: &str = "This takes a moment for long recordings.";
const MARGIN: i32 = 12;
const WINDOW_WIDTH: i32 = CARD_WIDTH + 2 * MARGIN;

#[derive(Clone, Debug, PartialEq)]
enum Phase {
    Uploading(CaptureKind, f64),
    Link(String),
    Saved(String, String),
    /// A trimmed video whose link still serves the old one: offers Delete Link.
    TrimmedLink(String, String),
    Info(String, String),
    /// Something that takes a while (a GIF being made): a spinner until the next notice replaces it.
    Working(String),
    Updated(String),
    Error(String, String),
}

#[derive(Default)]
struct State {
    window: Option<gtk::Window>,
    card: Option<gtk::Box>,
    phase: Option<Phase>,
    record: Option<CaptureRecord>,
    thumbnail: Option<gdk::Texture>,
    hovering: bool,
    hide_timer: Option<glib::SourceId>,
    bar: Option<(gtk::ProgressBar, gtk::Label)>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

const CSS: &str = r#"
window.capio-toast-window { background: transparent; box-shadow: none; }
.capio-toast { background: rgba(245,245,247,0.97); color: #1C1D21; border-radius: 16px; padding: 12px;
  box-shadow: 0 0 0 1px rgba(0,0,0,0.14), 0 8px 18px -4px rgba(0,0,0,0.35);
  opacity: 0; transition: opacity 300ms cubic-bezier(0.16,1,0.3,1); }
.capio-toast.in { opacity: 1; }
.capio-toast .t-title { font-weight: 600; font-size: 14px; }
.capio-toast .t-detail { font-size: 12px; color: #5E6470; }
.capio-toast .t-mono { font-family: monospace; font-size: 11.5px; font-weight: 500; color: #4B4F58; }
.capio-toast .t-warn { color: #F59E0B; }
.capio-toast .t-thumb { border-radius: 5px; box-shadow: 0 0 0 1px rgba(0,0,0,0.2); }
.capio-toast button.t-btn { min-height: 26px; padding: 0 6px; border-radius: 7px; border: none; box-shadow: none;
  background: rgba(0,0,0,0.07); font-size: 12px; font-weight: 500; color: #1C1D21; }
.capio-toast button.t-btn:hover { background: rgba(0,0,0,0.13); }
.capio-toast button.t-btn.t-danger { color: #D92D20; }
.capio-toast progressbar trough { min-height: 5px; border-radius: 3px; background: rgba(0,0,0,0.1); }
.capio-toast progressbar progress { min-height: 5px; border-radius: 3px; background: #5B5CF0; }
button.t-close { min-width: 18px; min-height: 18px; padding: 0; border-radius: 9px; background: #F5F5F7;
  box-shadow: 0 0 0 1px rgba(0,0,0,0.2); color: #5E6470; opacity: 0; transition: opacity 150ms; }
button.t-close.shown { opacity: 1; }
"#;

fn ensure_css() {
    thread_local!(static DONE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) });
    if !DONE.with(|d| d.replace(true)) {
        crate::ui::style::add(CSS);
    }
}

// ---- What the rest of Capio calls ----

pub fn show_uploading(kind: CaptureKind, thumbnail: Option<gdk::Texture>, record: &CaptureRecord) {
    set_subject(thumbnail, Some(record.clone()));
    present(Phase::Uploading(kind, 0.02), None);
}

/// Upload progress, 0 to 1, for the capture still on screen.
pub fn progress(p: f64, id: Uuid) {
    let next = STATE.with(|s| {
        let mut s = s.borrow_mut();
        if s.record.as_ref().map(|r| r.id) != Some(id) {
            return None;
        }
        let Some(Phase::Uploading(kind, _)) = s.phase.clone() else { return None };
        let p = p.clamp(0.02, 1.0);
        s.phase = Some(Phase::Uploading(kind, p));
        let bytes = s.record.as_ref().map(|r| r.bytes).unwrap_or(0);
        s.bar.clone().map(|bar| (bar, p, bytes))
    });
    if let Some(((bar, label), p, bytes)) = next {
        bar.set_fraction(p);
        label.set_text(&naming::upload_progress(p, bytes));
    }
}

pub fn show_link(link: &str, record: &CaptureRecord) {
    if !is_showing(record.id) {
        return;
    }
    present(Phase::Link(link.to_string()), Some(8));
}

pub fn show_saved(title: &str, detail: &str, thumbnail: Option<gdk::Texture>, record: &CaptureRecord) {
    set_subject(thumbnail, Some(record.clone()));
    present(Phase::Saved(title.into(), detail.into()), Some(6));
}

/// After trimming a video that has a link. Stays a little longer: there is something to decide.
pub fn show_trimmed_with_link(title: &str, detail: &str, thumbnail: Option<gdk::Texture>, record: &CaptureRecord) {
    set_subject(thumbnail, Some(record.clone()));
    present(Phase::TrimmedLink(title.into(), detail.into()), Some(10));
}

pub fn show_info(title: &str, detail: &str) {
    set_subject(None, None);
    present(Phase::Info(title.into(), detail.into()), Some(5));
}

/// As `show_info`, until `hide`: for while a window of Ubuntu's own asks something.
pub fn show_hint(title: &str, detail: &str) {
    set_subject(None, None);
    present(Phase::Info(title.into(), detail.into()), None);
}

/// After an update put Capio back: the new version, and a way to the release notes.
pub fn show_updated(version: &str) {
    set_subject(None, None);
    present(Phase::Updated(version.into()), Some(10));
}

/// Something that takes a while (a GIF being made); stays until the next notice.
pub fn show_working(title: &str) {
    set_subject(None, None);
    present(Phase::Working(title.into()), None);
}

pub fn show_error(title: &str, detail: &str) {
    STATE.with(|s| s.borrow_mut().thumbnail = None);
    present(Phase::Error(title.into(), detail.into()), Some(10));
}

/// Whether the notice still belongs to this capture (a newer capture takes it over).
pub fn is_showing(id: Uuid) -> bool {
    STATE.with(|s| s.borrow().record.as_ref().map(|r| r.id) == Some(id))
}

pub fn hide() {
    let (window, card) = STATE.with(|s| {
        let mut s = s.borrow_mut();
        if let Some(t) = s.hide_timer.take() {
            t.remove();
        }
        s.hovering = false;
        (s.window.clone(), s.card.clone())
    });
    if let Some(app) = gio::Application::default() {
        app.withdraw_notification(NOTIFICATION_ID);
    }
    let Some(window) = window else { return };
    if let Some(card) = card {
        card.remove_css_class("in");
    }
    glib::timeout_add_local_once(std::time::Duration::from_millis(220), move || {
        let faded = STATE.with(|s| s.borrow().card.as_ref().is_none_or(|c| !c.has_css_class("in")));
        if faded {
            window.set_visible(false);
        }
    });
}

// ---- Inside ----

fn set_subject(thumbnail: Option<gdk::Texture>, record: Option<CaptureRecord>) {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.thumbnail = thumbnail;
        s.record = record;
    });
}

fn is_final(phase: &Phase) -> bool {
    !matches!(phase, Phase::Uploading(..) | Phase::Working(..))
}

fn present(phase: Phase, hide_after: Option<u32>) {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.phase = Some(phase.clone());
        s.hovering = false;
    });
    if !helper::available() {
        notify(&phase);
        return;
    }
    ensure_css();
    let window = window();
    rebuild();
    if !window.is_visible() {
        window.present();
    }
    place(&window);
    let card = STATE.with(|s| s.borrow().card.clone());
    if let Some(card) = card {
        glib::idle_add_local_once(move || card.add_css_class("in"));
    }
    match hide_after {
        Some(secs) => schedule_hide(secs),
        None => cancel_hide(),
    }
}

fn window() -> gtk::Window {
    if let Some(w) = STATE.with(|s| s.borrow().window.clone()) {
        return w;
    }
    let w = gtk::Window::builder().decorated(false).resizable(false).default_width(WINDOW_WIDTH).build();
    w.add_css_class("capio-toast-window");
    helper::tag(&w, "toast");
    let motion = gtk::EventControllerMotion::new();
    motion.connect_enter(|_, _, _| set_hovering(true));
    motion.connect_leave(|_| set_hovering(false));
    w.add_controller(motion);
    STATE.with(|s| s.borrow_mut().window = Some(w.clone()));
    w
}

/// Top right of the monitor with the top bar: right edge minus the width minus 12, under the bar.
fn place(window: &gtk::Window) {
    let Some(geo) = monitor_geometry() else { return };
    let x = geo.x() + geo.width() - WINDOW_WIDTH - 12;
    let y = geo.y() + 32 + 12;
    helper::place(window, x, y);
}

/// The monitor with Capio's top bar button, else the first one Ubuntu lists (the primary).
pub fn monitor_geometry() -> Option<gdk::Rectangle> {
    let display = gdk::Display::default()?;
    let monitors = display.monitors();
    let all: Vec<gdk::Monitor> = (0..monitors.n_items()).filter_map(|i| monitors.item(i)?.downcast().ok()).collect();
    let anchor = helper::panel_anchor();
    let hit = anchor.and_then(|(x, y)| {
        all.iter().find(|m| {
            let g = m.geometry();
            x >= g.x() && x < g.x() + g.width() && y >= g.y() && y < g.y() + g.height()
        })
    });
    hit.or(all.first()).map(|m| m.geometry())
}

fn set_hovering(on: bool) {
    let (close, phase) = STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.hovering = on;
        (s.window.as_ref().and_then(find_close), s.phase.clone())
    });
    if let Some(close) = close {
        if on { close.add_css_class("shown") } else { close.remove_css_class("shown") }
    }
    if on {
        cancel_hide();
    } else if phase.as_ref().is_some_and(is_final) {
        schedule_hide(3);
    }
}

fn find_close(w: &gtk::Window) -> Option<gtk::Button> {
    let overlay = w.child()?.downcast::<gtk::Overlay>().ok()?;
    let mut child = overlay.first_child();
    while let Some(c) = child {
        if c.has_css_class("t-close") {
            return c.downcast().ok();
        }
        child = c.next_sibling();
    }
    None
}

fn schedule_hide(secs: u32) {
    cancel_hide();
    let id = glib::timeout_add_seconds_local_once(secs, || {
        STATE.with(|s| s.borrow_mut().hide_timer = None);
        if !STATE.with(|s| s.borrow().hovering) {
            hide();
        }
    });
    STATE.with(|s| s.borrow_mut().hide_timer = Some(id));
}

fn cancel_hide() {
    if let Some(t) = STATE.with(|s| s.borrow_mut().hide_timer.take()) {
        t.remove();
    }
}

fn rebuild() {
    let Some((window, phase, record, thumb)) = STATE.with(|s| {
        let s = s.borrow();
        Some((s.window.clone()?, s.phase.clone()?, s.record.clone(), s.thumbnail.clone()))
    }) else {
        return;
    };
    let was_in = STATE.with(|s| s.borrow().card.as_ref().is_some_and(|c| c.has_css_class("in")));
    let (card, bar) = card(&phase, record.as_ref(), thumb.as_ref());
    if was_in {
        card.add_css_class("in");
    }
    let overlay = gtk::Overlay::new();
    overlay.set_child(Some(&card));
    let close = gtk::Button::from_icon_name("window-close-symbolic");
    close.add_css_class("t-close");
    close.set_tooltip_text(Some("Close"));
    close.set_halign(gtk::Align::Start);
    close.set_valign(gtk::Align::Start);
    close.set_margin_start(MARGIN - 6);
    close.set_margin_top(0);
    close.connect_clicked(|_| hide());
    overlay.add_overlay(&close);
    window.set_child(Some(&overlay));
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.card = Some(card);
        s.bar = bar;
    });
}

fn label(text: &str, class: &str) -> gtk::Label {
    let l = gtk::Label::new(Some(text));
    l.add_css_class(class);
    l.set_xalign(0.0);
    l.set_wrap(true);
    l.set_wrap_mode(gtk::pango::WrapMode::WordChar);
    l
}

type Bar = Option<(gtk::ProgressBar, gtk::Label)>;

fn card(phase: &Phase, record: Option<&CaptureRecord>, thumb: Option<&gdk::Texture>) -> (gtk::Box, Bar) {
    let card = gtk::Box::new(gtk::Orientation::Vertical, 10);
    card.add_css_class("capio-toast");
    card.set_size_request(CARD_WIDTH, -1);
    card.set_margin_start(MARGIN);
    card.set_margin_end(MARGIN);
    card.set_margin_top(6);
    card.set_margin_bottom(18);
    let head = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    let icon = gtk::Image::from_icon_name("net.solutionmax.capio");
    icon.set_pixel_size(36);
    icon.set_valign(gtk::Align::Center);
    head.append(&icon);
    let text = gtk::Box::new(gtk::Orientation::Vertical, 3);
    text.set_hexpand(true);
    text.set_valign(gtk::Align::Center);
    let bar = message(phase, record, &text);
    head.append(&text);
    if let Some(t) = thumb {
        head.append(&thumbnail(t));
    }
    card.append(&head);
    if let Some(row) = actions(phase, record) {
        card.append(&row);
    }
    (card, bar)
}

fn thumbnail(t: &gdk::Texture) -> gtk::Box {
    let frame = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    frame.add_css_class("t-thumb");
    frame.set_overflow(gtk::Overflow::Hidden);
    frame.set_size_request(68, 44);
    frame.set_valign(gtk::Align::Center);
    let pic = gtk::Picture::for_paintable(t);
    pic.set_content_fit(gtk::ContentFit::Cover);
    pic.set_size_request(68, 44);
    pic.set_can_shrink(true);
    frame.append(&pic);
    frame
}

fn kind_word(kind: CaptureKind) -> &'static str {
    match kind {
        CaptureKind::Screenshot => "screenshot",
        CaptureKind::Gif => "GIF",
        CaptureKind::Screencast => "screencast",
    }
}

fn message(phase: &Phase, record: Option<&CaptureRecord>, text: &gtk::Box) -> Bar {
    match phase {
        Phase::Uploading(kind, p) => {
            text.append(&label(&format!("Uploading your {}…", kind_word(*kind)), "t-title"));
            let bar = gtk::ProgressBar::new();
            bar.set_fraction(*p);
            bar.set_size_request(190, -1);
            bar.set_halign(gtk::Align::Start);
            text.append(&bar);
            let bytes = record.map(|r| r.bytes).unwrap_or(0);
            let amount = label(&naming::upload_progress(*p, bytes), "t-mono");
            amount.set_visible(bytes > 0);
            text.append(&amount);
            return Some((bar, amount));
        }
        Phase::Link(_) => {
            text.append(&label("Link copied, ready to paste", "t-title"));
            text.append(&label("Paste it anywhere with Ctrl V", "t-detail"));
        }
        Phase::Saved(title, detail) | Phase::TrimmedLink(title, detail) | Phase::Info(title, detail) => {
            text.append(&label(title, "t-title"));
            text.append(&label(detail, "t-detail"));
        }
        Phase::Working(title) => {
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            let spinner = gtk::Spinner::builder().spinning(true).build();
            row.append(&label(title, "t-title"));
            row.append(&spinner);
            text.append(&row);
            text.append(&label(WORKING_DETAIL, "t-detail"));
        }
        Phase::Updated(version) => {
            text.append(&label(&format!("Capio is updated to {version}"), "t-title"));
            text.append(&label("Your captures and settings are where you left them.", "t-detail"));
        }
        Phase::Error(title, detail) => {
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
            let warn = gtk::Image::from_icon_name("dialog-warning-symbolic");
            warn.add_css_class("t-warn");
            row.append(&warn);
            row.append(&label(title, "t-title"));
            text.append(&row);
            text.append(&label(detail, "t-detail"));
        }
    }
    None
}

fn button(title: &str, danger: bool, action: impl Fn() + 'static) -> gtk::Button {
    let b = gtk::Button::with_label(title);
    b.add_css_class("t-btn");
    if danger {
        b.add_css_class("t-danger");
    }
    b.set_hexpand(true);
    b.connect_clicked(move |_| action());
    b
}

fn row(buttons: &[gtk::Button]) -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    row.set_homogeneous(true);
    buttons.iter().for_each(|b| row.append(b));
    row
}

fn actions(phase: &Phase, record: Option<&CaptureRecord>) -> Option<gtk::Widget> {
    match (phase, record) {
        (Phase::Link(link), _) => {
            let column = gtk::Box::new(gtk::Orientation::Vertical, 10);
            let shown = label(link, "t-mono");
            shown.set_selectable(true);
            shown.set_lines(2);
            shown.set_ellipsize(gtk::pango::EllipsizeMode::End);
            column.append(&shown);
            let (open, copy) = (link.clone(), link.clone());
            let r = record.cloned();
            column.append(&row(&[
                button("Open Link", false, move || crate::ui::desktop::open_uri(&open)),
                button("Copy Again", false, move || crate::ui::clipboard::copy_text(&copy)),
                button("Delete Link", true, move || {
                    if let Some(r) = &r {
                        crate::library::delete_upload(r);
                    }
                }),
            ]));
            Some(column.upcast())
        }
        // A capture that stayed on this computer. A link is made from the overview (right click, Create External Link).
        (Phase::Saved(..), Some(r)) => {
            let (show, del) = (r.clone(), r.clone());
            Some(
                row(&[
                    button("Show in Folder", false, move || crate::ui::desktop::show_in_folder(&crate::library::path(&show))),
                    button("Delete", true, move || {
                        hide();
                        crate::library::delete(&del);
                    }),
                ])
                .upcast(),
            )
        }
        // Only on request: the link is left alone otherwise.
        (Phase::TrimmedLink(..), Some(r)) => {
            let r = r.clone();
            Some(row(&[button("Delete Link", true, move || crate::library::delete_upload(&r))]).upcast())
        }
        (Phase::Updated(version), _) => {
            let url = format!("https://github.com/Solutionmax/capio/releases/tag/v{version}");
            Some(
                row(&[button("What's New", false, move || {
                    hide();
                    crate::ui::desktop::open_uri(&url);
                })])
                .upcast(),
            )
        }
        _ => None,
    }
}

// ---- Without the helper: an Ubuntu notification ----

const NOTIFICATION_ID: &str = "capio-notice";

/// Title, text and the same buttons, for the phases that end; the upload itself shows nothing.
fn notify(phase: &Phase) {
    let Some(app) = gio::Application::default() else { return };
    let record = STATE.with(|s| s.borrow().record.clone());
    let Some(n) = notification(phase, record.as_ref()) else { return };
    ensure_actions(&app);
    app.send_notification(Some(NOTIFICATION_ID), &n);
}

fn notification(phase: &Phase, record: Option<&CaptureRecord>) -> Option<gio::Notification> {
    let id = record.map(|r| r.id.to_string()).unwrap_or_default();
    let (title, body) = match phase {
        Phase::Uploading(..) => return None,
        Phase::Link(link) => ("Link copied, ready to paste".to_string(), link.clone()),
        Phase::Saved(t, d) | Phase::TrimmedLink(t, d) | Phase::Info(t, d) | Phase::Error(t, d) => (t.clone(), d.clone()),
        Phase::Working(t) => (t.clone(), WORKING_DETAIL.into()),
        Phase::Updated(v) => (format!("Capio is updated to {v}"), "Your captures and settings are where you left them.".into()),
    };
    let n = gio::Notification::new(&title);
    n.set_body(Some(&body));
    n.set_icon(&gio::ThemedIcon::new("net.solutionmax.capio"));
    match phase {
        Phase::Link(link) => {
            n.add_button_with_target_value("Open Link", "app.capio-notice-open", Some(&link.to_variant()));
            n.add_button_with_target_value("Copy Again", "app.capio-notice-copy", Some(&link.to_variant()));
            n.add_button_with_target_value("Delete Link", "app.capio-notice-unlink", Some(&id.to_variant()));
        }
        Phase::Saved(..) if record.is_some() => {
            n.add_button_with_target_value("Show in Folder", "app.capio-notice-show", Some(&id.to_variant()));
            n.add_button_with_target_value("Delete", "app.capio-notice-delete", Some(&id.to_variant()));
        }
        Phase::TrimmedLink(..) if record.is_some() => {
            n.add_button_with_target_value("Delete Link", "app.capio-notice-unlink", Some(&id.to_variant()));
        }
        _ => {}
    }
    Some(n)
}

fn ensure_actions(app: &gio::Application) {
    if app.lookup_action("capio-notice-open").is_some() {
        return;
    }
    let Some(map) = app.dynamic_cast_ref::<gio::ActionMap>() else { return };
    let add = |name: &str, run: fn(&str)| {
        let a = gio::SimpleAction::new(name, Some(glib::VariantTy::STRING));
        a.connect_activate(move |_, v| {
            if let Some(s) = v.and_then(|v| v.str()) {
                run(s);
            }
        });
        map.add_action(&a);
    };
    add("capio-notice-open", |link| crate::ui::desktop::open_uri(link));
    add("capio-notice-copy", |link| crate::ui::clipboard::copy_text(link));
    add("capio-notice-unlink", |id| with_record(id, crate::library::delete_upload));
    add("capio-notice-show", |id| with_record(id, |r| crate::ui::desktop::show_in_folder(&crate::library::path(r))));
    add("capio-notice-delete", |id| with_record(id, crate::library::delete));
}

fn with_record(id: &str, run: impl Fn(&CaptureRecord)) {
    if let Some(r) = Uuid::parse_str(id).ok().and_then(crate::library::record) {
        run(&r);
    }
}

/// A short error notice (title plus one line), like the Mac's failure toast. Callable from any part.
pub fn error(title: &str, detail: &str) {
    eprintln!("capio: {title}: {detail}");
    show_error(title, detail);
}

/// "Making your GIF…" with a spinner; stays until the next notice (the saved one) takes its place.
pub fn working(title: &str) {
    show_working(title);
}

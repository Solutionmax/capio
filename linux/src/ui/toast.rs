//! Mirrors Capio/Toast.swift: what comes up at the top right. The card with the picture just taken, or a small notice when
//! there is only something to say. One at a time, and never with the keyboard: what you type stays with the app in front.
//! Without the top bar helper the window cannot be placed or kept on top; then a normal Ubuntu notification carries the
//! same words.
use super::card::{self, Card};
use super::style;
use crate::capture::flight;
use crate::core::geometry::Rect;
use crate::core::history::{CaptureKind, CaptureRecord};
use crate::ui::desk;
use crate::{helper, prefs};
use gtk::prelude::*;
use gtk::{cairo, gdk, gio, glib};
use std::cell::RefCell;
use std::time::Duration;
use uuid::Uuid;

/// Room around the card in its window for the shadow, and above it up to the top bar.
const ROOM: i32 = 60;
const TOP: i32 = 12;
/// From the card to the top bar and to the edge of the screen.
const GAP: i32 = 12;
const SIDE: i32 = 14;
const TOP_BAR: i32 = 32;
/// The close button sticks out this far.
const OUT: i32 = 9;

const CARD_STAYS: f64 = 7.0;
const LINK_STAYS: f64 = 4.2;
const TICK: f64 = 0.1;
const LEAVES: Duration = Duration::from_millis(300);
const WORKING_DETAIL: &str = "This takes a moment for long recordings.";

#[derive(Clone, Debug, PartialEq)]
pub enum Phase {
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

impl Phase {
    /// The title and the line under it.
    pub fn words(&self) -> (String, String) {
        match self {
            Phase::Saved(t, d) | Phase::TrimmedLink(t, d) | Phase::Info(t, d) | Phase::Error(t, d) => (t.clone(), d.clone()),
            Phase::Working(t) => (t.clone(), WORKING_DETAIL.into()),
            Phase::Updated(v) => {
                (format!("Capio is updated to {v}"), "Your captures and settings are where you left them.".into())
            }
            Phase::Link(link) => ("Link copied, ready to paste".into(), link.clone()),
            Phase::Uploading(..) => Default::default(),
        }
    }
}

/// What is on the screen now.
struct Showing {
    window: gtk::Window,
    /// Everything that comes out of the top bar and goes back into it.
    all: gtk::Overlay,
    card: Option<Card>,
    /// The picture on the card, in global logical pixels.
    place: Rect,
}

#[derive(Default)]
struct State {
    showing: Option<Showing>,
    record: Option<CaptureRecord>,
    picture: Option<gdk::Texture>,
    /// Seconds to go before it leaves; None stays. Stands still while the pointer is on it.
    left: Option<f64>,
    hovering: bool,
    /// The picture is being dragged into another app, or its menu is open.
    dragging: bool,
    clock: Option<glib::SourceId>,
    /// What has to be said once the card of a newer capture is gone.
    later: Option<(String, String)>,
    count: u32,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

const CSS: &str = r#"
.capio-toast { opacity: 0; transform: scale(0.72); transform-origin: 60% -8%;
  transition: opacity 170ms ease-out, transform 420ms cubic-bezier(0.3, 1.35, 0.5, 1); }
.capio-toast.shown { opacity: 1; transform: none; }
.capio-toast.calm { transform: none; transition: opacity 150ms linear; }
button.capio-x { all: unset; min-width: 24px; min-height: 24px; border-radius: 12px; color: white;
  background-color: rgba(12,18,25,0.84); box-shadow: inset 0 0 0 0.5px rgba(255,255,255,0.3); opacity: 0; transition: opacity 120ms; }
.capio-toast.hover button.capio-x, button.capio-x:focus-visible { opacity: 1; }
"#;

fn with<T>(f: impl FnOnce(&mut State) -> T) -> T {
    STATE.with(|s| f(&mut s.borrow_mut()))
}

// ---- What the rest of Capio calls ----

pub fn show_uploading(kind: CaptureKind, picture: Option<gdk::Texture>, record: &CaptureRecord) {
    present(Phase::Uploading(kind, 0.02), Some(record), picture, None);
}

/// Upload progress, 0 to 1, for the capture still on screen.
pub fn progress(p: f64, id: Uuid) {
    with(|s| {
        let Some(r) = s.record.as_ref().filter(|r| r.id == id) else { return };
        if let Some(card) = s.showing.as_ref().and_then(|w| w.card.as_ref()) {
            card.progress(p.clamp(0.02, 1.0), r);
        }
    });
}

pub fn show_link(link: &str, record: &CaptureRecord) {
    if !is_showing(record.id) {
        return;
    }
    let (picture, left) = with(|s| (s.picture.clone(), s.left.unwrap_or(0.0)));
    present(Phase::Link(link.to_string()), Some(record), picture, Some(left.max(LINK_STAYS)));
}

/// A new capture. Nothing when the card is off in Settings.
pub fn show_saved(title: &str, detail: &str, picture: Option<gdk::Texture>, record: &CaptureRecord) {
    if !prefs::get().show_card {
        flight::cancel();
        return;
    }
    present(Phase::Saved(title.into(), detail.into()), Some(record), picture, Some(CARD_STAYS));
}

/// After trimming a video that has a link. Stays a little longer: there is something to decide.
pub fn show_trimmed_with_link(title: &str, detail: &str, picture: Option<gdk::Texture>, record: &CaptureRecord) {
    present(Phase::TrimmedLink(title.into(), detail.into()), Some(record), picture, Some(10.0));
}

pub fn show_info(title: &str, detail: &str) {
    notice(Phase::Info(title.into(), detail.into()), Some(5.0));
}

/// As `show_info`, until `hide`: for while a window of Ubuntu's own asks something.
pub fn show_hint(title: &str, detail: &str) {
    notice(Phase::Info(title.into(), detail.into()), None);
}

/// After an update put Capio back: the new version, and a way to the release notes.
pub fn show_updated(version: &str) {
    notice(Phase::Updated(version.into()), Some(10.0));
}

/// Something that takes a while (a GIF being made); stays until the next notice.
pub fn show_working(title: &str) {
    notice(Phase::Working(title.into()), None);
}

pub fn show_error(title: &str, detail: &str) {
    notice(Phase::Error(title.into(), detail.into()), Some(10.0));
}

/// Something went wrong with a capture that is no longer on the card: the newer one keeps its place, this comes after it.
pub fn show_error_about(title: &str, detail: &str, id: Uuid) {
    let waits = with(|s| {
        let other = s.showing.as_ref().is_some_and(|w| w.card.is_some()) && s.record.as_ref().is_some_and(|r| r.id != id);
        if other {
            s.later = Some((title.into(), detail.into()));
        }
        other
    });
    if !waits {
        show_error(title, detail);
    }
}

/// Whether the card still belongs to this capture (a newer capture takes it over).
pub fn is_showing(id: Uuid) -> bool {
    with(|s| s.record.as_ref().map(|r| r.id) == Some(id))
}

/// The picture on the card itself.
pub fn picture() -> Option<gdk::Texture> {
    with(|s| s.picture.clone())
}

/// The picture on the card in global logical pixels; None when there is no card.
pub fn picture_rect() -> Option<Rect> {
    with(|s| s.showing.as_ref().filter(|w| w.card.is_some()).map(|w| w.place))
}

/// While the picture is dragged, or its menu is open, the card stays.
pub fn set_dragging(on: bool) {
    with(|s| s.dragging = on);
}

pub fn hide() {
    if let Some(app) = gio::Application::default() {
        app.withdraw_notification(NOTIFICATION_ID);
    }
    let Some(old) = with(|s| {
        s.left = None;
        s.clock.take().map(glib::SourceId::remove);
        s.showing.take()
    }) else {
        return;
    };
    leave(old);
    glib::timeout_add_local_once(LEAVES, || {
        if let Some((title, detail)) = with(|s| if s.showing.is_none() { s.later.take() } else { None }) {
            show_error(&title, &detail);
        }
    });
}

// ---- Inside ----

fn notice(phase: Phase, stays: Option<f64>) {
    flight::cancel(); // there is no card to land on
    present(phase, None, None, stays);
}

/// Back into the top bar, and gone.
fn leave(old: Showing) {
    old.all.remove_css_class("shown");
    let window = old.window;
    glib::timeout_add_local_once(LEAVES, move || window.destroy());
}

fn present(phase: Phase, record: Option<&CaptureRecord>, picture: Option<gdk::Texture>, stays: Option<f64>) {
    let same = with(|s| {
        let same = record.is_some() && s.record.as_ref().map(|r| r.id) == record.map(|r| r.id) && s.picture == picture;
        s.record = record.cloned();
        s.picture = picture.clone();
        s.left = stays;
        same
    });
    if !helper::available() {
        flight::cancel();
        notify(&phase);
        return;
    }
    if let (true, Some(r)) = (same, record) {
        let updated = with(|s| s.showing.as_ref().and_then(|w| w.card.as_ref()).map(|c| c.set(&phase, r)).is_some());
        if updated {
            return;
        }
    }
    let Some(geo) = monitor_geometry() else { return };
    let card = record.map(|r| Card::new(&phase, r, picture.as_ref()));
    let content = card.as_ref().map_or_else(|| card::notice(&phase), |c| c.widget.clone());
    let (all, size) = frame(&content);
    let n = with(|s| {
        s.count += 1;
        s.count
    });
    let window = crate::record::windows::overlay_window(&format!("toast-{n}"));
    window.set_child(Some(&all));
    let at = (geo.x() + geo.width() - SIDE - size.0, geo.y() + TOP_BAR + GAP);
    let (pw, ph) = picture.as_ref().map_or((0, 0), |p| card::size_of(p.width().into(), p.height().into()));
    let place = Rect::new(at.0.into(), at.1.into(), pw.into(), ph.into());
    let lands = card.is_some() && picture.is_some() && flight::land(&place, card::RADIUS, move || landed(n));
    if let Some(c) = card.as_ref().filter(|_| !lands) {
        c.widget.add_css_class("landed");
        helper::captured();
    }
    // A new one pushes the old one away and comes in from the start.
    let old = with(|s| {
        (s.hovering, s.dragging) = (false, false);
        s.showing.replace(Showing { window: window.clone(), all: all.clone(), card, place })
    });
    if let Some(old) = old {
        leave(old);
    }
    let reach = cairo::RectangleInt::new(ROOM - OUT, TOP - OUT, size.0 + 2 * OUT, size.1 + 2 * OUT);
    helper::present_at(&window, at.0 - ROOM, at.1 - TOP, reach, move || all.add_css_class("shown"));
    run();
}

/// The picture arrived from where it was taken; until then its place on the card is empty.
fn landed(n: u32) {
    helper::captured();
    let card = with(|s| s.showing.as_ref().filter(|_| s.count == n).and_then(|w| w.card.as_ref().map(|c| c.widget.clone())));
    if let Some(card) = card {
        card.add_css_class("landed");
        flight::leave(&card);
    }
}

/// The content with its close button and the room for the shadow; and how large the content is.
fn frame(content: &gtk::Box) -> (gtk::Overlay, (i32, i32)) {
    card::load();
    crate::record::windows::load_css(CSS);
    let width = content.measure(gtk::Orientation::Horizontal, -1).1;
    let height = content.measure(gtk::Orientation::Vertical, width).1;
    let all = gtk::Overlay::new();
    all.add_css_class("capio-toast");
    if !style::moves() {
        all.add_css_class("calm");
    }
    all.set_child(Some(content));
    let close = gtk::Button::new();
    close.add_css_class("capio-x");
    close.set_child(Some(&card::glyph(card::CLOSE, 14, 2.4)));
    close.set_tooltip_text(Some("Close"));
    close.update_property(&[gtk::accessible::Property::Label("Close")]);
    close.set_halign(gtk::Align::Start);
    close.set_valign(gtk::Align::Start);
    close.connect_clicked(|_| hide());
    content.set_margin_top(TOP);
    content.set_margin_bottom(ROOM);
    content.set_margin_start(ROOM);
    content.set_margin_end(ROOM);
    close.set_margin_start(ROOM - OUT);
    close.set_margin_top(TOP - OUT);
    all.add_overlay(&close);
    let motion = gtk::EventControllerMotion::new();
    let over = |on: bool| {
        with(|s| {
            s.hovering = on;
            if let Some(w) = &s.showing {
                if on { w.all.add_css_class("hover") } else { w.all.remove_css_class("hover") }
            }
        });
    };
    motion.connect_enter(move |_, _, _| over(true));
    motion.connect_leave(move |_| over(false));
    all.add_controller(motion);
    (all, (width, height))
}

/// Counts down, but not while the pointer is on the card or the picture is still in the air.
fn run() {
    if with(|s| s.clock.is_some()) {
        return;
    }
    let id = glib::timeout_add_local(Duration::from_secs_f64(TICK), || {
        let over = with(|s| {
            let Some(left) = s.left.filter(|_| !s.hovering && !s.dragging) else { return false };
            s.left = Some(left - TICK);
            left - TICK <= 0.0
        });
        if over {
            // `hide` removes the source by itself; this one ends here.
            with(|s| s.clock = None);
            hide();
            return glib::ControlFlow::Break;
        }
        glib::ControlFlow::Continue
    });
    with(|s| s.clock = Some(id));
}

/// The monitor with Capio's top bar button, else the first one Ubuntu lists (the primary).
pub fn monitor_geometry() -> Option<gdk::Rectangle> {
    helper::panel_anchor().and_then(desk::at).or_else(|| desk::monitors().first().map(|(_, g)| *g))
}

// ---- Without the helper: an Ubuntu notification ----

const NOTIFICATION_ID: &str = "capio-notice";

/// Title, text and the same buttons, for the phases that end; the upload itself shows nothing.
fn notify(phase: &Phase) {
    let Some(app) = gio::Application::default() else { return };
    let record = with(|s| s.record.clone());
    let Some(n) = notification(phase, record.as_ref()) else { return };
    ensure_actions(&app);
    app.send_notification(Some(NOTIFICATION_ID), &n);
}

fn notification(phase: &Phase, record: Option<&CaptureRecord>) -> Option<gio::Notification> {
    let id = record.map(|r| r.id.to_string()).unwrap_or_default();
    if matches!(phase, Phase::Uploading(..)) {
        return None;
    }
    let (title, body) = phase.words();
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
            n.add_button_with_target_value("Copy Link", "app.capio-notice-link", Some(&id.to_variant()));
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
    add("capio-notice-link", |id| with_record(id, crate::library::upload_from_card));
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

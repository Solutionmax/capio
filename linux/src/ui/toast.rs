//! Mirrors Capio/Toast.swift: what comes up at the top right. The card with the picture just taken, or a small notice when
//! there is only something to say. One at a time, and never with the keyboard: what you type stays with the app in front.
//! Without the top bar helper the window cannot be placed or kept on top; then a normal Ubuntu notification carries the
//! same words.
use super::card::{self, Card};
use super::{notify, style};
use crate::capture::flight;
use crate::core::geometry::Rect;
use crate::core::history::{CaptureKind, CaptureRecord};
use crate::ui::desk;
use crate::{helper, prefs};
use gtk::prelude::*;
use gtk::{cairo, gdk, glib};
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
    /// Text that was copied and the address in it. Has a card of its own (`text_card`), this is only for without the helper.
    Grabbed(String, String, Option<String>),
    /// Something that takes a while (a GIF being made): a spinner until the next notice replaces it.
    Working(String, String),
    Updated(String),
    Error(String, String),
}

impl Phase {
    /// The title and the line under it.
    pub fn words(&self) -> (String, String) {
        match self {
            Phase::Saved(t, d) | Phase::TrimmedLink(t, d) | Phase::Info(t, d) | Phase::Working(t, d) | Phase::Error(t, d) => {
                (t.clone(), d.clone())
            }
            Phase::Grabbed(t, d, _) => (t.clone(), d.clone()),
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
    /// The top left corner of the window there.
    corner: (i32, i32),
    /// Runs when it leaves.
    gone: Option<Box<dyn FnOnce()>>,
}

#[derive(Default)]
struct State {
    showing: Option<Showing>,
    record: Option<CaptureRecord>,
    picture: Option<gdk::Texture>,
    /// Seconds to go before it leaves; None stays. Stands still while the pointer is on it.
    left: Option<f64>,
    hovering: bool,
    /// What it says is being worked on.
    busy: Option<String>,
    /// The picture is being dragged into another app, or its menu is open.
    dragging: bool,
    clock: Option<glib::SourceId>,
    /// The words on the card with text are being changed.
    typing: bool,
    /// What comes when that is done; its record, picture and time are those above.
    waiting: Option<Phase>,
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

/// As a notification of Ubuntu: for what has a card of its own when that cannot be shown.
pub fn tell(phase: Phase) {
    notify::notify(&phase, None);
}

/// Something that takes a while (a GIF being made); stays until the next notice.
pub fn show_working(title: &str) {
    show_busy(title, WORKING_DETAIL);
}

/// The same with something else to say about it.
pub fn show_busy(title: &str, detail: &str) {
    notice(Phase::Working(title.into(), detail.into()), None);
}

/// It is done, and there is nothing to say about it: the notice goes when it is still there.
pub fn hide_busy(title: &str) {
    let (is_there, waited) = with(|s| (s.busy.as_deref() == Some(title), s.waiting.is_some()));
    if is_there && waited {
        with(|s| (s.busy, s.waiting) = (None, None));
    } else if is_there {
        hide();
    }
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

/// While the words of the card are being changed it stays, and what comes next waits. True when something did.
pub fn set_typing(on: bool) -> bool {
    let next = with(|s| {
        (s.typing, s.dragging) = (on, on);
        if on { None } else { s.waiting.take().map(|p| (p, s.record.clone(), s.picture.clone(), s.left)) }
    });
    next.map(|(phase, record, picture, stays)| present(phase, record.as_ref(), picture, stays)).is_some()
}

/// Someone is done with the card: it goes, or what waited comes in its place.
pub fn done() {
    if !set_typing(false) {
        hide();
    }
}

pub fn hide() {
    notify::withdraw();
    let Some(old) = with(|s| {
        (s.typing, s.waiting) = (false, None);
        s.left = None;
        s.busy = None;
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
fn leave(mut old: Showing) {
    if let Some(gone) = old.gone.take() {
        gone();
    }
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
        s.busy = if let Phase::Working(title, _) = &phase { Some(title.clone()) } else { None };
        same
    });
    if !helper::available() {
        flight::cancel();
        notify::notify(&phase, record);
        return;
    }
    if with(|s| s.typing) {
        flight::cancel();
        with(|s| s.waiting = Some(phase));
        return;
    }
    if let (true, Some(r)) = (same, record) {
        let updated = with(|s| s.showing.as_ref().and_then(|w| w.card.as_ref()).map(|c| c.set(&phase, r)).is_some());
        if updated {
            return;
        }
    }
    let card = record.map(|r| Card::new(&phase, r, picture.as_ref()));
    let content = card.as_ref().map_or_else(|| card::notice(&phase), |c| c.widget.clone());
    let size = picture.as_ref().map_or((0, 0), |p| card::size_of(p.width().into(), p.height().into()));
    put_up(&content, card, size, None);
}

/// Something of its own where the card goes, for so many seconds; `gone` runs when it leaves. Where it is, in global logical
/// pixels; None when it cannot be shown.
pub fn show_own(content: &gtk::Box, stays: f64, gone: impl FnOnce() + 'static) -> Option<Rect> {
    flight::cancel();
    if !helper::available() {
        return None;
    }
    with(|s| {
        (s.record, s.picture, s.busy) = (None, None, None);
        s.left = Some(stays);
    });
    let place = put_up(content, None, size_of(content), Some(Box::new(gone)));
    helper::captured();
    place
}

/// Its window and where that is, as long as nothing else came in its place.
fn window_of(content: &gtk::Box) -> Option<(gtk::Window, (i32, i32))> {
    let is_it = |w: &&Showing| w.all.child().is_some_and(|c| c == *content);
    with(|s| s.showing.as_ref().filter(is_it).map(|w| (w.window.clone(), w.corner)))
}

/// Another size: clicks next to it go on to what is under it.
pub fn refit(content: &gtk::Box) {
    if let Some((window, _)) = window_of(content) {
        helper::set_reach(&window, reach(size_of(content)));
    }
}

/// It stays at least this long from now.
pub fn stay(content: &gtk::Box, seconds: f64) {
    if window_of(content).is_some() {
        with(|s| s.left = Some(s.left.unwrap_or(0.0).max(seconds)));
    }
}

/// It had the keyboard for a moment. Off and on again, and GNOME gives that to the app in front.
pub fn give_back_keyboard(content: &gtk::Box) {
    let Some((window, (x, y))) = window_of(content) else { return };
    if window.is_active() {
        window.set_visible(false);
        helper::present_at(&window, x, y, reach(size_of(content)), || {});
    }
}

fn size_of(content: &gtk::Box) -> (i32, i32) {
    // The room around it is a margin, and that counts along.
    let room = if content.margin_start() > 0 { (2 * ROOM, TOP + ROOM) } else { (0, 0) };
    let width = content.measure(gtk::Orientation::Horizontal, -1).1;
    (width - room.0, content.measure(gtk::Orientation::Vertical, width).1 - room.1)
}

/// The card with its close button, not the room for the shadow.
fn reach(size: (i32, i32)) -> cairo::RectangleInt {
    cairo::RectangleInt::new(ROOM - OUT, TOP - OUT, size.0 + 2 * OUT, size.1 + 2 * OUT)
}

/// `size`: of the picture on it, for one that is on its way.
fn put_up(content: &gtk::Box, card: Option<Card>, picture: (i32, i32), gone: Option<Box<dyn FnOnce()>>) -> Option<Rect> {
    let geo = monitor_geometry()?;
    let (all, size) = frame(content);
    let n = with(|s| {
        s.count += 1;
        s.count
    });
    let window = crate::record::windows::overlay_window(&format!("toast-{n}"));
    window.set_child(Some(&all));
    let at = (geo.x() + geo.width() - SIDE - size.0, geo.y() + TOP_BAR + GAP);
    let place = Rect::new(at.0.into(), at.1.into(), picture.0.into(), picture.1.into());
    let lands = card.is_some() && picture.0 > 0 && flight::land(&place, card::RADIUS, move || landed(n));
    if let Some(c) = card.as_ref().filter(|_| !lands) {
        c.widget.add_css_class("landed");
        helper::captured();
    }
    let corner = (at.0 - ROOM, at.1 - TOP);
    // A new one pushes the old one away and comes in from the start.
    let old = with(|s| {
        (s.hovering, s.dragging, s.typing, s.waiting) = (false, false, false, None);
        s.showing.replace(Showing { window: window.clone(), all: all.clone(), card, place, corner, gone })
    });
    if let Some(old) = old {
        leave(old);
    }
    helper::present_at(&window, corner.0, corner.1, reach(size), move || all.add_css_class("shown"));
    run();
    Some(place)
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
    let size = size_of(content);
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
    close.connect_clicked(|_| done());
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
    (all, size)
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

/// A short error notice (title plus one line), like the Mac's failure toast. Callable from any part.
pub fn error(title: &str, detail: &str) {
    eprintln!("capio: {title}: {detail}");
    show_error(title, detail);
}

/// "Making your GIF…" with a spinner; stays until the next notice (the saved one) takes its place.
pub fn working(title: &str) {
    show_working(title);
}

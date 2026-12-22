//! The overview (Capio/Shelf.swift and ShelfModel.swift): a sheet of clear glass that comes out of the top bar icon with
//! everything that was captured. What it shows, what its keys do, and what its buttons lead to.
use crate::core::geometry::Rect;
use crate::core::history::{self, CaptureKind, CaptureRecord, naming};
use crate::core::shelf_plan::{self, Order, ShelfPlan};
use crate::core::shortcuts::Shortcut;
use crate::ui::pane::{Pane, ROOM};
use crate::ui::pane_parts::menu_is_open;
use crate::ui::shelf_card::Wish;
use crate::ui::shelf_head::{Ask, Head};
use crate::ui::shelf_row::{Look, Row};
use crate::ui::look::{self, Home};
use crate::ui::{clipboard, desktop, pane, pane_parts, style, toast, update};
use crate::{capture, helper, library, prefs, record};
use chrono::{Local, Utc};
use gtk::prelude::*;
use gtk::{gdk, glib};
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::rc::Rc;
use std::time::{Duration, Instant};
use uuid::Uuid;

mod keys;

/// From the edges of the screen, from the top bar, and how high it is.
const SIDE: f64 = 10.0;
const GAP: f64 = 8.0;
const HEIGHT: f64 = 344.0;
/// Where the row starts in the sheet.
const ROW: f64 = 66.0;
/// A click on the icon first takes the focus away, which closes the overview; the same click must not open it again.
const REOPEN_GUARD: Duration = Duration::from_millis(400);
const UNDO_TIME: Duration = Duration::from_secs(6);
const NOTE_TIME: Duration = Duration::from_millis(2200);
/// The dock of Ubuntu as it comes.
const DOCK: f64 = 66.0;
/// By then the first cards are in their places.
const LANDED: Duration = Duration::from_millis(1000);

const CSS: &str = "
.shelf-none { font-size: 15px; color: @pane_mute; }
";

#[derive(Default)]
struct State {
    kind: Option<CaptureKind>,
    order: Order,
    public_only: bool,
    query: String,
    /// The card the arrow keys are on.
    picked: Option<Uuid>,
    away: Option<Uuid>,
    dropping: Option<Uuid>,
    /// Deleted here, and not yet out of the history.
    gone: HashSet<Uuid>,
    /// Waits for Undo; its number tells a late timer that it is about an earlier one.
    deleting: Option<(CaptureRecord, u32)>,
    plan: ShelfPlan,
}

pub struct Shelf {
    pane: Rc<Pane>,
    head: Rc<Head>,
    row: Rc<Row>,
    none: gtk::Label,
    state: RefCell<State>,
    /// Where the sheet is on the desktop.
    spot: Cell<Rect>,
    closed_at: Cell<Option<Instant>>,
    /// What to do once the overview is out of sight.
    after: RefCell<Option<Box<dyn FnOnce()>>>,
    /// The key that is held down: a Backspace that clears the search must not go on to the captures.
    held: Cell<Option<gdk::Key>>,
    deletes: Cell<u32>,
}

thread_local! {
    static SHELF: RefCell<Option<Rc<Shelf>>> = const { RefCell::new(None) };
}

/// Opens the overview, or closes it when it is open.
pub fn toggle() {
    if !look::leave() {
        return;
    }
    let shelf = SHELF.with(|s| s.borrow_mut().get_or_insert_with(Shelf::new).clone());
    if shelf.pane.is_open() {
        shelf.close();
    } else if shelf.closed_at.get().is_none_or(|t| t.elapsed() > REOPEN_GUARD) {
        shelf.open();
    }
}

/// Capio quits: a delete that still waits for Undo is done.
pub fn flush() {
    if let Some(s) = SHELF.with(|s| s.borrow().clone()) {
        s.flush();
    }
}

/// Before a capture: the overview and the large view would be in the picture, so they go first and `next` runs when
/// they are gone (not at all when the large view asks what to do with its marks). False when neither was there.
pub fn clear(next: impl FnOnce() + 'static) -> bool {
    let was_large = look::is_open();
    if !look::leave() {
        return true;
    }
    match SHELF.with(|s| s.borrow().clone()).filter(|s| s.pane.is_open()) {
        Some(s) => s.close_then(next),
        // GNOME lets a window that goes fade away in 150 ms.
        None if was_large => {
            glib::timeout_add_local_once(Duration::from_millis(200), next);
        }
        None => return false,
    }
    true
}

impl Shelf {
    fn new() -> Rc<Shelf> {
        // First: GTK lets the sheet that was loaded last win, also from a more exact rule.
        pane_parts::load();
        style::add(CSS);
        pane::at_quit(|| drop(SHELF.take()));
        let shelf = Rc::new_cyclic(|weak: &std::rc::Weak<Shelf>| {
            let me = weak.clone();
            let head = Head::new(Rc::new(move |ask| {
                if let Some(s) = me.upgrade() {
                    s.asked(ask);
                }
            }));
            let me = weak.clone();
            let row = Row::new(Rc::new(move |wish, id| {
                if let Some(s) = me.upgrade() {
                    s.wished(wish, id);
                }
            }));
            let none = gtk::Label::builder().halign(gtk::Align::Center).valign(gtk::Align::Start).margin_top(178).build();
            none.add_css_class("shelf-none");
            let sheet = gtk::Overlay::builder().child(&row.root).build();
            row.root.set_margin_top(ROW as i32);
            head.root.set_margin_top(13);
            head.root.set_margin_start(16);
            head.root.set_margin_end(14);
            head.root.set_valign(gtk::Align::Start);
            sheet.add_overlay(&none);
            sheet.add_overlay(&head.root);
            Shelf {
                pane: Pane::new("history", &sheet),
                head,
                row,
                none,
                state: RefCell::default(),
                spot: Cell::default(),
                closed_at: Cell::new(None),
                after: RefCell::new(None),
                held: Cell::new(None),
                deletes: Cell::new(0),
            }
        });
        shelf.connect();
        shelf
    }

    fn connect(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        let with = move |f: fn(&Rc<Shelf>)| {
            let me = weak.clone();
            move || {
                if let Some(s) = me.upgrade() {
                    f(&s);
                }
            }
        };
        self.pane.connect_closed(with(|s| s.gone()));
        library::connect_changed(with(|s| s.refresh_if_open()));
        prefs::connect_changed(with(|s| s.refresh_if_open()));
        let refresh = with(|s| s.refresh_if_open());
        update::connect_status(move || {
            refresh();
            glib::ControlFlow::Continue
        });
        // Closes when another window takes the keyboard. Not for the large view, which lies over it.
        self.pane.connect_left(with(|s| {
            if s.state.borrow().away.is_none() {
                s.close();
            }
        }));
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let me = Rc::downgrade(self);
        keys.connect_key_pressed(move |_, key, _, mods| {
            let Some(s) = me.upgrade() else { return glib::Propagation::Proceed };
            let is_repeat = s.held.replace(Some(key)) == Some(key);
            // An open menu gets its own keys: Esc closes the menu, not the pane.
            if !menu_is_open() && s.key(key, mods, is_repeat) { glib::Propagation::Stop } else { glib::Propagation::Proceed }
        });
        let me = Rc::downgrade(self);
        keys.connect_key_released(move |_, _, _, _| {
            if let Some(s) = me.upgrade() {
                s.held.set(None);
            }
        });
        self.pane.window.add_controller(keys);
    }

    // ---- open and close ----

    fn open(self: &Rc<Self>) {
        let Some(geo) = toast::monitor_geometry() else { return };
        let (gx, gy) = (f64::from(geo.x()), f64::from(geo.y()));
        // Under the top bar and next to the dock. Until the next login after an update from 0.9 the helper cannot say
        // where those are: then the icon says how high the bar is, and both sides keep room for the dock of Ubuntu.
        let icon = helper::panel_anchor().unwrap_or((geo.x() + geo.width() / 2, geo.y() + 32));
        let (bar, icon) = (f64::from(icon.1) - gy, f64::from(icon.0) - gx);
        let whole = Rect::new(DOCK, bar, f64::from(geo.width()) - 2.0 * DOCK, 0.0);
        let area = helper::work_area(geo.x() + geo.width() / 2, geo.y() + geo.height() / 2).map_or(whole, |a| a.offset(-gx, -gy));
        let to = Rect::new(area.x + SIDE, area.y + GAP, area.w - 2.0 * SIDE, HEIGHT);
        let from = Rect::new(icon - 20.0, (bar - 26.0).max(0.0), 40.0, 24.0);
        self.spot.set(to.offset(gx, gy));
        self.held.set(None);
        self.state.borrow_mut().gone.clear();
        self.row.clear();
        // The folder may have changed while the overview was closed (Files, a terminal): look again.
        self.refresh(true);
        self.pane.open((geo.x(), geo.y()), (geo.width(), (to.max_y() + ROOM) as i32), from, to);
        self.head.search.grab_focus();
        let me = Rc::downgrade(self);
        glib::timeout_add_local_once(LANDED, move || {
            if let Some(s) = me.upgrade() {
                s.row.landed();
            }
        });
    }

    /// The sheet goes away; what was deleted is deleted now.
    fn close(self: &Rc<Self>) {
        if self.pane.is_open() {
            self.closed_at.set(Some(Instant::now()));
            self.flush();
            self.pane.close();
        }
    }

    /// Closes, and does `next` once it is out of sight: a screenshot must not show it.
    fn close_then(self: &Rc<Self>, next: impl FnOnce() + 'static) {
        self.after.replace(Some(Box::new(next)));
        self.close();
    }

    /// Out of sight: the next time starts clean.
    fn gone(self: &Rc<Self>) {
        let gone = std::mem::take(&mut self.state.borrow_mut().gone);
        self.state.replace(State { gone, ..State::default() });
        self.head.search.set_text("");
        self.head.hush();
        self.row.clear();
        if let Some(next) = self.after.take() {
            next();
        }
    }

    // ---- what is shown ----

    fn refresh_if_open(self: &Rc<Self>) {
        if self.pane.is_open() {
            self.refresh(false);
        }
    }

    /// Only captures still in the folder. Hidden, not forgotten: a file put back shows again, and a link on a hidden
    /// capture still comes down after its week.
    // Limit: one look at the disk per capture each time the overview opens or the history changes, fine for thousands.
    fn refresh(self: &Rc<Self>, from_start: bool) {
        let mut s = self.state.borrow_mut();
        let on_disk: Vec<CaptureRecord> =
            library::records().into_iter().filter(|r| !s.gone.contains(&r.id) && library::exists(r)).collect();
        let of = |k| on_disk.iter().filter(|r| r.kind == k).count();
        let counts =
            [on_disk.len(), of(CaptureKind::Screenshot), of(CaptureKind::Screencast), of(CaptureKind::Gif)];
        let found = history::filter(&on_disk, s.kind, &s.query, s.public_only);
        let size = naming::size(history::total_bytes(&found));
        s.plan = ShelfPlan::new(found, s.order, Utc::now(), &Local);
        if from_start || !s.plan.cards.iter().any(|c| Some(c.record.id) == s.picked) {
            s.picked = None;
        }
        self.none.set_visible(s.plan.cards.is_empty());
        self.none.set_text(&empty_text(&s.query, s.public_only));
        self.head.refresh(s.kind, s.order, s.public_only, counts, &size);
        let (plan, look) = (s.plan.clone(), dress(&s));
        drop(s);
        self.row.show(plan, look, from_start);
    }

    fn change(self: &Rc<Self>, f: impl FnOnce(&mut State)) {
        f(&mut self.state.borrow_mut());
        if self.pane.is_open() {
            self.refresh(true);
        }
    }

    fn mark(&self) {
        let look = dress(&self.state.borrow());
        self.row.mark(look);
    }

    fn say(&self, text: &str) {
        self.head.say(text, false, NOTE_TIME);
    }

    // ---- what the buttons do ----

    fn asked(self: &Rc<Self>, ask: Ask) {
        match ask {
            Ask::Kind(k) => self.change(|s| s.kind = k),
            Ask::Order(o) => self.change(|s| s.order = o),
            Ask::PublicOnly(on) => self.change(|s| s.public_only = on),
            Ask::Search(q) => self.change(|s| s.query = q),
            Ask::Undo => self.undo(),
            Ask::Folder => self.close_then(|| desktop::open_folder(&prefs::folder())),
            Ask::Update => self.close_then(update::check_now),
            Ask::Run(action) => self.close_then(move || {
                if let Some(app) = gtk::gio::Application::default() {
                    app.activate_action(action, None);
                }
            }),
        }
    }

    /// Runs what a card asks for when its file is still there, else says so and takes the card away.
    fn wished(self: &Rc<Self>, wish: Wish, id: Uuid) {
        let Some(r) = library::record(id) else { return };
        let needs_file = !matches!(wish, Wish::CopyLink | Wish::OpenLink | Wish::DeleteLink | Wish::CopyText | Wish::Delete);
        if needs_file && !library::exists(&r) {
            self.say("It was moved or deleted in Files");
            self.refresh(false);
            return;
        }
        let file = library::path(&r);
        match wish {
            Wish::Look => self.look(&r),
            Wish::Copy => {
                clipboard::copy_capture(&r);
                self.say("Copied, ready to paste");
            }
            Wish::OpenFile => desktop::open_file(&file),
            Wish::ShowInFolder => desktop::show_in_folder(&file),
            Wish::CopyFile => {
                clipboard::copy_file(&file);
                self.say("Copied, ready to paste");
            }
            Wish::CopyLink => {
                r.link.iter().for_each(|l| clipboard::copy_text(l));
                self.say("Link copied");
            }
            Wish::OpenLink => r.link.iter().for_each(|l| desktop::open_uri(l)),
            Wish::DeleteLink => library::delete_upload(&r),
            Wish::CreateLink => self.create_link(&r),
            Wish::Pin => capture::pin(&r, self.picture(r.id)),
            Wish::CopyText => {
                r.ocr_text.iter().for_each(|t| clipboard::copy_text(t));
                self.say("Text copied");
            }
            Wish::Trim => self.close_then(move || record::trim_window::open(&r)),
            Wish::Delete => self.delete(&r),
        }
    }

    /// Without a server the place to fill one in opens instead.
    fn create_link(self: &Rc<Self>, r: &CaptureRecord) {
        if library::amfora_config().is_none() {
            self.close_then(|| crate::ui::settings_window::show(Some("sharing")));
            return;
        }
        library::upload(r);
        // The button shows that it is busy.
        self.refresh(false);
    }

    // ---- the large view ----

    /// The picture leaves its card for the middle of the screen, and comes back to it.
    fn look(self: &Rc<Self>, r: &CaptureRecord) {
        let id = r.id;
        let [place, first, shown, trim, delete, closed] = std::array::from_fn(|_| Rc::downgrade(self));
        let home = Home {
            place: Box::new(move || place.upgrade()?.picture(id)),
            copy_place: Box::new(move |w, h| first.upgrade()?.new_place(w, h)),
            shown: Box::new(move || shown.upgrade().into_iter().for_each(|s| s.mark())),
            trim: Box::new(move |r| trim.upgrade().into_iter().for_each(|s| s.wished(Wish::Trim, r.id))),
            delete: Box::new(move |r| delete.upgrade().into_iter().for_each(|s| s.delete(r))),
            closed: Box::new(move |elsewhere| closed.upgrade().into_iter().for_each(|s| s.resume(elsewhere))),
        };
        // First: the large view takes the keyboard, which would close the overview.
        self.state.borrow_mut().away = Some(id);
        if !look::open(r, home) {
            self.state.borrow_mut().away = None;
        }
    }

    /// The large view is gone: the card has its picture again, and the overview the keyboard.
    fn resume(self: &Rc<Self>, elsewhere: bool) {
        self.state.borrow_mut().away = None;
        self.mark();
        if elsewhere {
            self.close();
        } else if self.pane.is_open() {
            helper::focus(&self.pane.window);
        }
    }

    /// Where the picture of a capture is on the desktop; None when it has no card in sight.
    fn picture(&self, id: Uuid) -> Option<Rect> {
        self.row.picture(id).filter(|_| self.pane.is_open()).map(|r| self.on_desktop(r))
    }

    /// Where the card of a new screenshot will be: the first one, when the row shows new screenshots at all.
    fn new_place(&self, w: u32, h: u32) -> Option<Rect> {
        let s = self.state.borrow();
        let shows = !s.public_only && s.query.is_empty() && s.order == Order::Date && s.kind.is_none_or(|k| k == CaptureKind::Screenshot);
        if !self.pane.is_open() || !shows || self.row.offset() >= 20.0 {
            return None;
        }
        let r = CaptureRecord::new(String::new(), CaptureKind::Screenshot, Utc::now(), 0, w, h, None);
        Some(self.on_desktop(self.row.first(shelf_plan::width(&r))))
    }

    fn on_desktop(&self, r: Rect) -> Rect {
        r.offset(self.spot.get().x, self.spot.get().y + ROW)
    }

    // ---- delete and undo ----

    /// Out of sight at once, really gone (to the Trash, and its link offline) when Undo is no longer there.
    fn delete(self: &Rc<Self>, r: &CaptureRecord) {
        // While its link is made or its video trimmed the library says why not.
        if library::is_uploading(r.id) || library::is_trimming(r.id) {
            library::delete(r);
            return;
        }
        self.flush();
        self.deletes.set(self.deletes.get().wrapping_add(1));
        let turn = self.deletes.get();
        let mut s = self.state.borrow_mut();
        let at = s.plan.cards.iter().position(|c| c.record.id == r.id);
        let was_picked = s.picked == Some(r.id);
        s.gone.insert(r.id);
        s.dropping = Some(r.id);
        s.deleting = Some((r.clone(), turn));
        drop(s);
        self.refresh(false);
        if let Some(at) = at.filter(|_| was_picked) {
            let mut s = self.state.borrow_mut();
            let next = s.plan.cards.get(at).or(s.plan.cards.last()).map(|c| c.record.id);
            s.picked = next;
            drop(s);
            self.mark();
        }
        self.head.say("Deleted", true, UNDO_TIME);
        let me = Rc::downgrade(self);
        glib::timeout_add_local_once(UNDO_TIME, move || {
            let Some(s) = me.upgrade() else { return };
            if s.state.borrow().deleting.as_ref().is_some_and(|(_, t)| *t == turn) {
                s.flush();
            }
        });
    }

    fn undo(self: &Rc<Self>) {
        let mut s = self.state.borrow_mut();
        let Some((r, _)) = s.deleting.take() else { return };
        s.gone.remove(&r.id);
        s.dropping = None;
        drop(s);
        self.refresh(false);
        self.head.hush();
        self.say("Back");
    }

    /// Does the delete that still waits.
    fn flush(&self) {
        let waiting = self.state.borrow_mut().deleting.take();
        if let Some((r, _)) = waiting {
            self.head.hush();
            library::delete(&r);
        }
    }
}

/// What the row shows of all this.
fn dress(s: &State) -> Look {
    Look {
        picked: s.picked,
        away: s.away,
        dropping: s.dropping,
        query: s.query.clone(),
        shows_size: s.order == Order::Size,
    }
}

fn empty_text(query: &str, public_only: bool) -> String {
    let q = query.trim();
    if !q.is_empty() {
        return format!("No capture contains \u{201C}{q}\u{201D}");
    }
    if public_only {
        return "No capture has a public link".into();
    }
    match Shortcut::parse(&prefs::shortcut("area")).map(|s| s.display()) {
        Some(keys) => format!("Nothing here yet. Press {keys} to make one."),
        None => "Nothing here yet".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_overview_says_why() {
        assert_eq!(empty_text(" invoice ", false), "No capture contains \u{201C}invoice\u{201D}");
        assert_eq!(empty_text("", true), "No capture has a public link");
        assert!(empty_text("", false).starts_with("Nothing here yet"));
    }
}

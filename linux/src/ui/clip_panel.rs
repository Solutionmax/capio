//! The clipboard list (Capio/ClipboardPanel.swift and ClipboardView.swift): opens in the middle of the screen with its
//! shortcut and nowhere else. Search on top, what was copied on the left, the picked one large on the right. It pastes
//! into the window you were in.
use crate::core::clip_look::{footer, frame};
use crate::core::clips::{Clip, ClipFilter, ClipKind};
use crate::core::geometry::{Rect, Size};
use crate::ui::clip_row::{self, Row};
use crate::ui::paint::{Edges, Glyph};
use crate::ui::pane::{Pane, ROOM};
use crate::ui::pane_parts::{Glider, Tabs, field, label, menu, menu_is_open, round, say};
use crate::ui::{clip_preview, desk, pane, pane_parts, style, toast};
use crate::{clips, helper, prefs};
use gtk::prelude::*;
use gtk::{gdk, glib};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::{Rc, Weak};
use uuid::Uuid;

mod keys;

/// From row to row, and how high and wide one is.
const PITCH: f64 = 58.0;
const HIGH: f64 = 56.0;
const EDGE: f64 = 6.0;
const LIST: i32 = 362;
/// What lies around the preview in the sheet: the list and its margins, the search, the buttons.
const BESIDE: f64 = 400.0;
const ABOVE: f64 = 78.0;
const BELOW: f64 = 68.0;
/// So many rows have a digit, and come in one after the other when the list opens.
const DIGITS: usize = 9;
/// The small pill the list grows out of.
const PILL: (f64, f64) = (160.0, 50.0);

const CSS: &str = "
.capio-field.clip-find { border-radius: 25px; padding: 0 17px; }
.capio-field.clip-find text { font-size: 18px; min-height: 50px; }
.clip-list, .clip-list viewport { background: none; }
.clip-glow { border-radius: 18px; background-color: @seg_on; box-shadow: 0 4px 8px rgba(0,0,0,0.12); }
.clip-foot { font-size: 13px; }
button.capio-btn.words { padding: 0 12px; }
button.capio-btn.words .key { font-size: 13px; font-weight: 500; color: @pane_mute; }
";

#[derive(Default)]
struct State {
    filter: Option<ClipFilter>,
    query: String,
    /// The clips on the list, and which one is picked.
    shown: Vec<Clip>,
    picked: usize,
    total: usize,
}

struct Buttons {
    all: gtk::Box,
    pin: gtk::Button,
    plain: gtk::Button,
    plain_text: gtk::Label,
    go: gtk::Button,
    go_text: gtk::Label,
}

struct Panel {
    pane: Rc<Pane>,
    search: gtk::Text,
    tabs: Tabs<ClipFilter>,
    scroller: gtk::ScrolledWindow,
    glow: Rc<Glider>,
    fixed: gtk::Fixed,
    none: gtk::Label,
    card: gtk::Box,
    /// How large the preview is.
    room: Cell<Size>,
    summary: gtk::Label,
    buttons: Buttons,
    state: RefCell<State>,
    /// The rows in sight.
    live: RefCell<HashMap<Uuid, Row>>,
    /// What the preview shows.
    large: RefCell<Option<Clip>>,
    /// Where the pointer was: a row that comes under a pointer that does not move is not picked by it.
    pointer: Cell<Option<(f64, f64)>>,
    lands: Cell<bool>,
    held: Cell<Option<gdk::Key>>,
}

thread_local! {
    static PANEL: RefCell<Option<Rc<Panel>>> = const { RefCell::new(None) };
}

/// The shortcut: opens the list, or closes it. Without "Remember the clipboard" (someone ran `capio --clipboard`) it
/// opens the setting instead.
pub fn toggle() {
    if !prefs::get().clip_on {
        crate::ui::settings_window::show(Some("clipboard"));
        return;
    }
    let panel = PANEL.with(|p| p.borrow_mut().get_or_insert_with(Panel::new).clone());
    if panel.pane.is_open() { panel.pane.close() } else { panel.open() }
}

/// `f` with the panel, when it still exists.
fn with(me: &Weak<Panel>, f: impl Fn(&Rc<Panel>) + 'static) -> impl Fn() + 'static {
    let me = me.clone();
    move || {
        if let Some(p) = me.upgrade() {
            f(&p);
        }
    }
}

impl Panel {
    fn new() -> Rc<Panel> {
        pane::at_quit(|| drop(PANEL.take()));
        let rows: String = (0..DIGITS)
            .map(|i| {
                let spring = "cubic-bezier(0.3, 1.4, 0.5, 1)";
                format!(".capio-glass.shown .clip-row.in-{i} {{ animation: clip-in 400ms {spring} {}ms backwards; }}\n", 90 + 26 * i)
            })
            .collect();
        // First: GTK lets the sheet that was loaded last win, also from a more exact rule.
        pane_parts::load();
        style::add(&format!("{CSS}{}{}{rows}", clip_row::CSS, clip_preview::CSS));
        let panel = Rc::new_cyclic(|me: &Weak<Panel>| {
            let (find, search) = field("Search what you copied", 22);
            find.add_css_class("clip-find");
            let tab = me.clone();
            let tabs = Tabs::new(&ClipFilter::ALL, true, move |f| {
                if let Some(p) = tab.upgrade() {
                    p.change(|s| s.filter = Some(f));
                }
            });
            let fixed = gtk::Fixed::new();
            let glow = Glider::new(&fixed, "clip-glow");
            let scroller =
                gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::Never).vscrollbar_policy(gtk::PolicyType::External).build();
            scroller.set_child(Some(&glow.root));
            scroller.add_css_class("clip-list");
            let none = gtk::Label::builder().wrap(true).justify(gtk::Justification::Center).css_classes(["clip-none", "dim"]).build();
            let card = gtk::Box::new(gtk::Orientation::Vertical, 0);
            card.add_css_class("clip-card");
            card.set_overflow(gtk::Overflow::Hidden);
            let (summary, buttons) = (label("", "clip-foot dim"), Buttons::new(me));
            summary.set_hexpand(true);
            let sheet = sheet(&find, &tabs.glider.root, &scroller, &none, &card, &summary, &buttons.all);
            Panel {
                pane: Pane::new("clipboard", &sheet),
                search,
                tabs,
                scroller,
                glow,
                fixed,
                none,
                card,
                room: Cell::default(),
                summary,
                buttons,
                state: RefCell::default(),
                live: RefCell::default(),
                large: RefCell::default(),
                pointer: Cell::new(None),
                lands: Cell::new(true),
                held: Cell::new(None),
            }
        });
        panel.connect();
        panel
    }

    fn connect(self: &Rc<Self>) {
        let me = Rc::downgrade(self);
        self.pane.connect_closed(with(&me, |p| p.clear()));
        clips::connect_changed(with(&me, |p| {
            if p.pane.is_open() {
                p.refresh();
            }
        }));
        let changed = with(&me, |p| {
            let q = p.search.text().to_string();
            p.change(|s| s.query = q);
        });
        self.search.connect_changed(move |_| changed());
        let scrolled = with(&me, |p| p.sync());
        self.scroller.vadjustment().connect_value_changed(move |_| scrolled());
        // Not in the middle of GTK giving everything its place.
        let sized = Rc::new(with(&me, |p| p.sync()));
        self.scroller.vadjustment().connect_page_size_notify(move |_| {
            let sized = sized.clone();
            glib::idle_add_local_once(move || sized());
        });
        // Closes when another window takes the keyboard.
        self.pane.connect_left(with(&me, |p| p.pane.close()));
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let on = me.clone();
        keys.connect_key_pressed(move |_, key, _, mods| {
            let Some(p) = on.upgrade() else { return glib::Propagation::Proceed };
            let is_repeat = p.held.replace(Some(key)) == Some(key);
            // An open menu gets its own keys: Esc closes the menu, not the pane.
            if !menu_is_open() && p.key(key, mods, is_repeat) { glib::Propagation::Stop } else { glib::Propagation::Proceed }
        });
        keys.connect_key_released(move |_, _, _, _| {
            if let Some(p) = me.upgrade() {
                p.held.set(None);
            }
        });
        self.pane.window.add_controller(keys);
    }

    /// On the screen with the mouse, a little above its middle.
    fn open(self: &Rc<Self>) {
        const BAR: f64 = 32.0;
        let Some(geo) = helper::pointer().and_then(desk::at).or_else(toast::monitor_geometry) else { return };
        let (x, y, w, h) = (f64::from(geo.x()), f64::from(geo.y()), f64::from(geo.width()), f64::from(geo.height()));
        let area = helper::work_area(geo.x() + geo.width() / 2, geo.y() + geo.height() / 2);
        let spot = frame(&area.unwrap_or(Rect::new(x, y + BAR, w, h - BAR)));
        let to = Rect::new(ROOM, ROOM, spot.w, spot.h);
        let from = Rect::new(to.mid_x() - PILL.0 / 2.0, to.mid_y() - PILL.1 / 2.0, PILL.0, PILL.1);
        self.room.set(Size::new(spot.w - BESIDE, spot.h - ABOVE - BELOW));
        self.pointer.set(None);
        self.held.set(None);
        self.refresh();
        let size = ((spot.w + 2.0 * ROOM) as i32, (spot.h + 2.0 * ROOM) as i32);
        self.pane.open(((spot.x - ROOM) as i32, (spot.y - ROOM) as i32), size, from, to);
        self.search.grab_focus();
        self.lands.set(false);
    }

    /// Out of sight: the next time starts clean, and nothing that was copied stays in the window.
    fn clear(self: &Rc<Self>) {
        self.state.replace(State::default());
        self.search.set_text("");
        for (_, row) in self.live.borrow_mut().drain() {
            self.fixed.remove(&row.root);
        }
        self.large.replace(None);
        clip_preview::show(&self.card, None, self.room.get());
        self.glow.follow(|| None);
        self.lands.set(true);
    }

    // ---- what is shown ----

    fn change(self: &Rc<Self>, f: impl FnOnce(&mut State)) {
        f(&mut self.state.borrow_mut());
        if self.pane.is_open() {
            self.state.borrow_mut().picked = 0;
            self.state.borrow_mut().shown.clear();
            self.scroller.vadjustment().set_value(0.0);
            self.refresh();
        }
    }

    /// The picked one stays picked when it moves (pinned, or something new is copied); the row stays picked when it goes.
    fn refresh(self: &Rc<Self>) {
        let mut s = self.state.borrow_mut();
        let filter = s.filter.unwrap_or(ClipFilter::All);
        let was = s.shown.get(s.picked).map(|c| c.id);
        let (shown, total) = clips::with(|c| (c.shown(filter, &s.query).into_iter().cloned().collect::<Vec<_>>(), c.items.len()));
        s.picked = shown.iter().position(|c| Some(c.id) == was).unwrap_or(s.picked.min(shown.len().saturating_sub(1)));
        (s.shown, s.total) = (shown, total);
        self.none.set_text(&empty_text(&s.query));
        self.none.set_visible(s.shown.is_empty());
        self.scroller.set_visible(!s.shown.is_empty());
        self.fixed.set_size_request(-1, (s.shown.len() as f64 * PITCH - (PITCH - HIGH) + 2.0 * EDGE) as i32);
        self.scroller.vadjustment().set_upper(s.shown.len() as f64 * PITCH + 2.0 * EDGE);
        self.summary.set_text(&footer(total, prefs::get().clip_days));
        drop(s);
        self.tabs.show(filter);
        self.show_picked();
    }

    /// The glow, the preview and the buttons follow what is picked.
    fn show_picked(self: &Rc<Self>) {
        let s = self.state.borrow();
        let clip = s.shown.get(s.picked).cloned();
        let glow = clip.as_ref().map(|_| Rect::new(EDGE, EDGE + s.picked as f64 * PITCH, f64::from(LIST) - 2.0 * EDGE, HIGH));
        drop(s);
        self.glow.follow(move || glow);
        if *self.large.borrow() != clip {
            clip_preview::show(&self.card, clip.as_ref(), self.room.get());
            self.large.replace(clip.clone());
        }
        self.buttons.show(clip.as_ref());
        self.sync();
    }

    /// The rows in sight, and only those.
    fn sync(self: &Rc<Self>) {
        let s = self.state.borrow();
        let bar = self.scroller.vadjustment();
        let (top, high) = (bar.value(), bar.page_size().max(PITCH * DIGITS as f64));
        let first = ((top / PITCH) as usize).saturating_sub(1).min(s.shown.len());
        let last = (((top + high) / PITCH) as usize + 2).min(s.shown.len());
        let seen = &s.shown[first..last];
        let mut live = self.live.borrow_mut();
        live.retain(|_, row| {
            let stays = seen.contains(&row.clip);
            if !stays {
                self.fixed.remove(&row.root);
            }
            stays
        });
        for (i, clip) in seen.iter().enumerate().map(|(i, c)| (first + i, c)) {
            let y = EDGE + i as f64 * PITCH;
            let row = live.entry(clip.id).or_insert_with(|| {
                let row = self.row(clip);
                if self.lands.get() && i < DIGITS {
                    row.root.add_css_class(&format!("in-{i}"));
                }
                self.fixed.put(&row.root, EDGE, y);
                row
            });
            self.fixed.move_(&row.root, EDGE, y);
            row.show(i == s.picked, Some(i + 1).filter(|n| s.query.is_empty() && *n <= DIGITS));
        }
    }

    fn row(self: &Rc<Self>, clip: &Clip) -> Row {
        let (row, id) = (Row::new(clip), clip.id);
        row.root.set_size_request(LIST - 2 * EDGE as i32, HIGH as i32);
        let motion = gtk::EventControllerMotion::new();
        let point = {
            let me = Rc::downgrade(self);
            move |c: &gtk::EventControllerMotion| {
                let Some((p, at)) = me.upgrade().zip(c.current_event().and_then(|e| e.position())) else { return };
                if p.pointer.replace(Some(at)).is_some_and(|was| was != at) {
                    p.pick(p.state.borrow().shown.iter().position(|c| c.id == id));
                }
            }
        };
        let p = point.clone();
        motion.connect_enter(move |c, _, _| p(c));
        motion.connect_motion(move |c, _, _| point(c));
        row.root.add_controller(motion);
        let (click, me) = (gtk::GestureClick::new(), Rc::downgrade(self));
        click.connect_released(move |_, _, _, _| {
            if let Some(p) = me.upgrade() {
                p.take(p.clip(id));
            }
        });
        row.root.add_controller(click);
        let (click, me) = (gtk::GestureClick::builder().button(gdk::BUTTON_SECONDARY).build(), Rc::downgrade(self));
        click.connect_pressed(move |_, _, x, y| {
            if let Some(p) = me.upgrade() {
                p.menu(id, (x, y));
            }
        });
        row.root.add_controller(click);
        row
    }

    fn menu(self: &Rc<Self>, id: Uuid, at: (f64, f64)) {
        let Some(clip) = self.clip(id) else { return };
        let live = self.live.borrow();
        let Some(row) = live.get(&id) else { return };
        let does = |f: fn(&Rc<Panel>, Uuid)| {
            let me = Rc::downgrade(self);
            Some(Box::new(move || {
                if let Some(p) = me.upgrade() {
                    f(&p, id);
                }
            }) as Box<dyn Fn()>)
        };
        let pastes = prefs::get().clip_paste;
        let take = does(|p, id| p.take(p.clip(id)));
        let plain = does(|p, id| p.take(p.clip(id))).filter(|_| clip.kind == ClipKind::Text);
        let first = vec![
            (if pastes { "Paste" } else { "Copy" }, take),
            (if pastes { "Paste as Plain Text" } else { "Copy as Plain Text" }, plain),
        ];
        let second = vec![
            (if clip.pinned { "Unpin" } else { "Pin" }, does(|_, id| clips::toggle_pin(id))),
            ("Delete", does(|_, id| clips::remove(id))),
        ];
        menu(&row.root, at, vec![first, second]);
    }
}

impl Buttons {
    fn new(me: &Weak<Panel>) -> Buttons {
        let words = |text: &gtk::Label, key: &str| {
            let face = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            face.append(text);
            face.append(&gtk::Label::builder().label(key).css_classes(["key"]).build());
            gtk::Button::builder().child(&face).focus_on_click(false).build()
        };
        let pin = round(Glyph::Pin, 19, "Pin", "");
        let delete = round(Glyph::Trash, 19, "Delete  Ctrl Backspace", "");
        let (plain_text, go_text) = (gtk::Label::new(None), gtk::Label::new(None));
        let (plain, go) = (words(&plain_text, "\u{21E7}\u{23CE}"), words(&go_text, "\u{23CE}"));
        ["capio-btn", "words"].iter().for_each(|c| plain.add_css_class(c));
        go.add_css_class("capio-go");
        let on = |b: &gtk::Button, f: fn(&Rc<Panel>)| {
            let f = with(me, f);
            b.connect_clicked(move |_| f());
        };
        on(&pin, |p| p.pin_picked());
        on(&delete, |p| {
            if let Some(c) = p.picked() {
                clips::remove(c.id);
            }
        });
        // The list only keeps text without fonts and colours here, so both paste the same.
        on(&plain, |p| p.take(p.picked()));
        on(&go, |p| p.take(p.picked()));
        let all = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        [&pin, &delete, &plain, &go].iter().for_each(|b| all.append(*b));
        Buttons { all, pin, plain, plain_text, go, go_text }
    }

    fn show(&self, clip: Option<&Clip>) {
        let pastes = prefs::get().clip_paste;
        self.all.set_sensitive(clip.is_some());
        let is_pinned = clip.is_some_and(|c| c.pinned);
        say(&self.pin, if is_pinned { "Unpin  Ctrl P" } else { "Keep, pinned on top  Ctrl P" });
        if is_pinned { self.pin.add_css_class("soft-on") } else { self.pin.remove_css_class("soft-on") }
        self.plain.set_sensitive(clip.is_some_and(|c| c.kind == ClipKind::Text));
        self.plain_text.set_text(if pastes { "Paste as plain text" } else { "Copy as plain text" });
        self.plain.set_tooltip_text(Some("Without fonts and colours"));
        self.go_text.set_text(if pastes { "Paste" } else { "Copy" });
        self.go.set_tooltip_text(Some(if pastes { "Paste where you were" } else { "Put it on the clipboard" }));
    }
}

/// Search on top, the list and the preview next to each other, the buttons below.
fn sheet(
    find: &gtk::Box,
    tabs: &gtk::Overlay,
    list: &gtk::ScrolledWindow,
    none: &gtk::Label,
    card: &gtk::Box,
    summary: &gtk::Label,
    buttons: &gtk::Box,
) -> gtk::Box {
    let margins = |w: &gtk::Widget, (top, end, bottom, start)| {
        w.set_margin_top(top);
        w.set_margin_end(end);
        w.set_margin_bottom(bottom);
        w.set_margin_start(start);
    };
    let left = gtk::Box::new(gtk::Orientation::Vertical, 4);
    left.set_size_request(LIST, -1);
    tabs.set_halign(gtk::Align::Start);
    tabs.set_margin_start(6);
    left.append(tabs);
    let rows = Edges::list(list);
    rows.set_vexpand(true);
    let under = gtk::Overlay::builder().child(&rows).build();
    none.set_can_target(false);
    under.add_overlay(none);
    left.append(&under);
    card.set_hexpand(true);
    card.set_margin_bottom(16);
    let middle = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    middle.set_vexpand(true);
    middle.append(&left);
    middle.append(card);
    let foot = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    foot.append(summary);
    foot.append(buttons);
    let sheet = gtk::Box::new(gtk::Orientation::Vertical, 0);
    margins(find.upcast_ref(), (16, 16, 12, 16));
    margins(middle.upcast_ref(), (0, 16, 0, 10));
    margins(foot.upcast_ref(), (0, 16, 12, 18));
    [find, &middle, &foot].iter().for_each(|b| sheet.append(*b));
    sheet
}

fn empty_text(query: &str) -> String {
    match query.trim() {
        "" => "Nothing here yet".into(),
        q => format!("Nothing you copied contains \u{201C}{q}\u{201D}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_list_says_why() {
        assert_eq!(empty_text(" "), "Nothing here yet");
        assert_eq!(empty_text(" iban "), "Nothing you copied contains \u{201C}iban\u{201D}");
    }
}

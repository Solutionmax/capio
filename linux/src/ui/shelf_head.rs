//! The top of the overview (ShelfHeader in Capio/ShelfView.swift): what to show, the search, what just happened, and
//! everything that starts a capture.
use crate::core::history::CaptureKind;
use crate::core::shelf_plan::Order;
use crate::core::shortcuts::Shortcut;
use crate::ui::paint::Glyph;
use crate::ui::pane_parts::{Tabs, field, label, round, say, set_menu_open};
use crate::ui::update;
use crate::prefs;
use gtk::prelude::*;
use gtk::{gio, glib};
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

pub const CSS: &str = "
.shelf-options { all: unset; }
.shelf-options > button { all: unset; min-width: 38px; min-height: 38px; border-radius: 19px; }
.shelf-options > button:hover { background-color: alpha(currentColor, 0.11); }
.shelf-options > button:focus-visible { outline: 2px solid @accent_text; }
.shelf-options.on > button { color: @accent_text; }
.shelf-note { font-size: 14px; font-weight: 500; opacity: 0; transform: translateY(8px); transition: opacity 180ms ease-out; }
.shelf-note.shown { opacity: 1; transform: none; transition: opacity 180ms ease-out, transform 300ms cubic-bezier(0.3, 1.4, 0.5, 1); }
.shelf-note button { all: unset; padding: 4px 6px; border-radius: 8px; font-weight: 600; text-decoration: underline; }
.shelf-note button:hover { background-color: alpha(currentColor, 0.1); }
.shelf-note button:focus-visible { outline: 2px solid @accent_text; }
button.shelf-update { all: unset; min-height: 36px; padding: 0 12px; border-radius: 18px; font-size: 14px; font-weight: 600;
  background-color: alpha(currentColor, 0.08); }
button.shelf-update:hover { background-color: alpha(currentColor, 0.15); }
button.shelf-update:focus-visible { outline: 2px solid @accent_text; }
.shelf-dot { min-width: 8px; min-height: 8px; border-radius: 4px; background: @accent; }
";

/// What someone wants from the top of the overview.
#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    Kind(Option<CaptureKind>),
    Order(Order),
    PublicOnly(bool),
    Search(String),
    Undo,
    Folder,
    Update,
    /// An action of the app: "area", "again", "text" and so on.
    Run(&'static str),
}

const KINDS: [(Option<CaptureKind>, &str); 4] = [
    (None, "All"),
    (Some(CaptureKind::Screenshot), "Images"),
    (Some(CaptureKind::Screencast), "Videos"),
    (Some(CaptureKind::Gif), "GIFs"),
];

pub struct Head {
    pub root: gtk::Box,
    pub search: gtk::Text,
    tabs: Tabs<Option<CaptureKind>>,
    options: gtk::MenuButton,
    actions: gio::SimpleActionGroup,
    folder: gio::Menu,
    note: gtk::Box,
    note_text: gtk::Label,
    undo: gtk::Button,
    /// Counts the notes: the end of an earlier one leaves the next alone.
    notes: Cell<u32>,
    update: gtk::Button,
    update_text: gtk::Label,
    starts: Vec<(gtk::Button, &'static str, &'static str)>,
}

impl Head {
    pub fn new(ask: Rc<dyn Fn(Ask)>) -> Rc<Head> {
        crate::ui::style::add(CSS);
        let root = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        root.set_size_request(-1, 42);
        let a = ask.clone();
        let tabs = Tabs::new(&KINDS, false, move |k| a(Ask::Kind(k)));
        root.append(&tabs.glider.root);

        let (box_, search) = field("Search text in captures", 18);
        box_.set_size_request(140, 38);
        box_.set_valign(gtk::Align::Center);
        // As wide as a line of words, not as the sheet; the space is for what just happened.
        box_.set_hexpand(false);
        let a = ask.clone();
        search.connect_changed(move |t| a(Ask::Search(t.text().to_string())));
        let (options, actions, folder) = options(&ask);
        let find = gtk::Box::new(gtk::Orientation::Horizontal, 4);
        find.append(&box_);
        find.append(&options);
        search.set_width_chars(8);
        search.set_max_width_chars(28);
        root.append(&find);

        let (note, note_text, undo) = note(&ask);
        root.append(&note);
        let (update, update_text) = chip(&ask);
        root.append(&update);
        let starts = starts(&ask);
        root.append(&starts[0].0);
        let rounds = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        starts[1..].iter().for_each(|(b, ..)| rounds.append(b));
        root.append(&rounds);
        [tabs.glider.root.upcast_ref::<gtk::Widget>(), find.upcast_ref(), update.upcast_ref(), rounds.upcast_ref()]
            .iter()
            .for_each(|w| w.set_valign(gtk::Align::Center));
        let head = Head {
            root,
            search,
            tabs,
            options,
            actions,
            folder,
            note,
            note_text,
            undo,
            notes: Cell::new(0),
            update,
            update_text,
            starts,
        };
        Rc::new(head)
    }

    /// Everything as it is now: the numbers, the keys in the tooltips, an update that waits.
    pub fn refresh(&self, kind: Option<CaptureKind>, order: Order, public_only: bool, counts: [usize; 4], size: &str) {
        KINDS.iter().zip(counts).for_each(|((k, _), n)| self.tabs.count(*k, n));
        self.tabs.show(kind);
        let set = |name: &str, v: glib::Variant| self.actions.change_action_state(name, &v);
        set("order", if order == Order::Size { "size" } else { "date" }.to_variant());
        set("public", public_only.to_variant());
        if public_only || order != Order::Date { self.options.add_css_class("on") } else { self.options.remove_css_class("on") }
        self.folder.remove_all();
        self.folder.append(Some(&format!("Open Capio Folder ({size})")), Some("shelf.folder"));
        for (b, words, action) in &self.starts {
            let keys = Shortcut::parse(&prefs::shortcut(action)).map(|s| s.display());
            say(b, &keys.map_or(words.to_string(), |k| format!("{words}  {k}")));
        }
        let version = update::waiting();
        self.update.set_visible(version.is_some());
        if let Some(v) = version {
            self.update_text.set_text(&format!("Update {v}"));
            say(&self.update, &format!("See what is new in {v}"));
        }
    }

    /// Says what just happened, next to the search.
    pub fn say(self: &Rc<Self>, text: &str, can_undo: bool, time: Duration) {
        self.note_text.set_text(text);
        self.undo.set_visible(can_undo);
        self.note.set_can_target(can_undo);
        self.note.add_css_class("shown");
        self.root.announce(text, gtk::AccessibleAnnouncementPriority::Medium);
        self.notes.set(self.notes.get().wrapping_add(1));
        let (me, turn) = (Rc::downgrade(self), self.notes.get());
        glib::timeout_add_local_once(time, move || {
            if let Some(h) = me.upgrade().filter(|h| h.notes.get() == turn) {
                h.hush();
            }
        });
    }

    /// Nothing to say any more, and nothing to undo.
    pub fn hush(&self) {
        self.notes.set(self.notes.get().wrapping_add(1));
        self.note.remove_css_class("shown");
        self.note.set_can_target(false);
        self.undo.set_visible(false);
    }
}

/// Order, only what is public, and the folder with what it holds.
fn options(ask: &Rc<dyn Fn(Ask)>) -> (gtk::MenuButton, gio::SimpleActionGroup, gio::Menu) {
    let group = gio::SimpleActionGroup::new();
    let order = gio::SimpleAction::new_stateful("order", Some(glib::VariantTy::STRING), &"date".to_variant());
    let a = ask.clone();
    order.connect_activate(move |_, v| {
        let by_size = v.and_then(|v| v.str()) == Some("size");
        a(Ask::Order(if by_size { Order::Size } else { Order::Date }));
    });
    let public = gio::SimpleAction::new_stateful("public", None, &false.to_variant());
    let a = ask.clone();
    public.connect_activate(move |action, _| {
        a(Ask::PublicOnly(!action.state().and_then(|s| s.get::<bool>()).unwrap_or(false)));
    });
    let folder = gio::SimpleAction::new("folder", None);
    let a = ask.clone();
    folder.connect_activate(move |_, _| a(Ask::Folder));
    [order.upcast_ref::<gio::Action>(), public.upcast_ref(), folder.upcast_ref()].iter().for_each(|a| group.add_action(*a));

    let (menu, orders, link, place) = (gio::Menu::new(), gio::Menu::new(), gio::Menu::new(), gio::Menu::new());
    orders.append(Some("Newest First"), Some("shelf.order::date"));
    orders.append(Some("Largest First"), Some("shelf.order::size"));
    link.append(Some("Only with a Public Link"), Some("shelf.public"));
    [&orders, &link, &place].iter().for_each(|s| menu.append_section(None, *s));
    let button = gtk::MenuButton::builder().menu_model(&menu).child(&Glyph::Options.image(18)).build();
    button.add_css_class("shelf-options");
    button.insert_action_group("shelf", Some(&group));
    say(&button, "Order and links");
    button.connect_active_notify(|b| set_menu_open(b.is_active()));
    (button, group, place)
}

fn note(ask: &Rc<dyn Fn(Ask)>) -> (gtk::Box, gtk::Label, gtk::Button) {
    let note = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    note.add_css_class("shelf-note");
    note.set_hexpand(true);
    note.set_halign(gtk::Align::End);
    note.set_valign(gtk::Align::Center);
    let (text, undo) = (label("", ""), gtk::Button::with_label("Undo"));
    say(&undo, "Undo delete");
    undo.set_focus_on_click(false);
    undo.set_visible(false);
    let a = ask.clone();
    undo.connect_clicked(move |_| a(Ask::Undo));
    note.append(&text);
    note.append(&undo);
    (note, text, undo)
}

/// A new version waits.
fn chip(ask: &Rc<dyn Fn(Ask)>) -> (gtk::Button, gtk::Label) {
    let (row, text) = (gtk::Box::new(gtk::Orientation::Horizontal, 8), gtk::Label::new(None));
    let dot = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    dot.add_css_class("shelf-dot");
    dot.set_valign(gtk::Align::Center);
    row.append(&dot);
    row.append(&text);
    let b = gtk::Button::builder().child(&row).focus_on_click(false).visible(false).build();
    b.add_css_class("shelf-update");
    let a = ask.clone();
    b.connect_clicked(move |_| a(Ask::Update));
    (b, text)
}

/// The big button first, then the round ones.
fn starts(ask: &Rc<dyn Fn(Ask)>) -> Vec<(gtk::Button, &'static str, &'static str)> {
    let face = gtk::Box::new(gtk::Orientation::Horizontal, 9);
    face.append(&Glyph::Camera.image(19));
    face.append(&gtk::Label::new(Some("Screenshot")));
    let go = gtk::Button::builder().child(&face).focus_on_click(false).build();
    go.add_css_class("capio-go");
    go.set_valign(gtk::Align::Center);
    let all = vec![
        (go, "Select an area", "area"),
        (round(Glyph::Again, 20, "Same area again", ""), "Same area again", "again"),
        (round(Glyph::Words, 20, "Text or QR code", ""), "Text or QR code", "text"),
        (round(Glyph::Page, 20, "Full page", ""), "Full page", "full-page"),
        (round(Glyph::Video, 20, "Record video", ""), "Record video", "screencast"),
        (round(Glyph::Gif, 20, "Record GIF", ""), "Record GIF", "gif"),
        (round(Glyph::Steps, 20, "Step guide", ""), "Step guide", "guide"),
        (round(Glyph::Settings, 20, "Settings", ""), "Settings", "settings"),
    ];
    for (b, _, action) in &all {
        let (a, action) = (ask.clone(), *action);
        b.connect_clicked(move |_| a(Ask::Run(action)));
    }
    all
}

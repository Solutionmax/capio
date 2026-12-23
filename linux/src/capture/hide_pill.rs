//! Mirrors Capio/HidePill.swift: "6 private details, Hide" at the top right corner of a picture; when they are hidden it says
//! how many, with a menu of what. Over the selection and over the large view: a child of their `gtk::Overlay`, which has to
//! ask `place` where it goes.
use super::glass::{self, Glyph, Look, Moved, animate};
use super::hide_model::HideModel;
use super::icons::Icon;
use crate::core::geometry::{Rect, Size};
use crate::core::place::bar;
use crate::core::private_details::PrivateKind;
use crate::core::spring::Spring;
use gtk::gdk;
use gtk::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

const HEIGHT: f64 = 34.0;
const MENU_ROOM: f64 = 350.0;

const CSS: &str = r#"
.capio-hud.capio-hide { min-height: 34px; padding: 0 4px 0 11px; border-radius: 17px; font-size: 13px; font-weight: 600; font-feature-settings: "tnum"; }
.capio-hide .ok { color: @hud_ok; }
.capio-hide button.capio-go { min-height: 26px; padding: 0 11px; border-radius: 13px; font-size: 13px; box-shadow: inset 0 0 0 0.5px rgba(255,255,255,0.3); }
.capio-hide button.capio-go .key { font-size: 12px; }
.capio-hide button.capio-btn { min-width: 28px; min-height: 26px; border-radius: 13px; }
.capio-hud.capio-hide-menu { padding: 8px 8px 4px 8px; border-radius: 22px; font-size: 14px; font-weight: 500; }
.capio-hide button.capio-btn .chevron { transition: transform 200ms ease-out; }
.capio-hide button.capio-btn.up .chevron { transform: rotate(180deg); }
.capio-hide-menu .row { min-height: 40px; padding: 0 6px 0 11px; }
.capio-hide-menu .count { font-size: 13px; font-weight: 600; font-feature-settings: "tnum"; }
.capio-hide-menu .line { min-height: 1px; margin: 6px 11px 0 11px; background-color: rgba(255,255,255,0.13); }
.capio-hide-menu .note { margin: 10px 11px; font-size: 12.5px; font-weight: 400; }
.capio-hide-menu switch {
  min-width: 36px; min-height: 22px; padding: 3px 5px; border-radius: 14px; border: none; color: transparent;
  background: rgba(255,255,255,0.12); box-shadow: inset 0 0 0 1px rgba(255,255,255,0.16); transition: background-color 200ms;
  outline: 2px solid transparent; outline-offset: 2px;
}
.capio-hide-menu switch:checked { background: @switch_on; box-shadow: none; }
.capio-hide-menu switch:focus-visible { outline-color: @accent_lit; }
.capio-hide-menu switch > slider {
  min-width: 22px; min-height: 22px; margin: 0 -2px; border-radius: 11px; border: none; background: white;
  box-shadow: 0 1px 4px rgba(0,0,0,0.3); outline: none;
}
.capio-hide-menu switch > image { min-width: 0; min-height: 0; -gtk-icon-size: 1px; opacity: 0; margin: 0; padding: 0; }
"#;

/// What the pill asks for; whoever shows the picture has the model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ask {
    Hide,
    /// The pointer is on Hide.
    Aim(bool),
    Menu(bool),
    Kind(PrivateKind, bool),
}

type OnAsk = Rc<dyn Fn(Ask)>;

/// Something that comes and goes: from a little smaller, and `rise` lower.
struct Pop {
    host: Moved,
    small: f64,
    rise: f64,
    open: Cell<Spring>,
    runs: Cell<bool>,
}

impl Pop {
    fn new(child: &impl IsA<gtk::Widget>, small: f64, rise: f64) -> Rc<Pop> {
        let host = Moved::new(child);
        host.set_visible(false);
        Rc::new(Pop { host, small, rise, open: Cell::new(Spring::new(0.0)), runs: Cell::new(false) })
    }

    fn is_open(&self) -> bool {
        self.open.get().target > 0.0
    }

    fn show(self: &Rc<Self>, on: bool, origin: (f64, f64)) {
        if on {
            self.host.set_look(Look { origin, ..self.host.look() });
        }
        if self.is_open() == on {
            return;
        }
        if on {
            self.host.set_visible(true);
        }
        self.host.set_can_target(on);
        self.open.set(if on { self.open.get().going(100.0, 0.32, 0.76, 0.0) } else { self.open.get().going(0.0, 0.14, 0.999, 0.0) });
        if self.runs.replace(true) {
            return;
        }
        let me = self.clone();
        let step = move |dt| {
            let s = me.open.get().stepped(dt);
            me.open.set(s);
            let part = s.value / 100.0;
            let look = Look { scale: me.small + (1.0 - me.small) * part, y: me.rise * (1.0 - part), opacity: part.clamp(0.0, 1.0), ..me.host.look() };
            me.host.set_look(look);
            if s.is_at_rest() {
                me.host.set_visible(s.target > 0.0);
                me.runs.set(false);
            }
            s.is_at_rest()
        };
        // On its parent: what is not visible has no frames.
        match self.host.parent() {
            Some(p) => animate(&p, step),
            None => animate(&self.host, step),
        }
    }
}

struct Row {
    kind: PrivateKind,
    widget: gtk::Box,
    count: gtk::Label,
    switch: gtk::Switch,
}

pub struct HidePill {
    pub widget: gtk::Box,
    pill: gtk::Box,
    whole: Rc<Pop>,
    menu: Rc<Pop>,
    glyph: Glyph,
    words: gtk::Label,
    hide: gtk::Button,
    more: gtk::Button,
    rows: gtk::Box,
    all: RefCell<Vec<Row>>,
    /// The picture, its tag with the size, and the screen.
    spot: Cell<Option<(Rect, Rect, Rect)>>,
    is_up: Cell<bool>,
    /// The switches follow the model now, nobody pressed them.
    follows: Rc<Cell<bool>>,
    on_ask: OnAsk,
}

impl HidePill {
    pub fn new(root: &gtk::Overlay, on_ask: impl Fn(Ask) + 'static) -> Rc<HidePill> {
        load();
        let on_ask: OnAsk = Rc::new(on_ask);
        let (pill, glyph, words) = (gtk::Box::new(gtk::Orientation::Horizontal, 8), Glyph::new(Icon::Eye, 18.0), gtk::Label::new(None));
        pill.add_css_class("capio-hud");
        pill.add_css_class("capio-hide");
        pill.set_halign(gtk::Align::End);
        let (hide, more) = (hide_button(&on_ask), more_button());
        for w in [glyph.area.upcast_ref::<gtk::Widget>(), words.upcast_ref(), hide.upcast_ref(), more.upcast_ref()] {
            pill.append(w);
        }
        let (panel, rows) = menu();
        let (whole, menu) = (Pop::new(&pill, 0.9, 10.0), Pop::new(&panel, 0.6, 0.0));
        let widget = gtk::Box::new(gtk::Orientation::Vertical, 8);
        widget.set_accessible_role(gtk::AccessibleRole::Group);
        whole.host.set_halign(gtk::Align::End);
        menu.host.set_halign(gtk::Align::End);
        widget.append(&whole.host);
        widget.append(&menu.host);
        widget.set_visible(false);
        root.add_overlay(&widget);
        let me = Rc::new(HidePill {
            widget,
            pill,
            whole,
            menu,
            glyph,
            words,
            hide,
            more,
            rows,
            all: RefCell::default(),
            spot: Cell::new(None),
            is_up: Cell::new(false),
            follows: Rc::default(),
            on_ask,
        });
        me.connect(root);
        me
    }

    fn connect(self: &Rc<Self>, root: &gtk::Overlay) {
        let me = Rc::downgrade(self);
        self.more.connect_clicked(move |_| {
            if let Some(p) = me.upgrade() {
                (p.on_ask)(Ask::Menu(!p.menu.is_open()));
            }
        });
        // A press anywhere else puts the menu away; it still does what it was for.
        let press = gtk::GestureClick::new();
        press.set_button(0);
        press.set_propagation_phase(gtk::PropagationPhase::Capture);
        let (me, on) = (Rc::downgrade(self), root.downgrade());
        press.connect_pressed(move |_, _, x, y| {
            let (Some(p), Some(root)) = (me.upgrade().filter(|p| p.menu.is_open()), on.upgrade()) else { return };
            let is_in = p.widget.compute_bounds(&root).is_some_and(|b| b.contains_point(&gtk::graphene::Point::new(x as f32, y as f32)));
            if !is_in {
                (p.on_ask)(Ask::Menu(false));
            }
        });
        root.add_controller(press);
    }

    /// Next to this picture, or along with it, with what the model says now.
    pub fn show(&self, model: &HideModel, area: Rect, tag: Rect, bounds: Rect) {
        self.follow(model);
        self.spot.set(Some((area, tag, bounds)));
        self.widget.set_visible(true);
        let at = self.pill_frame().unwrap_or_default();
        // The menu hangs under it, or stands on it when there is no room below.
        let is_up = at.max_y() + MENU_ROOM > bounds.max_y() - 10.0;
        if self.is_up.replace(is_up) != is_up {
            self.widget.reorder_child_after(&self.menu.host, is_up.then_some(gtk::Widget::NONE).unwrap_or(Some(self.whole.host.upcast_ref())));
        }
        self.whole.show(true, (at.w, HEIGHT / 2.0));
        let (_, size) = self.menu.host.preferred_size();
        self.menu.show(model.shows_menu(), (f64::from(size.width()), if is_up { f64::from(size.height()) } else { 0.0 }));
        self.widget.queue_allocate();
    }

    pub fn hide(&self) {
        self.menu.show(false, (0.0, 0.0));
        self.whole.show(false, (0.0, 0.0));
    }

    fn pill_frame(&self) -> Option<Rect> {
        let (area, tag, bounds) = self.spot.get()?;
        let size = Size::new(f64::from(self.pill.preferred_size().1.width()), HEIGHT);
        Some(Rect::at(bar::pill(size, &area, &tag, &bounds), size))
    }

    /// Where the widget goes in its overlay. It is as wide as its menu; the pill is at its right end.
    pub fn place(&self) -> Option<gdk::Rectangle> {
        let (at, (_, size)) = (self.pill_frame()?, self.widget.preferred_size());
        let y = if self.is_up.get() { at.max_y() - f64::from(size.height()) } else { at.y };
        Some(gdk::Rectangle::new((at.max_x() - f64::from(size.width())).round() as i32, y.round() as i32, size.width(), size.height()))
    }

    fn follow(&self, model: &HideModel) {
        let (on, n) = (model.is_on(), model.found());
        let text = if on { format!("{} hidden", model.covered()) } else { format!("{n} private {}", if n == 1 { "detail" } else { "details" }) };
        self.words.set_text(&text);
        self.widget.update_property(&[gtk::accessible::Property::Label(&text)]);
        self.glyph.set(if on { Icon::Check } else { Icon::Eye }, !on);
        if on { self.glyph.area.add_css_class("ok") } else { self.glyph.area.remove_css_class("ok") }
        self.hide.set_visible(!on);
        self.more.set_visible(on);
        if model.shows_menu() { self.more.add_css_class("up") } else { self.more.remove_css_class("up") }
        self.follow_rows(model);
    }

    fn follow_rows(&self, model: &HideModel) {
        let kinds = model.kinds();
        let is_same = self.all.borrow().iter().map(|r| r.kind).eq(kinds.iter().map(|k| k.0));
        if !is_same {
            let rows: Vec<Row> = kinds.iter().map(|k| self.row(k.0)).collect();
            for old in self.all.replace(rows) {
                self.rows.remove(&old.widget);
            }
            self.all.borrow().iter().for_each(|r| self.rows.append(&r.widget));
        }
        self.follows.set(true);
        for (i, (r, (_, count, is_hidden))) in self.all.borrow().iter().zip(kinds).enumerate() {
            r.count.set_text(&count.to_string());
            r.switch.set_active(is_hidden);
            r.switch.set_tooltip_text(Some(&format!("{} them  {}", if is_hidden { "Show" } else { "Hide" }, i + 1)));
        }
        self.follows.set(false);
    }

    fn row(&self, kind: PrivateKind) -> Row {
        let (widget, count, switch) = (gtk::Box::new(gtk::Orientation::Horizontal, 10), gtk::Label::new(None), gtk::Switch::new());
        widget.add_css_class("row");
        let title = gtk::Label::new(Some(kind.title()));
        title.set_hexpand(true);
        title.set_xalign(0.0);
        count.add_css_class("count");
        count.add_css_class("dim");
        switch.set_valign(gtk::Align::Center);
        switch.set_focus_on_click(false);
        switch.update_property(&[gtk::accessible::Property::Label(kind.title())]);
        let (ask, follows) = (self.on_ask.clone(), self.follows.clone());
        switch.connect_active_notify(move |s| {
            if !follows.get() {
                ask(Ask::Kind(kind, s.is_active()));
            }
        });
        for w in [title.upcast_ref::<gtk::Widget>(), count.upcast_ref(), switch.upcast_ref()] {
            widget.append(w);
        }
        Row { kind, widget, count, switch }
    }
}

fn load() {
    thread_local! {
        static LOADED: Cell<bool> = const { Cell::new(false) };
    }
    glass::load();
    if !LOADED.with(|l| l.replace(true)) {
        crate::ui::style::add(CSS);
    }
}

fn hide_button(on_ask: &OnAsk) -> gtk::Button {
    let (b, row, key) = (gtk::Button::new(), gtk::Box::new(gtk::Orientation::Horizontal, 6), gtk::Label::new(Some("X")));
    key.add_css_class("key");
    row.append(&gtk::Label::new(Some("Hide")));
    row.append(&key);
    b.add_css_class("capio-go");
    b.set_child(Some(&row));
    b.set_valign(gtk::Align::Center);
    b.set_margin_start(3);
    b.set_focus_on_click(false);
    b.set_tooltip_text(Some("Covers them in the picture, for good"));
    b.update_property(&[gtk::accessible::Property::Label("Hide private details")]);
    let ask = on_ask.clone();
    b.connect_clicked(move |_| ask(Ask::Hide));
    let motion = gtk::EventControllerMotion::new();
    let ask = on_ask.clone();
    motion.connect_enter(move |_, _, _| ask(Ask::Aim(true)));
    let ask = on_ask.clone();
    motion.connect_leave(move |_| ask(Ask::Aim(false)));
    b.add_controller(motion);
    b
}

fn more_button() -> gtk::Button {
    let glyph = Glyph::new(Icon::Chevron, 13.0).area;
    glyph.add_css_class("chevron");
    let b = glass::button(&glyph, "What is hidden  X");
    b.set_valign(gtk::Align::Center);
    b.set_margin_start(-4);
    b
}

/// The list and, under it, what a click does and that it can miss one.
fn menu() -> (gtk::Box, gtk::Box) {
    let (panel, rows, line) = (gtk::Box::new(gtk::Orientation::Vertical, 0), gtk::Box::new(gtk::Orientation::Vertical, 0), gtk::Box::default());
    panel.add_css_class("capio-hud");
    panel.add_css_class("capio-hide-menu");
    panel.set_size_request(266, -1);
    panel.set_accessible_role(gtk::AccessibleRole::Group);
    panel.update_property(&[gtk::accessible::Property::Label("What is hidden")]);
    line.add_css_class("line");
    let note = gtk::Label::new(Some("Click a cover to open it. Capio can miss one, so look before you share."));
    note.add_css_class("note");
    note.add_css_class("dim");
    note.set_wrap(true);
    note.set_xalign(0.0);
    note.set_max_width_chars(34);
    for w in [rows.upcast_ref::<gtk::Widget>(), line.upcast_ref(), note.upcast_ref()] {
        panel.append(w);
    }
    (panel, rows)
}

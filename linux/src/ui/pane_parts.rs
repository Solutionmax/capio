//! What the overview, the clipboard list and the large view share (Capio/PaneParts.swift): tabs with a patch that slides
//! to the picked one, the field to search in, round buttons with an icon, and the icons of other apps.
use crate::core::geometry::Rect;
use crate::core::spring::SpringRect;
use crate::ui::paint::Glyph;
use crate::ui::style;
use gtk::prelude::*;
use gtk::{gdk, gio, glib};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

const CSS: &str = "
.capio-tabs button { all: unset; border-radius: 20px; font-size: 14px; font-weight: 600; min-height: 40px; padding: 0 15px; }
.capio-tabs.low button { min-height: 34px; font-size: 13.5px; padding: 0 13px; border-radius: 17px; }
.capio-tabs button:hover:not(.on) { background-color: alpha(currentColor, 0.07); }
.capio-tabs button:focus-visible { outline: 2px solid @accent_text; outline-offset: -2px; }
.capio-tabs .count { font-size: 12.5px; font-weight: 500; color: @pane_mute; }
.capio-patch { background-color: @seg_on; border-radius: 20px; box-shadow: 0 2px 6px rgba(0,0,0,0.12); }
.capio-tabs.low .capio-patch { border-radius: 17px; }
.capio-field { background-color: @tile; border-radius: 19px; box-shadow: inset 0 0 0 1px alpha(@pane_ink, 0.1); padding: 0 14px; }
.capio-field:focus-within { box-shadow: inset 0 0 0 1px alpha(@pane_ink, 0.24); }
.capio-field text { background: none; color: @pane_ink; font-size: 14px; min-height: 38px; }
.capio-field text placeholder { color: @pane_mute; }
.capio-field .find { color: @pane_mute; }
.capio-app { color: white; border-radius: 6px; background: linear-gradient(#8895A1, #55626E); box-shadow: 0 1px 2px rgba(4,18,28,0.2); }
.capio-ok { color: @pane_ok; }
";

/// Loads the classes above, once.
pub fn load() {
    thread_local! { static LOADED: Cell<bool> = const { Cell::new(false) }; }
    if !LOADED.with(|l| l.replace(true)) {
        style::add(CSS);
    }
}

/// A light patch behind `front` that slides to what is picked. `root` goes in the window.
pub struct Glider {
    pub root: gtk::Overlay,
    patch: gtk::Box,
    shape: Cell<SpringRect>,
    last: Cell<i64>,
    ticks: Cell<bool>,
    target: RefCell<Option<Target>>,
}

type Target = Box<dyn Fn() -> Option<Rect>>;

impl Glider {
    pub fn new(front: &impl IsA<gtk::Widget>, patch_class: &str) -> Rc<Glider> {
        load();
        let root = gtk::Overlay::new();
        root.set_child(Some(&gtk::Box::new(gtk::Orientation::Vertical, 0)));
        let patch = gtk::Box::new(gtk::Orientation::Vertical, 0);
        patch.add_css_class(patch_class);
        patch.set_can_target(false);
        patch.set_visible(false);
        root.add_overlay(&patch);
        root.add_overlay(front);
        root.set_measure_overlay(front, true);
        let shape = Cell::new(SpringRect::new(Rect::default(), 0.0));
        let me = Rc::new(Glider { root, patch, shape, last: Cell::new(0), ticks: Cell::new(false), target: RefCell::new(None) });
        let weak = Rc::downgrade(&me);
        me.root.connect_get_child_position(move |_, child| {
            let g = weak.upgrade().filter(|g| child == g.patch.upcast_ref::<gtk::Widget>())?;
            let r = g.shape.get().rect();
            Some(gdk::Rectangle::new(r.x.round() as i32, r.y.round() as i32, r.w.round() as i32, r.h.round() as i32))
        });
        me
    }

    /// To where `target` says it should be, asked again at every step: the parts around it may still get their place.
    /// None hides the patch; it comes back without sliding.
    pub fn follow(self: &Rc<Self>, target: impl Fn() -> Option<Rect> + 'static) {
        self.target.replace(Some(Box::new(target)));
        self.last.set(0);
        if self.ticks.replace(true) {
            return;
        }
        let me = Rc::downgrade(self);
        self.root.add_tick_callback(move |_, clock| {
            let Some(g) = me.upgrade() else { return glib::ControlFlow::Break };
            let to = g.target.borrow().as_ref().and_then(|t| t());
            g.ticks.set(g.step(clock.frame_time(), to));
            if g.ticks.get() { glib::ControlFlow::Continue } else { glib::ControlFlow::Break }
        });
    }

    fn step(&self, now: i64, target: Option<Rect>) -> bool {
        let before = self.last.replace(now);
        let dt = if before == 0 { 0.0 } else { (now - before).clamp(0, 50_000) as f64 / 1e6 };
        let Some(to) = target else {
            self.patch.set_visible(false);
            return false;
        };
        let mut shape = self.shape.get();
        if !self.patch.is_visible() || !style::moves() {
            shape = SpringRect::new(to, 0.0);
        } else if shape.target() != to {
            shape = shape.going(to, 0.0, 0.3, 0.8, 0.0, (0.0, 0.0));
        }
        self.shape.set(shape.stepped(dt));
        self.patch.set_visible(true);
        self.root.queue_allocate();
        // The first frame only knows where things were.
        before == 0 || !shape.is_at_rest()
    }
}

/// The tabs of a pane.
pub struct Tabs<T> {
    pub glider: Rc<Glider>,
    buttons: Vec<(T, gtk::Button, gtk::Label)>,
}

impl<T: Copy + PartialEq + 'static> Tabs<T> {
    /// `low` for the smaller tabs of the clipboard list.
    pub fn new(items: &[(T, &str)], low: bool, pick: impl Fn(T) + 'static) -> Tabs<T> {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        let glider = Glider::new(&row, "capio-patch");
        glider.root.add_css_class("capio-tabs");
        if low {
            glider.root.add_css_class("low");
        }
        let pick = Rc::new(pick);
        let buttons = items.iter().map(|(id, name)| {
            let face = gtk::Box::new(gtk::Orientation::Horizontal, 7);
            let count = gtk::Label::new(None);
            count.add_css_class("count");
            count.add_css_class("num");
            count.set_visible(false);
            face.append(&gtk::Label::new(Some(name)));
            face.append(&count);
            // Typing goes on in the search field after a click here.
            let b = gtk::Button::builder().child(&face).focus_on_click(false).build();
            let (id, pick) = (*id, pick.clone());
            b.connect_clicked(move |_| pick(id));
            row.append(&b);
            (id, b, count)
        });
        Tabs { buttons: buttons.collect(), glider }
    }

    pub fn show(&self, picked: T) {
        let mut at = None;
        for (id, b, _) in &self.buttons {
            if *id == picked {
                b.add_css_class("on");
                at = Some(b.clone());
            } else {
                b.remove_css_class("on");
            }
            b.update_state(&[gtk::accessible::State::Selected(Some(*id == picked))]);
        }
        let root = self.glider.root.downgrade();
        self.glider.follow(move || {
            let r = at.as_ref()?.compute_bounds(&root.upgrade()?)?;
            Some(Rect::new(r.x().into(), r.y().into(), r.width().into(), r.height().into()))
        });
    }

    /// The number behind a name.
    pub fn count(&self, id: T, n: usize) {
        for (_, _, label) in self.buttons.iter().filter(|(i, ..)| *i == id) {
            label.set_text(&n.to_string());
            label.set_visible(true);
        }
    }
}

/// The field to search in: the whole of it, and the text in it.
pub fn field(prompt: &str, icon: i32) -> (gtk::Box, gtk::Text) {
    load();
    let text = gtk::Text::builder().placeholder_text(prompt).hexpand(true).build();
    text.update_property(&[gtk::accessible::Property::Label(prompt)]);
    let root = gtk::Box::new(gtk::Orientation::Horizontal, 9);
    root.add_css_class("capio-field");
    let glass = Glyph::Search.image(icon);
    glass.add_css_class("find");
    root.append(&glass);
    root.append(&text);
    let (click, target) = (gtk::GestureClick::new(), text.clone());
    click.connect_released(move |_, _, _, _| {
        target.grab_focus_without_selecting();
    });
    root.add_controller(click);
    (root, text)
}

/// A round button with an icon; `tip` is also what a screen reader says.
pub fn round(glyph: Glyph, side: i32, tip: &str, classes: &str) -> gtk::Button {
    let b = gtk::Button::builder().child(&glyph.image(side)).focus_on_click(false).build();
    b.add_css_class("capio-btn");
    classes.split_whitespace().for_each(|c| b.add_css_class(c));
    say(&b, tip);
    b
}

/// The tooltip of a button and its name for a screen reader: the words before the keys.
pub fn say(b: &impl IsA<gtk::Widget>, tip: &str) {
    b.set_tooltip_text(Some(tip));
    let name = tip.split("  ").next().unwrap_or(tip);
    b.upcast_ref::<gtk::Widget>().update_property(&[gtk::accessible::Property::Label(name)]);
}

/// Another icon for a moment: it is done.
pub fn tick(b: &gtk::Button, glyph: Glyph, side: i32) {
    const SHOWN: Duration = Duration::from_millis(1300);
    b.set_child(Some(&Glyph::Check.image(side)));
    b.add_css_class("capio-ok");
    let b = b.downgrade();
    glib::timeout_add_local_once(SHOWN, move || {
        if let Some(b) = b.upgrade() {
            b.set_child(Some(&glyph.image(side)));
            b.remove_css_class("capio-ok");
        }
    });
}

thread_local! {
    /// App icons by desktop file ("org.gnome.TextEditor") or by name ("Text Editor"), looked up once.
    static ICONS: RefCell<HashMap<String, Option<gio::Icon>>> = RefCell::new(HashMap::new());
}

/// The icon of an app, by the name of its desktop file or else by its own name.
fn app_icon(name: Option<&str>, id: Option<&str>) -> Option<gio::Icon> {
    let key = id.or(name).filter(|k| !k.is_empty())?.to_string();
    if let Some(hit) = ICONS.with(|i| i.borrow().get(&key).cloned()) {
        return hit;
    }
    let file = id.map(|i| format!("{i}.desktop"));
    let is_it = |a: &gio::AppInfo| match &file {
        Some(f) => a.id().is_some_and(|i| i.eq_ignore_ascii_case(f)),
        None => name.is_some_and(|n| a.name() == n || a.display_name() == n),
    };
    let icon = gio::AppInfo::all().iter().find(|a| is_it(a)).and_then(|a| a.icon());
    ICONS.with(|i| i.borrow_mut().insert(key, icon.clone()));
    icon
}

/// The icon of an app, or `other` on a small tile when Ubuntu knows no such app.
pub fn app_badge(name: Option<&str>, id: Option<&str>, other: Glyph, side: i32) -> gtk::Widget {
    if let Some(icon) = app_icon(name, id) {
        let image = gtk::Image::from_gicon(&icon);
        image.set_pixel_size(side);
        return image.upcast();
    }
    load();
    let tile = gtk::CenterBox::new();
    tile.set_center_widget(Some(&other.image(side * 7 / 10)));
    tile.add_css_class("capio-app");
    tile.set_size_request(side, side);
    tile.set_halign(gtk::Align::Center);
    tile.set_valign(gtk::Align::Center);
    tile.upcast()
}

/// Labels as the panes use them: one line, cut at the end when there is no room.
pub fn label(text: &str, classes: &str) -> gtk::Label {
    let l = gtk::Label::builder().label(text).xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).build();
    classes.split_whitespace().for_each(|c| l.add_css_class(c));
    l
}

thread_local! {
    /// A menu of a pane is open; on X11 it takes the focus from the pane, which must stay.
    static MENU_OPEN: Cell<bool> = const { Cell::new(false) };
}

pub fn menu_is_open() -> bool {
    MENU_OPEN.with(Cell::get)
}

/// Tells that a menu opened or closed, see `menu_is_open`.
pub fn set_menu_open(on: bool) {
    MENU_OPEN.with(|m| m.set(on));
}

/// A menu at a point of `parent`: sections of (words, what it does), None where it cannot now.
pub type Entry = (&'static str, Option<Box<dyn Fn()>>);

pub fn menu(parent: &impl IsA<gtk::Widget>, at: (f64, f64), sections: Vec<Vec<Entry>>) {
    let (group, model) = (gio::SimpleActionGroup::new(), gio::Menu::new());
    for (i, section) in sections.into_iter().filter(|s| !s.is_empty()).enumerate() {
        let part = gio::Menu::new();
        for (j, (words, run)) in section.into_iter().enumerate() {
            let name = format!("e{i}-{j}");
            let action = gio::SimpleAction::new(&name, None);
            action.set_enabled(run.is_some());
            if let Some(run) = run {
                action.connect_activate(move |_, _| run());
            }
            group.add_action(&action);
            part.append(Some(words), Some(&format!("entry.{name}")));
        }
        model.append_section(None, &part);
    }
    parent.insert_action_group("entry", Some(&group));
    let popover = gtk::PopoverMenu::from_model(Some(&model));
    popover.set_parent(parent);
    popover.set_has_arrow(false);
    popover.set_halign(gtk::Align::Start);
    popover.set_pointing_to(Some(&gdk::Rectangle::new(at.0 as i32, at.1 as i32, 1, 1)));
    // Unparented after the chosen entry ran, which needs the actions of `parent`.
    popover.connect_closed(|p| {
        set_menu_open(false);
        let p = p.clone();
        glib::idle_add_local_once(move || p.unparent());
    });
    set_menu_open(true);
    popover.popup();
}

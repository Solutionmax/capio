//! Mirrors Capio/SettingsParts.swift: what the pages of the settings are made of. Every row: a name, a line about it, and
//! the control on the right. Screen readers get the name of the row with every control.
use crate::core::spring::Spring;
use crate::ui::glyphs::{self, Glyph};
use crate::ui::{settings_window, style};
use gtk::accessible::Property;
use gtk::gio;
use gtk::glib;
use gtk::pango;
use gtk::prelude::*;
use std::cell::Cell;
use std::rc::Rc;

pub const CSS: &str = r#"
.set-row { min-height: 40px; padding: 8px 0; border-top: 1px solid alpha(currentColor, 0.1); }
.set-rows > .set-row:first-child:not(.topped) { border-top-color: transparent; }
.set-name { font-size: 14px; font-weight: 600; }
.set-note { font-size: 12.5px; font-weight: 500; color: @pane_mute; }
.set-note.warn { color: @pane_warn; }
.set-ok { font-size: 14px; font-weight: 600; color: @pane_ok; }
.set-part { font-size: 17px; font-weight: 700; letter-spacing: -0.3px; margin: 26px 0 4px; }

/* What comes in with the page: one after the other, from the side the page comes from. */
@keyframes set-melt-down { from { opacity: 0; transform: translateY(14px); } }
@keyframes set-melt-up { from { opacity: 0; transform: translateY(-14px); } }
.set-melt { animation: set-melt-down 260ms cubic-bezier(0.2, 0.9, 0.3, 1) backwards; }
.goes-up .set-melt { animation-name: set-melt-up; }

/* Every control in the settings: the ring for the keyboard, and it gives a little when it is pressed. */
.set-control { outline: 2px solid transparent; outline-offset: 2px; transition: transform 160ms cubic-bezier(0.3, 1.6, 0.5, 1), background-color 120ms ease-out; }
.set-control:focus-visible, .set-control > button:focus-visible { outline: 2px solid @accent_text; outline-offset: 2px; }
.set-control:active { transform: scale(0.96); }
.set-control:disabled { opacity: 0.45; }

switch.set-switch {
  min-width: 36px; min-height: 22px; padding: 3px 5px; border-radius: 14px; border: none; color: transparent;
  background: alpha(@pane_ink, 0.08); box-shadow: inset 0 0 0 1px alpha(@pane_ink, 0.12); transition: background-color 200ms;
  outline: 2px solid transparent; outline-offset: 2px;
}
switch.set-switch:checked { background: @switch_on; box-shadow: none; }
switch.set-switch:focus-visible { outline-color: @accent_text; }
switch.set-switch > slider {
  min-width: 22px; min-height: 22px; margin: 0 -2px; border-radius: 11px; border: none; background: white;
  box-shadow: 0 1px 4px rgba(0,0,0,0.3); outline: none;
}
switch.set-switch > image { min-width: 0; min-height: 0; -gtk-icon-size: 1px; opacity: 0; margin: 0; padding: 0; }

.set-choices { padding: 3px; border-radius: 19px; background: alpha(@pane_ink, 0.08); }
.set-choices button {
  all: unset; min-width: 18px; min-height: 32px; padding: 0 13px; border-radius: 16px; font-size: 13.5px; font-weight: 600;
  transition: background-color 120ms ease-out;
}
.set-choices button:hover:not(.on) { background-color: alpha(@pane_ink, 0.05); }
.set-choices button:focus-visible { outline: 2px solid @accent_text; outline-offset: -2px; }
.set-patch { color: @seg_on; }
.set-choices.on-hud { padding: 0; background: none; }
.set-choices.on-hud button { min-width: 38px; min-height: 38px; padding: 0; border-radius: 19px; }
.set-choices.on-hud button:hover:not(.on) { background-color: rgba(255,255,255,0.12); }
.set-choices.on-hud button:focus-visible { outline-color: @accent_lit; }
.on-hud .set-patch { color: rgba(255,255,255,0.24); }

button.set-button, menubutton.set-menu > button {
  all: unset; min-height: 36px; padding: 0 15px; border-radius: 18px; font-size: 14px; font-weight: 600;
  background-color: alpha(@pane_ink, 0.08); outline: 2px solid transparent; outline-offset: 2px;
  transition: background-color 120ms ease-out, transform 160ms cubic-bezier(0.3, 1.6, 0.5, 1);
}
button.set-button:hover, menubutton.set-menu > button:hover, menubutton.set-menu > button:checked { background-color: alpha(@pane_ink, 0.14); }
button.set-button:focus-visible, menubutton.set-menu > button:focus-visible { outline: 2px solid @accent_text; outline-offset: 2px; }
button.set-button:active { transform: scale(0.96); }
button.set-button:disabled { opacity: 0.45; }
button.set-button.tall { min-height: 48px; padding: 0 20px; border-radius: 24px; }
menubutton.set-menu > button { padding: 0 12px 0 15px; }

popover.set-pop > contents {
  padding: 6px; border-radius: 22px; color: @pane_ink; background: linear-gradient(@pane_top, @pane_low); border: none;
  box-shadow: inset 0 1px 0 @pane_shine, 0 0 0 1px rgba(0,0,0,0.2), 0 12px 26px rgba(0,0,0,0.28); font-size: 14px; font-weight: 600;
}
popover.set-pop modelbutton { min-height: 38px; padding: 0 14px 0 10px; border-radius: 16px; color: @pane_ink; outline: none; }
popover.set-pop modelbutton:hover, popover.set-pop modelbutton:selected, popover.set-pop modelbutton:focus { background: alpha(@pane_ink, 0.1); }
popover.set-pop modelbutton radio { min-width: 18px; min-height: 18px; margin-right: 8px; border: none; background: none; box-shadow: none;
  color: @pane_ink; -gtk-icon-size: 16px; -gtk-icon-source: none; }
popover.set-pop modelbutton radio:checked { -gtk-icon-source: -gtk-icontheme("object-select-symbolic"); }
popover.set-pop label.title { color: @pane_mute; font-size: 12.5px; font-weight: 500; }
popover.set-pop separator { background: alpha(@pane_ink, 0.1); margin: 5px 10px; min-height: 1px; }

entry.set-field, passwordentry.set-field {
  min-height: 38px; padding: 0 14px; border-radius: 19px; border: none; outline: none; font-size: 14px; font-weight: 500;
  color: @pane_ink; background: @tile; box-shadow: inset 0 0 0 1px alpha(@pane_ink, 0.12); caret-color: @pane_ink;
}
entry.set-field:focus-within, passwordentry.set-field:focus-within { box-shadow: inset 0 0 0 2px @accent; }
.set-field placeholder { color: @pane_mute; }

.set-key {
  min-width: 14px; min-height: 32px; padding: 0 9px; border-radius: 11px; font-size: 14px; font-weight: 600; background: @seg_on; color: @seg_ink;
  box-shadow: 0 1px 1px rgba(0,0,0,0.14), 0 2px 5px rgba(0,0,0,0.14);
}
"#;

/// How many rows wait for the one before them when a page comes in; the rest comes together.
const MELTS: usize = 12;

/// The delays of `melt`, as classes.
pub fn melt_css() -> String {
    (0..=MELTS).map(|i| format!(".set-melt.m{i} {{ animation-delay: {}ms; }}\n", 26 * i)).collect()
}

/// Comes in after the `index` things above it.
pub fn melt(w: &impl IsA<gtk::Widget>, index: usize) {
    w.add_css_class("set-melt");
    w.add_css_class(&format!("m{}", index.min(MELTS)));
}

/// Runs `f` once `w` has left its window. Not at "destroy": what `f` lets go of often holds `w` itself, and then that
/// never comes.
pub fn when_gone(w: &impl IsA<gtk::Widget>, f: impl FnOnce() + 'static) {
    let f = Cell::new(Some(f));
    w.connect_root_notify(move |w| {
        if w.root().is_none()
            && let Some(f) = f.take()
        {
            f();
        }
    });
}

/// Rows with a thin line between them. `topped`: a line above the first one too, for rows that do not start the page.
pub fn rows(all: &[gtk::Widget], topped: bool, first: usize) -> gtk::Box {
    let list = gtk::Box::new(gtk::Orientation::Vertical, 0);
    list.add_css_class("set-rows");
    for (i, r) in all.iter().enumerate() {
        if topped && i == 0 {
            r.add_css_class("topped");
        }
        melt(r, i + first);
        list.append(r);
    }
    list
}

/// A name, the line under it (see `note`) and what is on the right.
pub fn row(title: &str, note: Option<&gtk::Label>, controls: &[&gtk::Widget]) -> gtk::Widget {
    let line = gtk::Box::new(gtk::Orientation::Horizontal, 14);
    line.add_css_class("set-row");
    let words = gtk::Box::new(gtk::Orientation::Vertical, 1);
    words.set_hexpand(true);
    words.set_valign(gtk::Align::Center);
    let name = gtk::Label::builder().label(title).xalign(0.0).wrap(true).build();
    name.add_css_class("set-name");
    words.append(&name);
    if let Some(note) = note {
        words.append(note);
    }
    line.append(&words);
    for c in controls {
        c.set_valign(gtk::Align::Center);
        line.append(*c);
    }
    line.upcast()
}

/// The line under a name. Empty takes no room.
pub fn note(text: &str) -> gtk::Label {
    let l = gtk::Label::builder().label(text).xalign(0.0).wrap(true).max_width_chars(46).visible(!text.is_empty()).build();
    l.set_natural_wrap_mode(gtk::NaturalWrapMode::Word);
    l.add_css_class("set-note");
    l
}

/// Another text in a line, red when something is wrong. The window takes the new height.
pub fn set_note(label: &gtk::Label, text: &str, is_warning: bool) {
    label.set_text(text);
    label.set_visible(!text.is_empty());
    if is_warning { label.add_css_class("warn") } else { label.remove_css_class("warn") }
    settings_window::fit_soon();
}

/// The words a screen reader says for a control, and the tip when the pointer rests on it.
pub fn say(w: &impl IsA<gtk::Widget>, label: &str, tip: &str) {
    let w = w.upcast_ref::<gtk::Widget>();
    w.update_property(&[Property::Label(label)]);
    w.set_tooltip_text(Some(tip).filter(|t| !t.is_empty()));
}

/// Green when it is on.
pub fn switch(title: &str, on: bool, changed: impl Fn(bool) + 'static) -> gtk::Widget {
    let s = gtk::Switch::builder().active(on).build();
    s.add_css_class("set-switch");
    let tip = |on: bool| if on { "Turn off" } else { "Turn on" };
    say(&s, title, tip(on));
    s.connect_active_notify(move |s| {
        s.set_tooltip_text(Some(tip(s.is_active())));
        changed(s.is_active());
    });
    s.upcast()
}

/// A row that is only a switch.
pub fn switch_row(title: &str, text: &str, on: bool, changed: impl Fn(bool) + 'static) -> gtk::Widget {
    row(title, Some(&note(text)), &[&switch(title, on, changed)])
}

pub fn tristate(on: bool) -> gtk::AccessibleTristate {
    if on { gtk::AccessibleTristate::True } else { gtk::AccessibleTristate::False }
}

/// A small word on a soft patch.
pub fn button(title: &str, tip: &str, run: impl Fn() + 'static) -> gtk::Button {
    let b = gtk::Button::with_label(title);
    b.add_css_class("set-button");
    b.set_tooltip_text(Some(tip));
    b.connect_clicked(move |_| run());
    b
}

/// A green check with a word: all is well here.
pub fn ok(text: &str) -> gtk::Widget {
    let b = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    b.add_css_class("set-ok");
    b.append(&glyphs::image(Glyph::Check, 16));
    b.append(&gtk::Label::new(Some(text)));
    b.upcast()
}

/// Keys as they are on the keyboard.
pub fn key_caps<T: AsRef<str>>(keys: &[T]) -> gtk::Box {
    let b = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    for k in keys {
        let cap = gtk::Label::new(Some(k.as_ref()));
        cap.add_css_class("set-key");
        b.append(&cap);
    }
    b
}

/// A line to type on.
pub fn field(w: &impl IsA<gtk::Widget>, title: &str) {
    w.add_css_class("set-field");
    w.set_size_request(240, 38);
    w.upcast_ref::<gtk::Widget>().update_property(&[Property::Label(title)]);
}

// ---- A few choices next to each other ----

/// The light patch behind the picked choice: left edge and width, each on a spring.
struct Patch {
    area: gtk::DrawingArea,
    x: Cell<Spring>,
    w: Cell<Spring>,
    ticking: Cell<bool>,
}

impl Patch {
    fn new() -> Rc<Patch> {
        let area = gtk::DrawingArea::builder().can_target(false).accessible_role(gtk::AccessibleRole::Presentation).build();
        area.add_css_class("set-patch");
        let still = || Cell::new(Spring::new(0.0));
        let patch = Rc::new(Patch { area, x: still(), w: still(), ticking: Cell::new(false) });
        // Weak: the area belongs to the patch.
        let me = Rc::downgrade(&patch);
        patch.area.set_draw_func(move |area, cr, _, h| {
            let Some(p) = me.upgrade().filter(|p| p.w.get().value > 1.0) else { return };
            let (x, w, h) = (p.x.get().value, p.w.get().value, f64::from(h));
            for (spread, alpha) in [(1.5, 0.05), (0.8, 0.07)] {
                crate::capture::icons::rounded(cr, x - spread / 2.0, 1.0, w + spread, h - 0.5, h / 2.0);
                cr.set_source_rgba(0.0, 0.0, 0.0, alpha);
                let _ = cr.fill();
            }
            let c = glyphs::rgba(area.color());
            crate::capture::icons::rounded(cr, x, 0.0, w, h - 1.0, h / 2.0);
            cr.set_source_rgba(c.r, c.g, c.b, c.a);
            let _ = cr.fill();
        });
        patch
    }

    /// Slides to where `b` is; at once when `jump`.
    fn go(self: &Rc<Self>, b: &gtk::Widget, jump: bool) {
        let Some(r) = b.compute_bounds(&self.area) else { return };
        let (x, w) = (f64::from(r.x()), f64::from(r.width()));
        if jump || !style::moves() || self.w.get().value < 1.0 {
            self.x.set(Spring::new(x));
            self.w.set(Spring::new(w));
            self.area.queue_draw();
            return;
        }
        self.x.set(self.x.get().going(x, 0.32, 0.76, 0.0));
        self.w.set(self.w.get().going(w, 0.32, 0.76, 0.0));
        if self.ticking.replace(true) {
            return;
        }
        let (me, last) = (Rc::downgrade(self), Cell::new(None));
        self.area.add_tick_callback(move |area, clock| {
            let Some(p) = me.upgrade() else { return glib::ControlFlow::Break };
            let now = clock.frame_time();
            let dt = last.replace(Some(now)).map_or(1.0 / 60.0, |t: i64| (now - t) as f64 / 1e6).min(0.05);
            p.x.set(p.x.get().stepped(dt));
            p.w.set(p.w.get().stepped(dt));
            area.queue_draw();
            p.ticking.set(!(p.x.get().is_at_rest() && p.w.get().is_at_rest()));
            if p.ticking.get() { glib::ControlFlow::Continue } else { glib::ControlFlow::Break }
        });
    }
}

/// A row of choices; the light patch slides to the one that is picked. The arrow keys go along them.
pub fn choices<T: Clone + PartialEq + 'static>(
    label: &str,
    options: &[(T, String)],
    current: &T,
    changed: impl Fn(T) + 'static,
) -> gtk::Widget {
    signs(label, options, current, |title| gtk::Label::new(Some(title)).upcast(), changed)
}

/// As `choices`, with something else than the word on the buttons: `face` makes it from the word.
pub fn signs<T: Clone + PartialEq + 'static>(
    label: &str,
    options: &[(T, String)],
    current: &T,
    face: impl Fn(&str) -> gtk::Widget,
    changed: impl Fn(T) + 'static,
) -> gtk::Widget {
    let patch = Patch::new();
    let line = gtk::Box::builder().accessible_role(gtk::AccessibleRole::RadioGroup).build();
    line.update_property(&[Property::Label(label)]);
    let changed = Rc::new(changed);
    let mut first: Option<gtk::ToggleButton> = None;
    for (value, title) in options {
        let b = gtk::ToggleButton::builder().child(&face(title)).accessible_role(gtk::AccessibleRole::Radio).build();
        b.set_group(first.as_ref());
        say(&b, title, &format!("{label}: {title}"));
        first.get_or_insert_with(|| b.clone());
        let show = |b: &gtk::ToggleButton| {
            if b.is_active() { b.add_css_class("on") } else { b.remove_css_class("on") }
            b.update_state(&[gtk::accessible::State::Checked(tristate(b.is_active()))]);
        };
        b.set_active(value == current);
        show(&b);
        let (value, changed, patch) = (value.clone(), changed.clone(), patch.clone());
        b.connect_toggled(move |b| {
            show(b);
            if b.is_active() {
                patch.go(b.upcast_ref(), false);
                changed(value.clone());
            }
        });
        line.append(&b);
    }
    let all = gtk::Overlay::builder().child(&patch.area).build();
    all.add_overlay(&line);
    all.set_measure_overlay(&line, true);
    all.add_css_class("set-choices");
    // Where the picked one is only shows once they have a size; also when the text gets another size.
    let (buttons, me) = (line.downgrade(), Rc::downgrade(&patch));
    patch.area.connect_resize(move |_, _, _| {
        let (buttons, patch) = (buttons.clone(), me.clone());
        glib::idle_add_local_once(move || {
            let (Some(buttons), Some(patch)) = (buttons.upgrade(), patch.upgrade()) else { return };
            let mut next = buttons.first_child();
            while let Some(b) = next {
                if b.has_css_class("on") {
                    patch.go(&b, true);
                }
                next = b.next_sibling();
            }
        });
    });
    all.upcast()
}

// ---- What is chosen, and a menu with the rest ----

/// What a menu shows: the words on the button, the id that is picked, and the choices (id, words) in sections.
pub struct Items {
    pub value: String,
    pub picked: String,
    pub sections: Vec<(Option<String>, Vec<(String, String)>)>,
}

/// A menu button, and a way to look again at what it should say when that changed elsewhere.
#[derive(Clone)]
pub struct Menu {
    pub button: gtk::MenuButton,
    pub refresh: Rc<dyn Fn()>,
}

/// `items` is asked again for every opening, so it shows what is plugged in or playing now.
pub fn menu(label: &str, items: impl Fn() -> Items + 'static, picked: impl Fn(&str) + 'static) -> Menu {
    let words = gtk::Label::builder().ellipsize(pango::EllipsizeMode::Middle).max_width_chars(26).build();
    let inside = gtk::Box::new(gtk::Orientation::Horizontal, 7);
    inside.append(&words);
    inside.append(&glyphs::image(Glyph::Down, 12));
    let button = gtk::MenuButton::builder().child(&inside).build();
    button.add_css_class("set-menu");
    let (label, items, weak) = (label.to_string(), Rc::new(items), button.downgrade());
    let refresh: Rc<dyn Fn()> = {
        let items = items.clone();
        Rc::new(move || {
            let (Some(b), value) = (weak.upgrade(), items().value) else { return };
            words.set_text(&value);
            let name = format!("{label}, {value}");
            say(&b, &name, &format!("{label}: {value}"));
            // What gets the focus is the button inside.
            if let Some(inner) = b.first_child() {
                inner.update_property(&[Property::Label(&name)]);
            }
        })
    };
    refresh();
    // Not over the open menu.
    button.connect_active_notify(|b| b.set_has_tooltip(!b.is_active()));
    let (picked, show) = (Rc::new(picked), refresh.clone());
    button.set_create_popup_func(move |button| {
        let now = items();
        let pick = gio::SimpleAction::new_stateful("pick", Some(glib::VariantTy::STRING), &now.picked.to_variant());
        let (picked, show) = (picked.clone(), show.clone());
        pick.connect_activate(move |action, id| {
            let Some(id) = id.and_then(|v| v.get::<String>()) else { return };
            action.set_state(&id.to_variant());
            picked(&id);
            show();
        });
        let group = gio::SimpleActionGroup::new();
        group.add_action(&pick);
        button.insert_action_group("set", Some(&group));
        let pop = gtk::PopoverMenu::from_model(Some(&model(&now)));
        pop.set_has_arrow(false);
        pop.add_css_class("set-pop");
        button.set_popover(Some(&pop));
    });
    Menu { button, refresh }
}

fn model(items: &Items) -> gio::Menu {
    let menu = gio::Menu::new();
    for (title, choices) in items.sections.iter().filter(|(_, c)| !c.is_empty()) {
        let section = gio::Menu::new();
        for (id, words) in choices {
            // An underscore would be a key to press.
            let item = gio::MenuItem::new(Some(&words.replace('_', "__")), None);
            item.set_action_and_target_value(Some("set.pick"), Some(&id.to_variant()));
            section.append_item(&item);
        }
        menu.append_section(title.as_deref(), &section);
    }
    menu
}

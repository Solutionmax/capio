//! Mirrors Capio/SettingsShortcuts.swift: the keys of Capio, and the fixed ones while you choose an area. While a field
//! listens, Capio's own key grabs are off: otherwise pressing one would start a capture instead.
use crate::core::annotation::Tool;
use crate::core::shortcuts::{ALT, CONTROL, SHIFT, SUPER, Shortcut, ShortcutAction, ShortcutSet, used_by_system};
use crate::ui::glyphs::{self, Glyph};
use crate::ui::settings_parts::{key_caps, note as line_under, row, rows, say, set_note, when_gone};
use crate::{helper, prefs};
use gtk::gdk;
use gtk::gio;
use gtk::glib;
use gtk::prelude::*;
use std::cell::RefCell;

pub const CSS: &str = r#"
button.set-keys { all: unset; padding: 3px; border-radius: 14px; outline: 2.5px solid transparent; outline-offset: 0; transition: outline-color 160ms ease-out; }
button.set-keys:hover .set-key { background: shade(@seg_on, 0.97); }
button.set-keys.listening { outline-color: @accent; }
button.set-keys:focus-visible { outline-color: @accent_text; }
button.set-keys .none { opacity: 0.6; }
button.set-drop { all: unset; min-width: 28px; min-height: 32px; border-radius: 10px; color: @pane_mute; opacity: 0; transition: opacity 120ms ease-out; }
.set-row:hover button.set-drop:not(:disabled), button.set-drop:focus-visible { opacity: 1; }
button.set-drop:hover { background-color: alpha(@pane_ink, 0.08); }
button.set-drop:focus-visible { outline: 2px solid @accent_text; }
"#;

/// GNOME's own shortcut lists; a key in one of them would never reach Capio.
const GNOME_SCHEMAS: [&str; 3] =
    ["org.gnome.desktop.wm.keybindings", "org.gnome.shell.keybindings", "org.gnome.settings-daemon.plugins.media-keys"];

/// The order of the bar; the clipboard last.
const ORDER: [ShortcutAction; ShortcutAction::COUNT] = [
    ShortcutAction::Area,
    ShortcutAction::Quick,
    ShortcutAction::Window,
    ShortcutAction::Again,
    ShortcutAction::FullPage,
    ShortcutAction::Text,
    ShortcutAction::Guide,
    ShortcutAction::Screencast,
    ShortcutAction::Gif,
    ShortcutAction::Clipboard,
];

struct Line {
    action: ShortcutAction,
    field: gtk::Button,
    clear: gtk::Button,
    note: gtk::Label,
}

#[derive(Default)]
struct Pane {
    lines: Vec<Line>,
    restore: Option<gtk::Button>,
    keys: Option<ShortcutSet>,
    listening: Option<ShortcutAction>,
    problem: Option<(ShortcutAction, String)>,
    window: Option<glib::WeakRef<gtk::Window>>,
    controller: Option<gtk::EventControllerKey>,
}

thread_local! {
    static PANE: RefCell<Pane> = RefCell::new(Pane::default());
}

fn keys() -> ShortcutSet {
    ShortcutSet::from_stored(&prefs::get().shortcuts)
}

/// The keys while an area is chosen: a name, a line about it, the keys.
fn fixed() -> Vec<gtk::Widget> {
    let tools: Vec<String> = Tool::ALL.iter().map(|t| t.key().to_uppercase().to_string()).collect();
    let one = |title: &str, text: &str, keys: &[&str]| row(title, Some(&line_under(text)), &[key_caps(keys).upcast_ref()]);
    vec![
        row("Drawing tools", Some(&line_under("Again puts the tool away")), &[key_caps(&tools).upcast_ref()]),
        one("Colours", "C opens the panel", &["1", "2", "3", "4", "5", "C"]),
        one("Undo the last drawing", "", &["Ctrl", "Z"]),
        one("Hide private details", "Again opens the list of what is hidden", &["X"]),
        one("Timer for a screenshot", "3, 5 or 10 seconds, then none again", &["W"]),
        one("Screenshot, full page, text, video or GIF", "The next one, with Shift the one before", &["Tab"]),
        one("Move the area", "A point at a time, with Shift ten", &["←", "↓", "↑", "→"]),
        one("Take or record", "", &["Return"]),
        one("Cancel", "", &["Esc"]),
    ]
}

pub fn page(window: &gtk::Window) -> gtk::Box {
    let mut lines = Vec::new();
    let mut all: Vec<gtk::Widget> = Vec::new();
    for action in ORDER {
        let (line, widget) = line(action);
        all.push(widget);
        lines.push(line);
    }
    let restore = gtk::Button::with_label("Restore");
    restore.add_css_class("set-button");
    restore.set_tooltip_text(Some("Puts the first keys back"));
    restore.connect_clicked(|_| restore_defaults());
    all.push(row("The keys Capio came with", Some(&line_under("Puts all of the above back")), &[restore.upcast_ref()]));
    PANE.with(|p| {
        *p.borrow_mut() = Pane { lines, restore: Some(restore), keys: Some(keys()), window: Some(window.downgrade()), ..Pane::default() }
    });
    render();

    let page = gtk::Box::new(gtk::Orientation::Vertical, 0);
    page.append(&rows(&all, false, 0));
    let title = gtk::Label::builder().label("While you choose an area").xalign(0.0).accessible_role(gtk::AccessibleRole::Heading).build();
    title.add_css_class("set-part");
    page.append(&title);
    page.append(&rows(&fixed(), false, all.len()));
    // Keys typed in another window are not for here.
    let leaving = window.connect_is_active_notify(|w| {
        if !w.is_active() {
            stop_listening();
        }
    });
    let window = window.downgrade();
    when_gone(&page, move || {
        if let Some(w) = window.upgrade() {
            w.disconnect(leaving);
        }
    });
    page
}

/// One action: its keys, which a press changes, and with the pointer on the row a cross to take them away.
fn line(action: ShortcutAction) -> (Line, gtk::Widget) {
    let field = gtk::Button::new();
    field.add_css_class("set-keys");
    field.connect_clicked(move |_| toggle(action));
    let clear = gtk::Button::builder().child(&glyphs::image(Glyph::Close, 14)).build();
    clear.add_css_class("set-drop");
    say(&clear, &format!("Remove the keys for {}", action.title()), "Remove these keys");
    clear.connect_clicked(move |_| change(action, None));
    let note = line_under(action.hint());
    let controls = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    controls.append(&clear);
    controls.append(&field);
    let widget = row(action.title(), Some(&note), &[controls.upcast_ref()]);
    (Line { action, field, clear, note }, widget)
}

/// Fields, notes and buttons as the state says.
fn render() {
    PANE.with(|p| {
        let p = p.borrow();
        let Some(keys) = p.keys.as_ref() else { return };
        for line in &p.lines {
            let current = keys.get(line.action);
            let is_listening = p.listening == Some(line.action);
            show_keys(line, current, is_listening);
            line.clear.set_sensitive(current.is_some() && !is_listening);
            let (text, is_warning) = note(&p, keys, line.action);
            set_note(&line.note, &text, is_warning);
        }
        if let Some(r) = &p.restore {
            r.set_sensitive(*keys != ShortcutSet::standard());
        }
    });
}

fn show_keys(line: &Line, current: Option<&Shortcut>, is_listening: bool) {
    let caps = match current {
        _ if is_listening => key_caps(&["Press the new keys"]),
        Some(k) => key_caps(&k.parts()),
        None => key_caps(&["None"]),
    };
    if current.is_none() && !is_listening {
        caps.add_css_class("none");
    }
    line.field.set_child(Some(&caps));
    if is_listening { line.field.add_css_class("listening") } else { line.field.remove_css_class("listening") }
    let now = current.map_or_else(|| "none".to_string(), Shortcut::display);
    let label = if is_listening { "Press the new keys".to_string() } else { format!("Shortcut for {}, {now}, press to change", line.action.title()) };
    say(&line.field, &label, if is_listening { "" } else { "Press to choose other keys" });
}

fn note(p: &Pane, keys: &ShortcutSet, action: ShortcutAction) -> (String, bool) {
    if let Some((a, text)) = &p.problem
        && *a == action
    {
        return (text.clone(), true);
    }
    if p.listening == Some(action) {
        return (keys.get(action).map(|k| format!("Esc keeps {}", k.display())).unwrap_or_else(|| "Esc to stop".into()), false);
    }
    if keys.get(action).is_some() && helper::shortcut_refused(action.name()) {
        return ("Another app already uses these keys".into(), true);
    }
    (action.hint().to_string(), false)
}

fn toggle(action: ShortcutAction) {
    let was = PANE.with(|p| p.borrow().listening == Some(action));
    stop_listening();
    if was {
        return;
    }
    let Some(window) = PANE.with(|p| p.borrow().window.as_ref().and_then(|w| w.upgrade())) else { return };
    helper::set_shortcuts(&[]);
    let controller = gtk::EventControllerKey::new();
    controller.set_propagation_phase(gtk::PropagationPhase::Capture);
    controller.connect_key_pressed(move |c, key, code, state| {
        pressed(c, action, key, code, state);
        glib::Propagation::Stop
    });
    window.add_controller(controller.clone());
    PANE.with(|p| {
        let mut p = p.borrow_mut();
        p.problem = None;
        p.listening = Some(action);
        p.controller = Some(controller);
    });
    render();
}

fn pressed(c: &gtk::EventControllerKey, action: ShortcutAction, key: gdk::Key, code: u32, state: gdk::ModifierType) {
    let mods = mods(state);
    if key == gdk::Key::Escape && mods == 0 {
        stop_listening();
        return;
    }
    if is_modifier(key) {
        return;
    }
    // The key without Shift and the like, so Shift 2 stays "2" and not "@".
    let base = c
        .widget()
        .map(|w| w.display())
        .and_then(|d| d.translate_key(code, gdk::ModifierType::empty(), c.group() as i32))
        .map(|(k, ..)| k)
        .unwrap_or(key);
    let Some(name) = base.to_lower().name() else { return };
    let shortcut = Shortcut::new(mods, &name);
    if !shortcut.is_valid() {
        PANE.with(|p| p.borrow_mut().problem = Some((action, "Use Ctrl, Super or Alt together with a key".into())));
        render();
        return;
    }
    change(action, Some(shortcut));
}

fn mods(state: gdk::ModifierType) -> u32 {
    [
        (gdk::ModifierType::CONTROL_MASK, CONTROL),
        (gdk::ModifierType::ALT_MASK, ALT),
        (gdk::ModifierType::SHIFT_MASK, SHIFT),
        (gdk::ModifierType::SUPER_MASK, SUPER),
    ]
    .iter()
    .filter(|(m, _)| state.contains(*m))
    .fold(0, |acc, (_, bit)| acc | bit)
}

fn is_modifier(key: gdk::Key) -> bool {
    use gdk::Key as K;
    [K::Control_L, K::Control_R, K::Alt_L, K::Alt_R, K::Shift_L, K::Shift_R, K::Super_L, K::Super_R, K::Meta_L, K::Meta_R, K::ISO_Level3_Shift]
        .contains(&key)
}

/// Ends listening and gives the grabs back. Also when the window closes or another page opens.
pub fn stop_listening() {
    let (controller, window, was) = PANE.with(|p| {
        let mut p = p.borrow_mut();
        let was = p.listening.take().is_some();
        if was {
            p.problem = None;
        }
        (p.controller.take(), p.window.as_ref().and_then(|w| w.upgrade()), was)
    });
    if let (Some(c), Some(w)) = (controller, window) {
        w.remove_controller(&c);
    }
    if was {
        restore_grabs();
        render();
    }
}

/// The current set back to the helper (main does the same after every settings change).
fn restore_grabs() {
    helper::set_shortcuts(&crate::shortcut_pairs());
}

/// Saves only a shortcut nobody else has; a double one leaves the old one in place.
fn change(action: ShortcutAction, shortcut: Option<Shortcut>) {
    stop_listening();
    let current = PANE.with(|p| p.borrow().keys.clone()).unwrap_or_else(keys);
    let still = current.get(action).map(|k| format!(". Still {}", k.display())).unwrap_or_default();
    let problem = shortcut.as_ref().and_then(|s| {
        if let Some(owner) = current.owner(s, action) {
            return Some(format!("{} is already used for {}{still}", s.display(), owner.title()));
        }
        used_by_system(s, &gnome_keys()).then(|| format!("{} is used by Ubuntu{still}", s.display()))
    });
    if let Some(text) = problem {
        PANE.with(|p| p.borrow_mut().problem = Some((action, text)));
        render();
        return;
    }
    save(current.setting(shortcut, action));
}

fn restore_defaults() {
    stop_listening();
    save(ShortcutSet::standard());
}

/// Into Settings; main hands the new set to the helper when Settings change.
fn save(next: ShortcutSet) {
    let stored = next.stored();
    PANE.with(|p| {
        let mut p = p.borrow_mut();
        p.keys = Some(next);
        p.problem = None;
    });
    prefs::set(|p| p.shortcuts = stored);
    render();
}

/// Every accelerator GNOME has in its shortcut lists, for the schemas this Ubuntu has.
fn gnome_keys() -> Vec<String> {
    let Some(source) = gio::SettingsSchemaSource::default() else { return Vec::new() };
    GNOME_SCHEMAS
        .iter()
        .filter_map(|id| source.lookup(id, true))
        .flat_map(|schema| {
            let settings = gio::Settings::new(&schema.id());
            schema
                .list_keys()
                .into_iter()
                .filter(|k| schema.key(k).value_type().as_str() == "as")
                .flat_map(|k| settings.strv(&k).iter().map(|s| s.to_string()).collect::<Vec<_>>())
                .collect::<Vec<_>>()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modifier_masks_become_shortcut_bits() {
        let state = gdk::ModifierType::ALT_MASK | gdk::ModifierType::SUPER_MASK | gdk::ModifierType::BUTTON1_MASK;
        assert_eq!(mods(state), ALT | SUPER);
        assert_eq!(Shortcut::new(mods(state), "2").display(), "Alt Super 2");
        assert!(is_modifier(gdk::Key::Super_L) && !is_modifier(gdk::Key::_2));
    }
}

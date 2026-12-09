//! Settings, Shortcuts (ShortcutsPane in SettingsView.swift). OWNER: data agent (A).
//! While a field listens, Capio's own key grabs are off: otherwise pressing one would start a capture instead.
use crate::core::shortcuts::{used_by_system, Shortcut, ShortcutAction, ShortcutSet, ALT, CONTROL, SHIFT, SUPER};
use crate::ui::settings_window::{footnote, group, heading, page, row};
use crate::{helper, prefs};
use gtk::gdk;
use gtk::gio;
use gtk::glib;
use gtk::prelude::*;
use std::cell::RefCell;

/// GNOME's own shortcut lists; a key in one of them would never reach Capio.
const GNOME_SCHEMAS: [&str; 3] =
    ["org.gnome.desktop.wm.keybindings", "org.gnome.shell.keybindings", "org.gnome.settings-daemon.plugins.media-keys"];

const FIXED: [(&str, &str); 5] = [
    ("Drawing tool", "A  R  P  T  H  N  O"),
    ("Colour", "1 to 5"),
    ("Undo the last drawing", "Ctrl Z"),
    ("Take the screenshot", "Return"),
    ("Cancel", "Esc"),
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

pub fn pane(window: &gtk::Window) -> gtk::Box {
    let page = page();
    let mut lines = Vec::new();
    let mut rows: Vec<gtk::Widget> = Vec::new();
    for action in ShortcutAction::ALL {
        let field = gtk::Button::new();
        field.add_css_class("set-key");
        field.connect_clicked(move |_| toggle(action));
        let clear = gtk::Button::builder().icon_name("edit-clear-symbolic").has_frame(false).tooltip_text("Remove this shortcut").build();
        clear.connect_clicked(move |_| change(action, None));
        let note = gtk::Label::builder().xalign(0.0).wrap(true).build();
        note.add_css_class("set-sub");
        let controls = gtk::Box::new(gtk::Orientation::Horizontal, 4);
        controls.append(&field);
        controls.append(&clear);
        rows.push(row(action.title(), Some(&note), &controls));
        lines.push(Line { action, field, clear, note });
    }
    let restore = gtk::Button::builder().label("Restore defaults").hexpand(true).build();
    restore.connect_clicked(|_| restore_defaults());
    rows.push(restore.clone().upcast());
    page.append(&group(&rows));
    let hint = footnote("Click a field and press the new keys, with Ctrl, Super or Alt.");
    hint.set_xalign(1.0);
    page.append(&hint);

    page.append(&heading("In the selection"));
    let fixed: Vec<gtk::Widget> = FIXED
        .iter()
        .map(|(what, keys)| {
            let l = gtk::Label::new(Some(keys));
            l.add_css_class("set-fixed");
            row(what, None, &l)
        })
        .collect();
    page.append(&group(&fixed));

    PANE.with(|p| {
        *p.borrow_mut() = Pane {
            lines,
            restore: Some(restore),
            keys: Some(keys()),
            window: Some(window.downgrade()),
            ..Pane::default()
        }
    });
    render();
    page
}

/// Fields, notes and buttons as the state says.
fn render() {
    PANE.with(|p| {
        let p = p.borrow();
        let Some(keys) = p.keys.as_ref() else { return };
        for line in &p.lines {
            let current = keys.get(line.action);
            let listening = p.listening == Some(line.action);
            line.field.set_label(&if listening {
                "Type shortcut…".to_string()
            } else {
                current.map(Shortcut::display).unwrap_or_else(|| "None".into())
            });
            if listening { line.field.add_css_class("listening") } else { line.field.remove_css_class("listening") }
            line.clear.set_opacity(if current.is_none() || listening { 0.0 } else { 1.0 });
            line.clear.set_sensitive(current.is_some() && !listening);
            let (text, warn) = note(&p, keys, line.action);
            line.note.set_text(&text);
            if warn { line.note.add_css_class("set-warn") } else { line.note.remove_css_class("set-warn") }
        }
        if let Some(r) = &p.restore {
            r.set_sensitive(*keys != ShortcutSet::standard());
        }
    });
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
        return ("Another app already uses this shortcut. Pick another one.".into(), true);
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
        PANE.with(|p| p.borrow_mut().problem = Some((action, "Use Ctrl, Super or Alt together with a key.".into())));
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

/// Ends listening and gives the grabs back. Also when the window closes or another tab opens.
pub fn stop_listening() {
    let (controller, window, was) = PANE.with(|p| {
        let mut p = p.borrow_mut();
        let was = p.listening.take().is_some();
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
    let pairs: Vec<(String, String)> =
        prefs::DEFAULT_SHORTCUTS.iter().map(|(a, _)| (a.to_string(), prefs::shortcut(a))).collect();
    helper::set_shortcuts(&pairs);
}

/// Saves only a shortcut nobody else has; a double one leaves the old one in place.
fn change(action: ShortcutAction, shortcut: Option<Shortcut>) {
    stop_listening();
    let current = PANE.with(|p| p.borrow().keys.clone()).unwrap_or_else(keys);
    let still = current.get(action).map(|k| format!(" Still {}.", k.display())).unwrap_or_default();
    let problem = shortcut.as_ref().and_then(|s| {
        if let Some(owner) = current.owner(s, action) {
            return Some(format!("{} is already used for {}.{still}", s.display(), owner.title()));
        }
        used_by_system(s, &gnome_keys()).then(|| format!("{} is used by Ubuntu.{still}", s.display()))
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

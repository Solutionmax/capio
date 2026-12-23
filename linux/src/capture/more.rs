//! Mirrors Capio/CaptureMore.swift: what 1.1 adds to a capture, only the text and the same area once more.
use super::{Mode, again, begin, can_start, start};
use crate::core::shortcuts::{Shortcut, ShortcutAction};

/// One click on a block of text or a code, or a drag, and it is copied.
pub fn grab_text() {
    start(Mode::Text, true);
}

pub fn same_area() {
    if !can_start() {
        return;
    }
    if let Some(last) = again::find() {
        begin(Mode::Capture, true, Some(last));
        return;
    }
    let press = |a: ShortcutAction| Shortcut::parse(&crate::prefs::shortcut(a.name())).map(|k| k.display());
    let how = press(ShortcutAction::Area).map_or("Pick Select an Area in the menu.".into(), |k| format!("Press {k} and select one."));
    let then = press(ShortcutAction::Again).map(|k| format!(" {k} takes it again.")).unwrap_or_default();
    crate::ui::toast::show_info("Choose an area first", &(how + &then));
}

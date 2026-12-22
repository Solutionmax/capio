//! Mirrors Capio/SettingsClipboard.swift: the clipboard history. Off until someone turns it on.
use crate::core::shortcuts::{ShortcutAction, ShortcutSet};
use crate::ui::settings_parts::{button, choices, key_caps, note, row, rows, set_note, switch_row};
use crate::ui::settings_window;
use crate::{clips, helper, prefs};
use gtk::gio;
use gtk::glib;
use gtk::prelude::*;

const KEEP: [u32; 4] = [20, 50, 100, 200];
const DAYS: [(u32, &str); 4] = [(1, "1 day"), (7, "7 days"), (30, "30 days"), (0, "Forever")];
const SAYS_CLEARED_FOR: std::time::Duration = std::time::Duration::from_millis(1800);

pub fn page(window: &gtk::Window) -> gtk::Box {
    let p = prefs::get();
    let keep = KEEP.map(|n| (n, n.to_string()));
    let days = DAYS.map(|(n, t)| (n, t.to_string()));
    let days_now = if DAYS.iter().any(|(n, _)| *n == p.clip_days) { p.clip_days } else { 30 };
    let picks = [(true, "Paste it".to_string()), (false, "Only copy it".to_string())];
    rows(
        &[
            remember_row(p.clip_on),
            row("Keep it for", Some(&note("Pinned items stay")), &[&choices("Keep it for", &days, &days_now, |v| prefs::set(|p| p.clip_days = v))]),
            row(
                "Keep at most",
                Some(&note("Items, the oldest one makes room")),
                &[&choices("Keep at most", &keep, &nearest(p.clip_keep, &KEEP), |v| prefs::set(|p| p.clip_keep = v))],
            ),
            row(
                "When you choose something",
                None,
                &[&choices("When you choose something", &picks, &p.clip_paste, |v| prefs::set(|p| p.clip_paste = v))],
            ),
            switch_row("Skip passwords", "What a password manager copies. Copied files are never kept", p.clip_skip_secrets, |on| {
                prefs::set(|p| p.clip_skip_secrets = on)
            }),
            open_row(),
            clear_row(window),
        ],
        false,
        0,
    )
}

fn remember_row(on: bool) -> gtk::Widget {
    let line = note("Stays on this computer, it is never uploaded");
    if !helper::available() {
        set_note(&line, "This needs the top bar helper. Log out and in once", true);
    }
    let switch = crate::ui::settings_parts::switch("Remember what you copy", on, |on| prefs::set(|p| p.clip_on = on));
    row("Remember what you copy", Some(&line), &[&switch])
}

fn open_row() -> gtk::Widget {
    let change = button("Change", "Choose other keys, under Shortcuts", || settings_window::show(Some("shortcuts")));
    let keys = ShortcutSet::from_stored(&prefs::get().shortcuts).get(ShortcutAction::Clipboard).map(|k| key_caps(&k.parts()));
    let controls: Vec<&gtk::Widget> = keys.as_ref().map(|k| k.upcast_ref()).into_iter().chain([change.upcast_ref()]).collect();
    row("Open the clipboard", Some(&note("From any app")), &controls)
}

fn clear_row(window: &gtk::Window) -> gtk::Widget {
    let clear = gtk::Button::with_label("Clear");
    clear.add_css_class("set-button");
    clear.set_tooltip_text(Some("Asks what to clear first"));
    let parent = window.downgrade();
    clear.connect_clicked(move |b| {
        if let Some(parent) = parent.upgrade() {
            ask_to_clear(&parent, b);
        }
    });
    row("Clear the history", Some(&note("Everything, or everything except what you pinned")), &[clear.upcast_ref()])
}

/// The stored number, or the choice closest to it (someone edited the file by hand).
fn nearest(stored: u32, options: &[u32]) -> u32 {
    options.iter().copied().min_by_key(|n| n.abs_diff(stored)).unwrap_or(stored)
}

fn ask_to_clear(window: &gtk::Window, clear: &gtk::Button) {
    let dialog = gtk::AlertDialog::builder()
        .message("Clear the clipboard history?")
        .detail("What is on the clipboard now stays.")
        .buttons(["Cancel", "Clear, Keep Pinned", "Clear Everything"])
        .default_button(0)
        .cancel_button(0)
        .modal(true)
        .build();
    let clear = clear.downgrade();
    dialog.choose(Some(window), gio::Cancellable::NONE, move |answer| {
        let Some(everything) = answer.ok().filter(|a| *a > 0).map(|a| a == 2) else { return };
        clips::clear(everything);
        let Some(b) = clear.upgrade() else { return };
        b.set_label("Cleared");
        glib::timeout_add_local_once(SAYS_CLEARED_FOR, move || b.set_label("Clear"));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_odd_number_in_the_file_shows_as_the_closest_choice() {
        assert_eq!(nearest(100, &KEEP), 100);
        assert_eq!(nearest(60, &KEEP), 50);
        assert_eq!(nearest(9999, &KEEP), 200);
    }
}

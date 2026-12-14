//! Settings, Clipboard (ClipboardPane in SettingsView.swift): the clipboard history. Off until someone turns it on.
use crate::core::shortcuts::{Shortcut, ShortcutAction, ShortcutSet};
use crate::ui::settings_window::{choices, footnote, group, page, row, sub, switch};
use crate::{clips, helper, prefs};
use gtk::gio;
use gtk::prelude::*;

const KEEP: [u32; 4] = [20, 50, 100, 200];
const DAYS: [(u32, &str); 4] = [(1, "1 day"), (7, "7 days"), (30, "30 days"), (0, "Forever")];

pub fn pane(window: &gtk::Window) -> gtk::Box {
    let page = page();
    let p = prefs::get();

    let on = switch(p.clip_on, |on| prefs::set(|p| p.clip_on = on));
    let keep_options: Vec<(u32, String)> = KEEP.iter().map(|n| (*n, n.to_string())).collect();
    let keep = choices(&keep_options, &nearest(p.clip_keep, &KEEP), |v| prefs::set(|p| p.clip_keep = v));
    let day_options: Vec<(u32, String)> = DAYS.iter().map(|(n, t)| (*n, t.to_string())).collect();
    let days_now = if DAYS.iter().any(|(n, _)| *n == p.clip_days) { p.clip_days } else { 30 };
    let days = choices(&day_options, &days_now, |v| prefs::set(|p| p.clip_days = v));
    page.append(&group(&[
        row("Remember the clipboard", Some(&sub("Text and pictures you copy, in any app.")), &on),
        row("Keep", Some(&sub("Items")), &keep),
        row("For", Some(&sub("Pinned items stay")), &days),
    ]));
    if !helper::available() {
        let note = footnote("The clipboard history needs the Capio helper. Log out and back in once.");
        note.add_css_class("set-warn");
        page.append(&note);
    }

    let keys = ShortcutSet::from_stored(&p.shortcuts).get(ShortcutAction::Clipboard).map(Shortcut::display);
    let shortcut = gtk::Button::with_label(keys.as_deref().unwrap_or("None"));
    shortcut.add_css_class("set-key");
    shortcut.set_tooltip_text(Some("Change it in Shortcuts"));
    shortcut.connect_clicked(|_| crate::ui::settings_window::show(Some("shortcuts")));
    let paste = switch(p.clip_paste, |on| prefs::set(|p| p.clip_paste = on));
    page.append(&group(&[
        row("Open the list", Some(&sub("At the mouse. The only way in: it is not in the menu.")), &shortcut),
        row("Paste right away when I pick an item", Some(&sub("Off: the item only goes on the clipboard.")), &paste),
    ]));

    let secrets = switch(p.clip_skip_secrets, |on| prefs::set(|p| p.clip_skip_secrets = on));
    page.append(&group(&[row(
        "Skip passwords",
        Some(&sub("What a password manager copies is left out. Copied files are never kept.")),
        &secrets,
    )]));
    page.append(&footnote("History stays on this computer, in a folder only you can open. It is never uploaded to Amfora."));

    let clear = gtk::Button::builder().label("Clear History…").halign(gtk::Align::Start).margin_top(12).build();
    let parent = window.clone();
    clear.connect_clicked(move |_| ask_to_clear(&parent));
    page.append(&clear);
    page
}

/// The stored number, or the choice closest to it (someone edited the file by hand).
fn nearest(stored: u32, options: &[u32]) -> u32 {
    options.iter().copied().min_by_key(|n| n.abs_diff(stored)).unwrap_or(stored)
}

fn ask_to_clear(window: &gtk::Window) {
    let count = clips::with(|c| c.items.len());
    let dialog = gtk::AlertDialog::builder()
        .message("Clear the clipboard history?")
        .detail(format!("{count} items go, pinned ones too. What is on the clipboard now stays there."))
        .buttons(["Cancel", "Clear"])
        .default_button(0)
        .cancel_button(0)
        .modal(true)
        .build();
    dialog.choose(Some(window), gio::Cancellable::NONE, |answer| {
        if answer == Ok(1) {
            clips::clear();
        }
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

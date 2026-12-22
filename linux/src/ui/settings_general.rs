//! Mirrors Capio/SettingsGeneral.swift and PermissionsView.swift: where captures go, what happens at login and after a
//! capture, and what Ubuntu lets Capio do.
use crate::ui::settings_parts::{Items, Menu, menu, note, ok, row, rows, switch_row, when_gone};
use crate::{helper, prefs};
use gtk::gio;
use gtk::prelude::*;
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

const HELPER_DIR: &str = "/usr/share/gnome-shell/extensions/capio@solutionmax.net";
const FOLDER: &str = "Keep captures in";
/// The choice that opens the window with folders. No path is called this.
const OTHER: &str = "other";

pub fn page(window: &gtk::Window) -> gtk::Box {
    let p = prefs::get();
    let mut all = vec![
        folder_row(window),
        switch_row("Open when you log in", "", prefs::opens_at_login(), prefs::set_open_at_login),
        switch_row("Show the new capture", "The card at the top right, for seven seconds", p.show_card, |on| {
            prefs::set(|p| p.show_card = on)
        }),
    ];
    all.extend(allowed_rows());
    rows(&all, false, 0)
}

// ---- The folder ----

fn folder_row(window: &gtk::Window) -> gtk::Widget {
    let words = || format!("Pictures and recordings, in {}", prefs::folder_display());
    let line = note(&words());
    let (text, parent) = (line.clone(), window.downgrade());
    // After the window with folders the menu has to be told; after a pick it looks again by itself.
    let choice: Rc<RefCell<Option<Menu>>> = Rc::default();
    let told = Rc::downgrade(&choice);
    let folders = menu(FOLDER, folder_items, move |id| {
        if id != OTHER {
            prefs::set(|p| p.folder = id.to_string());
            text.set_text(&words());
            return;
        }
        let (Some(parent), text, told) = (parent.upgrade(), text.clone(), told.clone()) else { return };
        choose(&parent, move || {
            text.set_text(&words());
            if let Some(menu) = told.upgrade().and_then(|c| c.borrow().clone()) {
                (menu.refresh)();
            }
        });
    });
    let line = row(FOLDER, Some(&line), &[folders.button.upcast_ref()]);
    *choice.borrow_mut() = Some(folders);
    when_gone(&line, move || drop(choice.take()));
    line
}

/// The last part of a path, as people call a folder.
fn name(folder: &Path) -> String {
    folder.file_name().map_or_else(|| folder.display().to_string(), |n| n.to_string_lossy().into_owned())
}

/// The folder Capio came with, the one for pictures, and yours when that is another one.
fn folder_items() -> Items {
    let now = prefs::folder();
    let pictures = gtk::glib::user_special_dir(gtk::glib::UserDirectory::Pictures);
    let places = places(&prefs::home().join("Capio"), pictures, &now);
    let choices = places.iter().map(|p| (p.to_string_lossy().into_owned(), name(p))).collect();
    let other = vec![(OTHER.to_string(), "Another folder…".to_string())];
    Items { value: name(&now), picked: now.to_string_lossy().into_owned(), sections: vec![(None, choices), (None, other)] }
}

fn places(standard: &Path, pictures: Option<PathBuf>, now: &Path) -> Vec<PathBuf> {
    [Some(standard.to_path_buf()), pictures, Some(now.to_path_buf())].into_iter().flatten().fold(Vec::new(), |list, p| {
        if list.contains(&p) { list } else { [list, vec![p]].concat() }
    })
}

fn choose(parent: &gtk::Window, done: impl Fn() + 'static) {
    let dialog = gtk::FileDialog::builder()
        .title(FOLDER)
        .accept_label("Use Folder")
        .initial_folder(&gio::File::for_path(prefs::folder()))
        .modal(true)
        .build();
    dialog.select_folder(Some(parent), gio::Cancellable::NONE, move |picked| {
        if let Some(path) = picked.ok().and_then(|f| f.path()) {
            prefs::set(|p| p.folder = path.to_string_lossy().into_owned());
        }
        done();
    });
}

// ---- What Ubuntu allows ----

/// All is well, or a word about when Ubuntu asks.
fn state(good: bool, otherwise: &str) -> gtk::Widget {
    if good {
        return ok("Allowed");
    }
    let l = gtk::Label::new(Some(otherwise));
    l.add_css_class("set-note");
    l.upcast()
}

fn allowed_rows() -> Vec<gtk::Widget> {
    let answer = crate::capture::frozen::screenshot_permission();
    // The top bar helper takes screenshots inside GNOME: Ubuntu does not ask then.
    let shots = helper::available() || answer.as_deref() == Some("yes");
    let asked = if answer.as_deref() == Some("no") { "Asks again" } else { "Not asked yet" };
    let recording = prefs::get().screencast_token.is_some();
    vec![
        row("Screenshots", Some(&note("Ubuntu asks at the first one")), &[&state(shots, asked)]),
        row("Screen recording", Some(&note("With sound. Ubuntu asks once and Capio remembers it")), &[&state(recording, "Not asked yet")]),
        // ponytail: Ubuntu does not gate microphone and camera for installed apps; a portal check if Capio ever ships as a Snap.
        row("Microphone", Some(&note("Only while you record, or look at yourself in Recording")), &[&state(true, "")]),
        row("Camera", Some(&note("Only while you record, or look at yourself in Recording")), &[&state(true, "")]),
        helper_row(),
    ]
}

fn helper_row() -> gtk::Widget {
    let is_there = Path::new(HELPER_DIR).exists();
    let text = if helper::available() {
        "Puts Capio in the top bar and its panels in their place"
    } else if is_there {
        "Log out and in once, then Capio is in the top bar"
    } else {
        "It is missing. Install Capio again to get it back"
    };
    let control = if helper::available() { ok("On") } else { state(false, if is_there { "Waits for your login" } else { "Not installed" }) };
    row("Top bar helper", Some(&note(text)), &[&control])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_of_your_own_is_in_the_menu_once() {
        let (capio, pictures) = (Path::new("/home/a/Capio"), Path::new("/home/a/Pictures"));
        assert_eq!(places(capio, Some(pictures.into()), capio).len(), 2);
        assert_eq!(places(capio, None, Path::new("/data/x")), [capio, Path::new("/data/x")]);
        assert_eq!(name(Path::new("/home/a/My captures")), "My captures");
        assert_eq!(name(Path::new("/")), "/");
    }
}

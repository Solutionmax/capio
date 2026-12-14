//! The clipboard, as Clipboard in Support.swift. OWNER: data agent (A).
use gtk::gdk;
use gtk::gio;
use gtk::glib;
use gtk::prelude::*;
use std::path::Path;

fn clipboard() -> Option<gdk::Clipboard> {
    gdk::Display::default().map(|d| d.clipboard())
}

// Ubuntu (Mutter) drops a clipboard an app sets while it does not have the keyboard, and Capio seldom has it: the
// overlay is closed before the picture is saved, a link arrives while you work in another app. So the Capio helper
// sets the clipboard from inside the shell; GTK is the fallback without the helper.

pub fn copy_text(text: &str) {
    if crate::helper::copy("text/plain", text) {
        return;
    }
    if let Some(c) = clipboard() {
        c.set_text(text);
    }
}

/// The picture itself, as PNG. `saved` is the file just written when that is a PNG; a JPEG screenshot is written
/// once more as PNG, because apps that paste a picture ask for PNG.
/// Limit: that second PNG is written on the GTK thread (a moment for a 5K screen); move it to the saving thread
/// if JPEG users notice the pause.
pub fn copy_texture(texture: &gdk::Texture, saved: Option<&Path>) {
    let temp = glib::user_runtime_dir().join("capio").join("clipboard.png");
    let png = match saved {
        Some(path) => Some(path),
        None => std::fs::create_dir_all(temp.parent().unwrap_or(Path::new("/")))
            .ok()
            .and_then(|_| texture.save_to_png(&temp).ok())
            .map(|_| temp.as_path()),
    };
    if png.is_some_and(|path| crate::helper::copy_file("image/png", path)) {
        return;
    }
    if let Some(c) = clipboard() {
        c.set_texture(texture);
    }
}

/// True while one of Capio's windows has the keyboard: then Ubuntu accepts a clipboard from Capio itself.
fn has_keyboard() -> bool {
    gtk::Window::list_toplevels().iter().filter_map(|w| w.downcast_ref::<gtk::Window>()).any(|w| w.is_active())
}

/// The file, so it pastes as an attachment (chat apps, Files). With the keyboard GTK sets it, in every form apps
/// ask for (sandboxed apps too); without, the helper sets the plain list of files.
pub fn copy_file(path: &Path) {
    let uri = gio::File::for_path(path).uri();
    if !has_keyboard() && crate::helper::copy("text/uri-list", &format!("{uri}\r\n")) {
        return;
    }
    let Some(c) = clipboard() else { return };
    let list = gdk::FileList::from_array(&[gio::File::for_path(path)]);
    c.set_content(Some(&gdk::ContentProvider::for_value(&list.to_value())))
        .unwrap_or_else(|e| eprintln!("capio: clipboard: {e}"));
}

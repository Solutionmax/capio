//! The clipboard, as Clipboard in Support.swift. OWNER: data agent (A).
use gtk::gdk;
use gtk::gio;
use gtk::prelude::*;
use std::path::Path;

fn clipboard() -> Option<gdk::Clipboard> {
    gdk::Display::default().map(|d| d.clipboard())
}

pub fn copy_text(text: &str) {
    if let Some(c) = clipboard() {
        c.set_text(text);
    }
}

/// The picture itself; apps that paste ask for PNG and GTK makes it from the pixels.
pub fn copy_texture(texture: &gdk::Texture) {
    if let Some(c) = clipboard() {
        c.set_texture(texture);
    }
}

/// The file, so it pastes as an attachment (chat apps, Files).
pub fn copy_file(path: &Path) {
    let Some(c) = clipboard() else { return };
    let list = gdk::FileList::from_array(&[gio::File::for_path(path)]);
    c.set_content(Some(&gdk::ContentProvider::for_value(&list.to_value())))
        .unwrap_or_else(|e| eprintln!("capio: clipboard: {e}"));
}

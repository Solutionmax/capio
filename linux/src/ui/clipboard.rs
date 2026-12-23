//! The clipboard, as Clipboard in Support.swift. OWNER: data agent (A).
use crate::core::history::{CaptureKind, CaptureRecord};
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
    crate::clips::note_own();
    if crate::helper::copy("text/plain", text) {
        return;
    }
    if let Some(c) = clipboard() {
        c.set_text(text);
    }
}

/// Off the clipboard, when it is still there: what was copied after it stays.
pub fn clear_text(text: String) {
    glib::spawn_future_local(async move {
        let temp = glib::user_runtime_dir().join("capio").join(format!("clip-{}.png", uuid::Uuid::new_v4().simple()));
        let now = crate::helper::clipboard(&temp, false).await;
        let _ = std::fs::remove_file(&temp);
        match now {
            Some((_, on_it, _)) if on_it == text => {
                crate::clips::note_own();
                crate::helper::copy("text/plain", "");
            }
            Some(_) => {}
            None => {
                if let Some(c) = clipboard().filter(gdk::Clipboard::is_local) {
                    let _ = c.set_content(gdk::ContentProvider::NONE);
                }
            }
        }
    });
}

/// The picture itself, as PNG. `saved` is the file just written when that is a PNG; a JPEG screenshot is written
/// once more as PNG, because apps that paste a picture ask for PNG.
/// Limit: that second PNG is written on the GTK thread (a moment for a 5K screen); move it to the saving thread
/// if JPEG users notice the pause.
pub fn copy_texture(texture: &gdk::Texture, saved: Option<&Path>) {
    crate::clips::note_own();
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

/// A picture that is in no file yet, as PNG. False when it could not be copied.
pub fn copy_png(png: &[u8]) -> bool {
    crate::clips::note_own();
    let temp = glib::user_runtime_dir().join("capio").join("clipboard.png");
    let kept = std::fs::create_dir_all(temp.parent().unwrap_or(Path::new("/"))).and_then(|_| std::fs::write(&temp, png));
    if kept.is_ok() && crate::helper::copy_file("image/png", &temp) {
        return true;
    }
    match (clipboard(), gdk::Texture::from_bytes(&glib::Bytes::from(png))) {
        (Some(c), Ok(t)) => {
            c.set_texture(&t);
            true
        }
        _ => false,
    }
}

/// A capture as someone wants to paste it: a screenshot as the picture itself, a video or GIF as a file.
pub fn copy_capture(record: &CaptureRecord) {
    let file = crate::library::path(record);
    if record.kind != CaptureKind::Screenshot {
        return copy_file(&file);
    }
    let is_png = file.extension().is_some_and(|e| e == "png");
    // A PNG goes there as it is, without being read here first.
    if is_png && crate::helper::copy_file("image/png", &file) {
        crate::clips::note_own();
        return;
    }
    match gdk::Texture::from_filename(&file) {
        Ok(t) => copy_texture(&t, is_png.then_some(file.as_path())),
        Err(e) => eprintln!("capio: copy picture: {e}"),
    }
}

/// True while one of Capio's windows has the keyboard: then Ubuntu accepts a clipboard from Capio itself.
fn has_keyboard() -> bool {
    gtk::Window::list_toplevels().iter().filter_map(|w| w.downcast_ref::<gtk::Window>()).any(|w| w.is_active())
}

/// The file, so it pastes as an attachment (chat apps, Files). With the keyboard GTK sets it, in every form apps
/// ask for (sandboxed apps too); without, the helper sets the plain list of files.
pub fn copy_file(path: &Path) {
    crate::clips::note_own();
    let uri = gio::File::for_path(path).uri();
    if !has_keyboard() && crate::helper::copy("text/uri-list", &format!("{uri}\r\n")) {
        return;
    }
    let Some(c) = clipboard() else { return };
    let list = gdk::FileList::from_array(&[gio::File::for_path(path)]);
    c.set_content(Some(&gdk::ContentProvider::for_value(&list.to_value())))
        .unwrap_or_else(|e| eprintln!("capio: clipboard: {e}"));
}

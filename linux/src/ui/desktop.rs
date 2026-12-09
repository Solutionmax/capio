//! Opening files, folders and links the Ubuntu way (through the portal where there is one). OWNER: data agent (A).
use gtk::gio;
use std::path::Path;

/// The file in its own app (Image Viewer, Videos).
pub fn open_file(path: &Path) {
    gtk::FileLauncher::new(Some(&gio::File::for_path(path))).launch(None::<&gtk::Window>, gio::Cancellable::NONE, |r| {
        if let Err(e) = r {
            eprintln!("capio: open file: {e}");
        }
    });
}

/// Files opens on the folder with the capture selected ("Show in Finder" on the Mac).
pub fn show_in_folder(path: &Path) {
    gtk::FileLauncher::new(Some(&gio::File::for_path(path))).open_containing_folder(
        None::<&gtk::Window>,
        gio::Cancellable::NONE,
        |r| {
            if let Err(e) = r {
                eprintln!("capio: show in folder: {e}");
            }
        },
    );
}

pub fn open_folder(path: &Path) {
    if let Err(e) = std::fs::create_dir_all(path) {
        eprintln!("capio: {e}");
    }
    open_file(path);
}

/// A link in the browser.
pub fn open_uri(uri: &str) {
    gtk::UriLauncher::new(uri).launch(None::<&gtk::Window>, gio::Cancellable::NONE, |r| {
        if let Err(e) = r {
            eprintln!("capio: open link: {e}");
        }
    });
}

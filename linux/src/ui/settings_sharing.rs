//! Mirrors Capio/SettingsSharing.swift: links to captures, through an Amfora of your own. The access key lives in the
//! keyring and is never shown again, not even in part.
use crate::core::amfora::{self, Client};
use crate::prefs;
use crate::ui::background;
use crate::ui::settings_parts::{button, field, note, ok, row, rows, set_note, switch, switch_row, when_gone};
use gtk::glib;
use gtk::prelude::*;
use std::cell::Cell;
use std::rc::Rc;

const IN_KEYRING: &str = "In the keyring of this computer";
const MAKE_ONE: &str = "Make one in Amfora under Profile, API keys, with full access";
const KEEPS_BOTH: &str = "Keeps both when the server answers";

struct Form {
    server: gtk::Entry,
    key: gtk::PasswordEntry,
    key_note: gtk::Label,
    /// The green word and the buttons that show instead of the field when there is a key.
    saved: gtk::Box,
    saved_word: gtk::Label,
    test: gtk::Button,
    status: gtk::Label,
    example: gtk::Label,
    is_testing: Cell<bool>,
}

impl Form {
    fn new() -> Rc<Form> {
        let server = gtk::Entry::builder().text(prefs::get().server).placeholder_text(prefs::SERVER_EXAMPLE).build();
        let key = gtk::PasswordEntry::builder().show_peek_icon(false).placeholder_text("amf_…").build();
        field(&server, "Your Amfora server");
        field(&key, "Access key");
        let word = ok("Saved");
        let saved_word = word.last_child().and_downcast::<gtk::Label>().unwrap_or_default();
        let saved = gtk::Box::new(gtk::Orientation::Horizontal, 14);
        saved.append(&word);
        let test = gtk::Button::with_label("Save and test");
        test.add_css_class("set-button");
        test.set_tooltip_text(Some("Asks your server if the address and the key are right"));
        let form = Rc::new(Form {
            server,
            key,
            key_note: note(MAKE_ONE),
            saved,
            saved_word,
            test,
            status: note(KEEPS_BOTH),
            example: note(""),
            is_testing: Cell::new(false),
        });
        form.connect();
        form.look_for_key();
        form.show_example();
        form
    }

    /// Neither the word nor the field until the keyring has answered: a locked one first waits for a password.
    fn look_for_key(self: &Rc<Self>) {
        self.saved.set_visible(false);
        self.key.set_visible(false);
        self.key_note.set_text("One moment");
        let found = background::spawn(|| prefs::api_key().is_some());
        let me = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            if let (Ok(is_saved), Some(form)) = (found.recv().await, me.upgrade()) {
                form.show_key(is_saved);
            }
        });
    }

    /// The widgets belong to the form, so what they run holds it weakly; strong, the two would keep each other alive.
    fn connect(self: &Rc<Self>) {
        let run = |f: fn(&Rc<Form>)| {
            let me = Rc::downgrade(self);
            move || {
                if let Some(form) = me.upgrade() {
                    f(&form);
                }
            }
        };
        self.saved.append(&button("Change", "Type another access key", run(|f| {
            f.show_key(false);
            f.key.grab_focus();
        })));
        self.saved.append(&button("Remove", "Takes the key out of the keyring", run(|f| {
            background::spawn(prefs::delete_api_key);
            f.show_key(false);
            set_note(&f.status, "Key removed. Captures stay on this computer", false);
        })));
        let (test, enter, again, typed) = (run(save_and_test), run(save_and_test), run(save_and_test), run(|f| f.show_example()));
        self.test.connect_clicked(move |_| test());
        self.server.connect_activate(move |_| enter());
        self.key.connect_activate(move |_| again());
        self.server.connect_changed(move |_| typed());
    }

    /// The saved key as a word, or the field to type one.
    fn show_key(&self, is_saved: bool) {
        self.saved.set_visible(is_saved);
        self.key.set_visible(!is_saved);
        self.saved_word.set_text("Saved");
        set_note(&self.key_note, if is_saved { IN_KEYRING } else { MAKE_ONE }, false);
    }

    fn show_example(&self) {
        set_note(&self.example, &example(&self.server.text(), prefs::get().viewer_links), false);
    }
}

/// How a link will look, with the server that is typed.
fn example(server: &str, viewer: bool) -> String {
    let base = amfora::Config::new(server, "k").map_or_else(|| "https://your-server".to_string(), |c| c.base);
    format!("{base}/{}/k7f2m9x3qa\nIt works for 7 days, then Capio takes it down", if viewer { "v" } else { "e" })
}

pub fn page() -> gtk::Box {
    let p = prefs::get();
    let form = Form::new();
    let me = Rc::downgrade(&form);
    let viewer = switch("Show a page with the capture", p.viewer_links, move |on| {
        prefs::set(|p| p.viewer_links = on);
        if let Some(form) = me.upgrade() {
            form.show_example();
        }
    });
    let page = rows(
        &[
            row("Your Amfora server", Some(&note("Where links to your captures live")), &[form.server.upcast_ref()]),
            row("Access key", Some(&form.key_note), &[form.saved.upcast_ref(), form.key.upcast_ref()]),
            row("Connection", Some(&form.status), &[form.test.upcast_ref()]),
            switch_row("Always make a link", "Every new capture goes to your server. Off means only when you ask for a link", p.upload_enabled, |on| {
                prefs::set(|p| p.upload_enabled = on)
            }),
            row(
                "Show a page with the capture",
                Some(&note("Needs the Capio viewer next to your Amfora. Without it these links lead nowhere")),
                &[&viewer],
            ),
            row("A link looks like this", Some(&form.example), &[]),
        ],
        false,
        0,
    );
    when_gone(&page, move || drop(form));
    page
}

fn save_and_test(form: &Rc<Form>) {
    if form.is_testing.replace(true) {
        return;
    }
    form.test.set_sensitive(false);
    form.test.set_label("Checking…");
    set_note(&form.status, KEEPS_BOTH, false);
    let (server, typed) = (form.server.text().to_string(), form.key.text().trim().to_string());
    let done = background::spawn(move || test_and_save(&server, &typed));
    let form = form.clone();
    glib::spawn_future_local(async move {
        let result = done.recv().await.unwrap_or_else(|_| Err("The check stopped".into()));
        form.is_testing.set(false);
        form.test.set_sensitive(true);
        form.test.set_label("Save and test");
        match result {
            Ok((who, base)) => {
                form.key.set_text("");
                form.show_key(true);
                form.saved_word.set_text("Connected");
                prefs::set(|p| p.server = base.clone());
                form.server.set_text(&base);
                set_note(&form.status, &format!("Connected as {who}"), false);
            }
            Err(why) => set_note(&form.status, &why, true),
        }
    });
}

/// Who the key belongs to and the address that answered. Only a key that works replaces the saved one. Off the main
/// thread: the server takes its time and the keyring may ask for a password.
fn test_and_save(server: &str, typed: &str) -> Result<(String, String), String> {
    let key = if typed.is_empty() { prefs::api_key().unwrap_or_default() } else { typed.to_string() };
    if key.is_empty() {
        return Err("Paste your access key first".into());
    }
    let cfg = amfora::Config::new(server, &key).ok_or("The address must start with https:// (http only on your own network)")?;
    let base = cfg.base.clone();
    let who = Client::new(cfg).who_am_i().map_err(|e| e.to_string())?;
    if !typed.is_empty() && !prefs::save_api_key(typed) {
        return Err("Could not save the key in your keyring".into());
    }
    Ok((who, base))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_example_follows_the_server_and_the_page() {
        assert!(example("files.example.net", false).starts_with("https://files.example.net/e/"));
        assert!(example("https://files.example.net/", true).starts_with("https://files.example.net/v/"));
        assert!(example("", false).starts_with("https://your-server/e/"), "nothing typed yet");
        assert!(example("http://public.example.net", false).starts_with("https://your-server/e/"), "http only at home");
    }
}

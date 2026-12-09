//! Settings, Sharing (SharingPane in SettingsView.swift). OWNER: data agent (A).
//! The API key lives in the keyring and is never shown again, not even in part.
use crate::core::amfora::{self, Client};
use crate::prefs;
use crate::ui::background;
use crate::ui::settings_window::{footnote, group, page, row, switch};
use gtk::glib;
use gtk::prelude::*;

const KEY_SAVED: &str = "Saved in your keyring";
const KEY_EMPTY: &str = "amf_…";

struct Form {
    server: gtk::Entry,
    key: gtk::PasswordEntry,
    test: gtk::Button,
    remove: gtk::Button,
    status: gtk::Label,
}

impl Form {
    fn say(&self, text: &str, ok: bool) {
        self.status.set_text(text);
        self.status.set_css_classes(&[if ok { "set-ok" } else { "set-warn" }]);
        self.status.set_visible(!text.is_empty());
    }

    fn has_key(&self, yes: bool) {
        self.remove.set_visible(yes);
        self.key.set_placeholder_text(Some(if yes { KEY_SAVED } else { KEY_EMPTY }));
    }
}

pub fn pane() -> gtk::Box {
    let page = page();
    let p = prefs::get();
    let upload = switch(p.upload_enabled, |on| prefs::set(|p| p.upload_enabled = on));
    page.append(&group(&[row("Always create an external link", None, &upload)]));
    page.append(&footnote(
        "Off: every capture stays on this computer. Right click a capture in the Capio overview and choose Create External Link. A link works for 7 days; then Capio removes it from Amfora.",
    ));

    let form = std::rc::Rc::new(Form {
        server: gtk::Entry::builder().text(&p.server).placeholder_text(prefs::SERVER_EXAMPLE).width_chars(24).build(),
        key: gtk::PasswordEntry::builder().show_peek_icon(false).width_chars(24).build(),
        test: gtk::Button::with_label("Save and test"),
        remove: gtk::Button::with_label("Remove key"),
        status: gtk::Label::builder().xalign(0.0).wrap(true).hexpand(true).visible(false).build(),
    });
    form.remove.add_css_class("destructive-action");
    form.has_key(prefs::api_key().is_some());
    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    buttons.append(&form.test);
    buttons.append(&form.remove);
    buttons.append(&form.status);
    // The page owns the form and lets go when it is destroyed with the window. The buttons belong to the form,
    // so their handlers hold it weakly; strong, the two would keep each other alive for good.
    let keep = std::cell::RefCell::new(Some(form.clone()));
    page.connect_destroy(move |_| drop(keep.take()));
    let f = std::rc::Rc::downgrade(&form);
    form.test.connect_clicked(move |_| {
        if let Some(f) = f.upgrade() {
            save_and_test(&f);
        }
    });
    let f = std::rc::Rc::downgrade(&form);
    form.remove.connect_clicked(move |_| {
        let Some(f) = f.upgrade() else { return };
        prefs::delete_api_key();
        f.has_key(false);
        f.say("Key removed. Captures stay on this computer.", true);
    });
    page.append(&group(&[
        row("Amfora address", None, &form.server),
        row("API key", None, &form.key),
        buttons.upcast(),
    ]));
    page.append(&footnote("Make a key in Amfora under Profile, API keys, with full access. It stays in your keyring."));

    let viewer = switch(p.viewer_links, |on| prefs::set(|p| p.viewer_links = on));
    page.append(&group(&[row("Show a preview of the picture, GIF or video", None, &viewer)]));
    page.append(&footnote(
        "The link then shows the picture, GIF or video at once (…/v/…). Only turn this on when the Capio viewer runs next to your Amfora; without it these links lead nowhere.",
    ));
    page
}

/// Only a key that works replaces the saved one.
fn save_and_test(form: &std::rc::Rc<Form>) {
    let typed = form.key.text().trim().to_string();
    let use_key = if typed.is_empty() { prefs::api_key().unwrap_or_default() } else { typed.clone() };
    let Some(cfg) = amfora::Config::new(&form.server.text(), &use_key) else {
        form.say(
            if use_key.is_empty() {
                "Paste your API key first."
            } else {
                "The address must start with https:// (http only on your own network)."
            },
            false,
        );
        return;
    };
    form.test.set_sensitive(false);
    form.test.set_label("Checking…");
    let base = cfg.base.clone();
    let done = background::spawn(move || Client::new(cfg).who_am_i());
    let form = form.clone();
    glib::spawn_future_local(async move {
        let result = done.recv().await;
        form.test.set_sensitive(true);
        form.test.set_label("Save and test");
        match result {
            Ok(Ok(who)) => {
                if !typed.is_empty() {
                    if !prefs::save_api_key(&typed) {
                        form.say("Could not save the key in your keyring.", false);
                        return;
                    }
                    form.key.set_text("");
                    form.has_key(true);
                }
                prefs::set(|p| p.server = base.clone());
                form.server.set_text(&base);
                form.say(&format!("Connected as {who}"), true);
            }
            Ok(Err(e)) => form.say(&e.to_string(), false),
            Err(_) => form.say("The check stopped.", false),
        }
    });
}

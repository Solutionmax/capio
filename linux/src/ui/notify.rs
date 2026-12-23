//! What `toast` says when the top bar helper does not run: an Ubuntu notification with the same words and buttons.
use super::toast::Phase;
use crate::core::history::CaptureRecord;
use gtk::prelude::*;
use gtk::{gio, glib};
use uuid::Uuid;

const NOTIFICATION_ID: &str = "capio-notice";

pub fn withdraw() {
    if let Some(app) = gio::Application::default() {
        app.withdraw_notification(NOTIFICATION_ID);
    }
}

/// Title, text and the same buttons, for the phases that end; the upload itself shows nothing.
pub fn notify(phase: &Phase, record: Option<&CaptureRecord>) {
    let Some(app) = gio::Application::default() else { return };
    let Some(n) = notification(phase, record) else { return };
    ensure_actions(&app);
    app.send_notification(Some(NOTIFICATION_ID), &n);
}

fn notification(phase: &Phase, record: Option<&CaptureRecord>) -> Option<gio::Notification> {
    let id = record.map(|r| r.id.to_string()).unwrap_or_default();
    if matches!(phase, Phase::Uploading(..)) {
        return None;
    }
    let (title, body) = phase.words();
    let n = gio::Notification::new(&title);
    n.set_body(Some(&body));
    n.set_icon(&gio::ThemedIcon::new("net.solutionmax.capio"));
    match phase {
        Phase::Link(link) => {
            n.add_button_with_target_value("Open Link", "app.capio-notice-open", Some(&link.to_variant()));
            n.add_button_with_target_value("Copy Again", "app.capio-notice-copy", Some(&link.to_variant()));
            n.add_button_with_target_value("Delete Link", "app.capio-notice-unlink", Some(&id.to_variant()));
        }
        Phase::Grabbed(_, _, Some(link)) => {
            n.add_button_with_target_value("Open Link", "app.capio-notice-open", Some(&link.to_variant()));
        }
        Phase::Saved(..) if record.is_some() => {
            n.add_button_with_target_value("Copy Link", "app.capio-notice-link", Some(&id.to_variant()));
            n.add_button_with_target_value("Show in Folder", "app.capio-notice-show", Some(&id.to_variant()));
            n.add_button_with_target_value("Delete", "app.capio-notice-delete", Some(&id.to_variant()));
        }
        Phase::TrimmedLink(..) if record.is_some() => {
            n.add_button_with_target_value("Delete Link", "app.capio-notice-unlink", Some(&id.to_variant()));
        }
        _ => {}
    }
    Some(n)
}

fn ensure_actions(app: &gio::Application) {
    if app.lookup_action("capio-notice-open").is_some() {
        return;
    }
    let Some(map) = app.dynamic_cast_ref::<gio::ActionMap>() else { return };
    let add = |name: &str, run: fn(&str)| {
        let a = gio::SimpleAction::new(name, Some(glib::VariantTy::STRING));
        a.connect_activate(move |_, v| {
            if let Some(s) = v.and_then(|v| v.str()) {
                run(s);
            }
        });
        map.add_action(&a);
    };
    add("capio-notice-open", |link| crate::ui::desktop::open_uri(link));
    add("capio-notice-copy", |link| crate::ui::clipboard::copy_text(link));
    add("capio-notice-link", |id| with_record(id, crate::library::upload_from_card));
    add("capio-notice-unlink", |id| with_record(id, crate::library::delete_upload));
    add("capio-notice-show", |id| with_record(id, |r| crate::ui::desktop::show_in_folder(&crate::library::path(r))));
    add("capio-notice-delete", |id| with_record(id, crate::library::delete));
}

fn with_record(id: &str, run: impl Fn(&CaptureRecord)) {
    if let Some(r) = Uuid::parse_str(id).ok().and_then(crate::library::record) {
        run(&r);
    }
}

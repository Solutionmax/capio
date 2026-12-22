//! Mirrors Capio/SettingsUpdates.swift: which Capio this is, whether there is a newer one, and how it comes in.
use crate::core::update_notes::short;
use crate::ui::settings_parts::{button, melt, rows, switch_row};
use crate::ui::{scenery, update};
use crate::{VERSION, prefs};
use gtk::glib;
use gtk::prelude::*;

pub const CSS: &str = r#"
.set-about { font-size: 20px; font-weight: 700; letter-spacing: -0.4px; }
.set-mark { border-radius: 17px; box-shadow: 0 6px 16px rgba(4,18,28,0.22); }
button.capio-go.set-go { min-height: 36px; border-radius: 18px; }
"#;

const MARK: i32 = 76;

pub fn page() -> gtk::Box {
    let p = prefs::get();
    let page = gtk::Box::new(gtk::Orientation::Vertical, 0);
    let about = about();
    melt(&about, 0);
    page.append(&about);
    page.append(&rows(
        &[
            switch_row("Look for updates", "When Capio starts and once a day", p.auto_check, |on| prefs::set(|p| p.auto_check = on)),
            switch_row("Install by itself", "When you are not capturing. Off asks first", p.auto_install, |on| prefs::set(|p| p.auto_install = on)),
        ],
        true,
        1,
    ));
    page
}

fn about() -> gtk::Box {
    let icon = gtk::DrawingArea::builder().content_width(MARK).content_height(MARK).valign(gtk::Align::Center).build();
    icon.set_accessible_role(gtk::AccessibleRole::Presentation);
    icon.add_css_class("set-mark");
    icon.set_draw_func(|_, cr, _, _| scenery::draw_mark(cr, f64::from(MARK), scenery::INDIGO));
    let name = gtk::Label::builder().label(format!("Capio {}", short(VERSION))).xalign(0.0).build();
    name.add_css_class("set-about");
    let status = gtk::Label::builder().xalign(0.0).wrap(true).build();
    status.add_css_class("set-note");
    let words = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(2).hexpand(true).valign(gtk::Align::Center).build();
    words.append(&name);
    words.append(&status);
    let place = gtk::Box::builder().valign(gtk::Align::Center).build();
    let line = gtk::Box::builder().spacing(18).margin_top(2).margin_bottom(18).build();
    line.append(&icon);
    line.append(&words);
    line.append(&place);

    // What the check says shows at once, also when it was started from the menu.
    let (status, place) = (status.downgrade(), place.downgrade());
    let show = move || {
        let (Some(status), Some(place)) = (status.upgrade(), place.upgrade()) else { return glib::ControlFlow::Break };
        status.set_text(&update::status());
        if let Some(old) = place.first_child() {
            place.remove(&old);
        }
        place.append(&check_button());
        glib::ControlFlow::Continue
    };
    let _ = show();
    update::connect_status(show);
    line
}

fn check_button() -> gtk::Button {
    let Some(version) = update::waiting() else { return button("Check now", "Looks for a new version", update::check_now) };
    let b = gtk::Button::with_label(&format!("Show {}", short(&version)));
    b.add_css_class("capio-go");
    b.add_css_class("set-go");
    b.set_tooltip_text(Some("What is new, and install it"));
    b.connect_clicked(|_| update::check_now());
    b
}

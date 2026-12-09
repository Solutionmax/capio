//! The Capio look in GTK CSS: indigo accent, same radii and sizes as the Mac app. Shared by every window.
//! OWNER: main (me). Add classes at the bottom of CSS if a part needs them; never restyle existing ones.

pub const CSS: &str = r#"
@define-color capio_accent #5B5CF0;
@define-color capio_ink #1C1D21;
"#;

/// Loads the CSS for the whole app. Called once at startup.
pub fn load() {
    let provider = gtk::CssProvider::new();
    provider.load_from_string(CSS);
    if let Some(display) = gtk::gdk::Display::default() {
        gtk::style_context_add_provider_for_display(&display, &provider, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
    }
}

/// Extra CSS from one part of the app (overlay, overview, recording bar). Each part keeps its own string.
pub fn add(css: &str) {
    let provider = gtk::CssProvider::new();
    provider.load_from_string(css);
    if let Some(display) = gtk::gdk::Display::default() {
        gtk::style_context_add_provider_for_display(&display, &provider, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
    }
}

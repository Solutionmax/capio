//! The look of the capture windows: CSS for the GTK parts, fonts and text layout for what cairo draws.
use crate::core::annotation::Rgba;
use gtk::{cairo, pango};
use std::cell::{Cell, RefCell};

/// Loaded once, the first time a capture window opens.
const CSS: &str = r#"
window.capio-clear, window.capio-clear.background { background: none; background-color: transparent; box-shadow: none; }
entry.capio-text, entry.capio-text > text {
  background: none; background-color: transparent; border: none; box-shadow: none; outline: none;
  padding: 0; margin: 0; min-height: 0;
}
entry.capio-text > text > placeholder { color: rgba(20,33,43,0.45); }
entry.capio-text.pale > text > placeholder { color: rgba(255,255,255,0.55); }
button.capio-win-btn {
  all: unset; font-size: 13px; font-weight: 500; padding: 0 14px; min-height: 28px; border-radius: 7px;
  background-color: white; color: #1C1D21;
  box-shadow: 0 1px 1px rgba(0,0,0,0.08), inset 0 0 0 1px rgba(0,0,0,0.18);
}
button.capio-win-btn:hover { background-image: linear-gradient(rgba(0,0,0,0.05), rgba(0,0,0,0.05)); }
button.capio-win-btn:active { background-image: linear-gradient(rgba(0,0,0,0.15), rgba(0,0,0,0.15)); }
button.capio-win-btn.primary { background-color: #5B5CF0; color: white; font-weight: 600; box-shadow: none; }
button.capio-win-btn:disabled { opacity: 0.45; }
"#;

thread_local! {
    static LOADED: Cell<bool> = const { Cell::new(false) };
    static FAMILY: RefCell<Option<String>> = const { RefCell::new(None) };
}

pub fn load() {
    if LOADED.with(|l| l.replace(true)) {
        return;
    }
    crate::ui::style::add(CSS);
}

/// The system font family (Settings, Fonts), so drawn text matches the rest of Ubuntu. "Sans" before GTK runs.
pub fn system_family() -> String {
    if let Some(f) = FAMILY.with(|f| f.borrow().clone()) {
        return f;
    }
    let family = gtk::is_initialized_main_thread()
        .then(gtk::Settings::default)
        .flatten()
        .and_then(|s| s.gtk_font_name())
        .and_then(|name| pango::FontDescription::from_string(&name).family().map(|f| f.to_string()))
        .filter(|f| !f.is_empty())
        .unwrap_or_else(|| "Sans".to_string());
    if gtk::is_initialized_main_thread() {
        set_family(&family);
    }
    family
}

/// Another thread cannot ask GTK: it is told the family (`system_family` on the GTK thread) before it draws text.
pub fn set_family(family: &str) {
    FAMILY.with(|f| *f.borrow_mut() = Some(family.to_string()));
}

/// The accent, for what cairo draws.
pub fn accent() -> Rgba {
    crate::ui::style::accent().shades().base
}

/// The system font at `size` user units (points in the overlay, pixels times scale in an export).
pub fn font(size: f64, weight: pango::Weight) -> pango::FontDescription {
    let mut d = pango::FontDescription::new();
    d.set_family(&system_family());
    d.set_weight(weight);
    d.set_absolute_size(size * f64::from(pango::SCALE));
    d
}

/// A one line layout for `cr`, without hinting, so text is as large on screen as in the saved picture.
pub fn layout(cr: &cairo::Context, text: &str, font: &pango::FontDescription) -> pango::Layout {
    let layout = pangocairo::functions::create_layout(cr);
    if let Ok(mut options) = cairo::FontOptions::new() {
        options.set_hint_metrics(cairo::HintMetrics::Off);
        options.set_hint_style(cairo::HintStyle::None);
        // GTK would take the colours of the screen's own dots, which is not how it is saved.
        options.set_antialias(cairo::Antialias::Gray);
        pangocairo::functions::context_set_font_options(&layout.context(), Some(&options));
        layout.context_changed();
    }
    layout.set_font_description(Some(font));
    layout.set_text(text);
    layout
}

/// Digits of equal width, for sizes and counters.
pub fn tabular(layout: &pango::Layout) {
    let attrs = pango::AttrList::new();
    attrs.insert(pango::AttrFontFeatures::new("tnum"));
    layout.set_attributes(Some(&attrs));
}

/// Logical width and height in user units.
pub fn size(layout: &pango::Layout) -> (f64, f64) {
    let (w, h) = layout.size();
    (f64::from(w) / f64::from(pango::SCALE), f64::from(h) / f64::from(pango::SCALE))
}

/// Pango attributes for a text entry: the drawing font at `size` in `color`, so typing looks like the result.
pub fn entry_attributes(size: f64, color: Rgba) -> pango::AttrList {
    let attrs = pango::AttrList::new();
    attrs.insert(pango::AttrFontDesc::new(&font(size, pango::Weight::Bold)));
    let c = |v: f64| (v.clamp(0.0, 1.0) * 65535.0).round() as u16;
    attrs.insert(pango::AttrColor::new_foreground(c(color.r), c(color.g), c(color.b)));
    attrs
}

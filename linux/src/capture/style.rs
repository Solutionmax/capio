//! The look of the capture windows: CSS for the GTK parts, fonts and text layout for what cairo draws.
use gtk::{cairo, pango};
use std::cell::{Cell, RefCell};

/// Loaded once, the first time a capture window opens.
const CSS: &str = r#"
window.capio-clear, window.capio-clear.background { background: none; background-color: transparent; box-shadow: none; }
entry.capio-text, entry.capio-text > text {
  background: none; background-color: transparent; border: none; box-shadow: none; outline: none;
  padding: 0; margin: 0; min-height: 0;
}
.capio-ready {
  background-color: #1F2024; border-radius: 26px; min-height: 52px; padding: 0 6px 0 16px; color: white;
  box-shadow: 0 8px 24px rgba(0,0,0,0.55), inset 0 0 0 1px rgba(255,255,255,0.1);
}
.capio-ready button { all: unset; }
.capio-ready .icon-button { min-width: 32px; min-height: 32px; border-radius: 16px; }
.capio-ready .icon-button:hover { background-color: rgba(255,255,255,0.14); }
.capio-ready .mic-name { font-size: 13px; font-weight: 500; color: rgba(255,255,255,0.85); min-height: 32px; }
.capio-ready .sep { background-color: rgba(255,255,255,0.2); min-width: 1px; min-height: 22px; }
.capio-ready .estimate { font-family: monospace; font-size: 12px; font-weight: 600; color: rgba(255,255,255,0.65); }
.capio-ready .gif-tag {
  font-size: 13px; font-weight: 800; letter-spacing: 0.4px; padding: 4px 8px; border-radius: 7px;
  background-color: #5B5CF0; color: white;
}
.capio-ready .no-sound { font-size: 12.5px; font-weight: 500; color: rgba(255,255,255,0.55); }
.capio-ready .chip {
  font-size: 12.5px; font-weight: 600; font-feature-settings: "tnum"; padding: 0 10px; min-height: 28px;
  border-radius: 14px; background-color: rgba(255,255,255,0.12);
}
.capio-ready .cancel { font-size: 13px; font-weight: 600; color: rgba(255,255,255,0.75); padding: 0 6px; min-height: 32px; }
.capio-ready .go {
  font-size: 14.5px; font-weight: 700; padding: 0 8px 0 14px; min-height: 40px; border-radius: 20px;
  background-color: #FF3B30; color: white;
}
.capio-ready .go .dot { background-color: white; border-radius: 6px; min-width: 11px; min-height: 11px; }
.capio-ready .go .key { background-color: rgba(255,255,255,0.22); border-radius: 6px; min-width: 26px; min-height: 24px; }
popover.capio-micmenu .header { font-size: 12px; font-weight: 600; opacity: 0.6; padding: 4px 10px; }
button.capio-win-btn {
  all: unset; font-size: 13px; font-weight: 500; padding: 0 14px; min-height: 28px; border-radius: 7px;
  background-color: white; color: #1C1D21;
  box-shadow: 0 1px 1px rgba(0,0,0,0.08), inset 0 0 0 1px rgba(0,0,0,0.18);
}
button.capio-win-btn:hover { background-image: linear-gradient(rgba(0,0,0,0.05), rgba(0,0,0,0.05)); }
button.capio-win-btn:active { background-image: linear-gradient(rgba(0,0,0,0.15), rgba(0,0,0,0.15)); }
button.capio-win-btn.primary { background-color: #5B5CF0; color: white; font-weight: 600; box-shadow: none; }
button.capio-win-btn:disabled { opacity: 0.45; }
.capio-pin { border-radius: 10px; box-shadow: 0 4px 16px rgba(0,0,0,0.35), 0 0 0 1px rgba(0,0,0,0.25); }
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
        FAMILY.with(|f| *f.borrow_mut() = Some(family.clone()));
    }
    family
}

/// The system font at `size` user units (points in the overlay, pixels times scale in an export).
pub fn font(size: f64, weight: pango::Weight) -> pango::FontDescription {
    let mut d = pango::FontDescription::new();
    d.set_family(&system_family());
    d.set_weight(weight);
    d.set_absolute_size(size * f64::from(pango::SCALE));
    d
}

pub fn mono(size: f64, weight: pango::Weight) -> pango::FontDescription {
    let mut d = font(size, weight);
    d.set_family("monospace");
    d
}

/// A one line layout for `cr`, without hinting, so text is as large on screen as in the saved picture.
pub fn layout(cr: &cairo::Context, text: &str, font: &pango::FontDescription) -> pango::Layout {
    let layout = pangocairo::functions::create_layout(cr);
    if let Ok(mut options) = cairo::FontOptions::new() {
        options.set_hint_metrics(cairo::HintMetrics::Off);
        options.set_hint_style(cairo::HintStyle::None);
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
pub fn entry_attributes(size: f64, color: crate::core::annotation::Rgba) -> pango::AttrList {
    let attrs = pango::AttrList::new();
    attrs.insert(pango::AttrFontDesc::new(&font(size, pango::Weight::Bold)));
    let c = |v: f64| (v.clamp(0.0, 1.0) * 65535.0).round() as u16;
    attrs.insert(pango::AttrColor::new_foreground(c(color.r), c(color.g), c(color.b)));
    attrs
}

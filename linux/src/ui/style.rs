//! The Capio look in GTK CSS, shared by every window: the same two glasses as Capio/Glass.swift on the Mac.
//! HUD: smoked, always dark, on top of the screen, for doing (the bar, the card, recording). Pane: light or dark, for
//! looking things up (overview, clipboard, settings, update). One accent that means "press me" or "picked"; red only
//! records. GNOME gives an app no blur of what lies behind its window, so the glass here is nearly solid.
//! Each window adds its own classes with `add`; colours come from the names below, never as numbers.
use crate::core::annotation::Rgba;
use crate::core::look::{Accent, hex_text};
use crate::prefs;
use gtk::gio;
use gtk::prelude::*;
use std::cell::RefCell;

/// Classes for every window. `capio-hud` or `capio-pane` goes on the box that is the glass; leave 40 px around it.
const CLASSES: &str = r#"
window.capio-window, window.capio-window.background { background: none; box-shadow: none; }
.capio-hud, .capio-pane { font-family: Inter, "Adwaita Sans", Cantarell, Ubuntu, sans-serif; }
.capio-hud {
  color: @hud_ink; background: linear-gradient(@hud_top, @hud_low); border-radius: 28px;
  box-shadow: inset 0 1px 0 rgba(255,255,255,0.34), inset 0 0 0 1px rgba(255,255,255,0.13), 0 0 0 1px rgba(0,0,0,0.42),
    0 5px 12px rgba(0,0,0,0.2), 0 14px 34px rgba(0,0,0,0.34);
}
.capio-pane {
  color: @pane_ink; background: linear-gradient(@pane_top, @pane_low); border-radius: 28px;
  box-shadow: inset 0 1px 0 @pane_shine, inset 0 0 0 1px @pane_line, 0 0 0 1px rgba(0,0,0,0.22),
    0 5px 12px rgba(0,0,0,0.14), 0 20px 34px rgba(0,0,0,0.3);
}
.capio-hud .dim { color: @hud_mute; }
.capio-pane .dim { color: @pane_mute; }
.capio-pod { min-height: 40px; padding: 8px; border-radius: 28px; }
.num { font-feature-settings: "tnum"; }

/* A round button on glass: a symbol, a word, or both. */
button.capio-btn {
  all: unset; min-width: 40px; min-height: 40px; border-radius: 20px; font-size: 14px; font-weight: 600;
  transition: background-color 120ms ease-out, transform 160ms cubic-bezier(0.3, 1.6, 0.5, 1);
}
button.capio-btn.text { padding: 0 14px; }
button.capio-btn.small { min-width: 32px; min-height: 32px; border-radius: 16px; font-size: 13px; }
button.capio-btn:hover { background-color: alpha(currentColor, 0.11); }
button.capio-btn:active { transform: scale(0.94); }
button.capio-btn.soft, button.capio-btn.soft-on { background-color: alpha(currentColor, 0.1); }
button.capio-btn.soft:hover, button.capio-btn.soft-on { background-color: alpha(currentColor, 0.2); }
button.capio-btn.on { color: white; background: @accent; }
button.capio-btn:disabled { opacity: 0.35; }
button.capio-btn:focus-visible, button.capio-go:focus-visible { outline: 2px solid @accent_lit; outline-offset: 2px; }

/* The one big button: the accent, or red when it records. */
button.capio-go {
  all: unset; min-height: 40px; padding: 0 18px; border-radius: 20px; font-size: 14px; font-weight: 600; color: white;
  background: linear-gradient(@accent_high, @accent 50%, @accent_low);
  box-shadow: inset 0 1px 0 rgba(255,255,255,0.5), inset 0 0 0 1px rgba(255,255,255,0.14), 0 3px 10px alpha(@accent, 0.4);
  transition: filter 120ms ease-out, transform 160ms cubic-bezier(0.3, 1.6, 0.5, 1);
}
button.capio-go.tall { min-height: 56px; padding: 0 24px; border-radius: 28px; font-size: 15.5px; }
button.capio-go.record {
  background: linear-gradient(#FF6257, #F0372F 50%, #DD231C);
  box-shadow: inset 0 1px 0 rgba(255,255,255,0.5), inset 0 0 0 1px rgba(255,255,255,0.14), 0 3px 10px rgba(240,55,47,0.4);
}
button.capio-go:hover { filter: brightness(1.06); }
button.capio-go:active { transform: scale(0.96); }
button.capio-go:disabled { opacity: 0.45; }
button.capio-go .key { opacity: 0.75; font-size: 13px; font-weight: 500; }

/* A few choices next to each other, the picked one on a light patch. */
.capio-seg { padding: 3px; border-radius: 19px; background-color: alpha(currentColor, 0.08); }
.capio-seg > button { all: unset; min-height: 32px; padding: 0 14px; border-radius: 16px; font-size: 13px; font-weight: 600; }
.capio-seg > button:hover { background-color: alpha(currentColor, 0.07); }
.capio-seg > button.on { background-color: @seg_on; color: @seg_ink; box-shadow: 0 1px 3px rgba(0,0,0,0.2); }
.capio-hud .capio-seg > button.on { background-color: rgba(255,255,255,0.24); color: @hud_ink; }

.capio-pane entry.capio-find {
  min-height: 40px; padding: 0 14px; border-radius: 20px; font-size: 14px; color: inherit; border: none; outline: none;
  background: alpha(currentColor, 0.08); box-shadow: none;
}
.capio-pane entry.capio-find:focus-within { box-shadow: inset 0 0 0 2px @accent; }
"#;

/// The old names (`capio_accent`, `capio_ink`) stay until no window uses them.
fn tokens(accent: Accent, dark: bool) -> String {
    let s = accent.shades();
    let name = |n: &str, c: Rgba| format!("@define-color {n} {};\n", hex_text(c));
    let mut css: String = [
        ("accent", s.base),
        ("accent_high", s.high),
        ("accent_low", s.low),
        ("accent_track", s.track),
        ("capio_accent", s.base),
        // Small accent text: the light one on a dark pane.
        ("accent_text", if dark { s.lit } else { s.low }),
        ("accent_lit", s.lit),
    ]
    .into_iter()
    .map(|(n, c)| name(n, c))
    .collect();
    css += "@define-color hud_ink #F5F8FA;\n@define-color hud_mute #B4BEC7;\n@define-color hud_top rgba(52,61,71,0.97);\n\
            @define-color hud_low rgba(27,34,42,0.97);\n@define-color hud_ok #7BE39D;\n@define-color record #F0372F;\n\
            @define-color switch_on #1E9E50;\n";
    css + if dark {
        "@define-color pane_ink #F2F5F7;\n@define-color pane_mute #A9B4BD;\n@define-color pane_top rgba(45,54,63,0.985);\n\
         @define-color pane_low rgba(30,37,45,0.985);\n@define-color pane_shine rgba(255,255,255,0.3);\n\
         @define-color pane_line rgba(255,255,255,0.13);\n@define-color tile rgba(255,255,255,0.07);\n\
         @define-color seg_on rgba(255,255,255,0.22);\n@define-color seg_ink #FFFFFF;\n@define-color capio_ink #F2F5F7;\n\
         @define-color pane_ok #7BE39D;\n@define-color pane_warn #FF9A90;\n@define-color pane_mark #FFB27A;\n"
    } else {
        "@define-color pane_ink #14212B;\n@define-color pane_mute #51606C;\n@define-color pane_top rgba(247,250,251,0.985);\n\
         @define-color pane_low rgba(231,238,242,0.985);\n@define-color pane_shine rgba(255,255,255,0.95);\n\
         @define-color pane_line rgba(255,255,255,0.5);\n@define-color tile rgba(255,255,255,0.62);\n\
         @define-color seg_on #FFFFFF;\n@define-color seg_ink #14212B;\n@define-color capio_ink #1C1D21;\n\
         @define-color pane_ok #127339;\n@define-color pane_warn #B3261E;\n@define-color pane_mark #C2410C;\n"
    }
}

thread_local! {
    static TOKENS: RefCell<Option<gtk::CssProvider>> = const { RefCell::new(None) };
    static SYSTEM: RefCell<Option<gio::Settings>> = const { RefCell::new(None) };
}

/// GNOME's own light or dark, where it has one.
fn system_is_dark() -> bool {
    SYSTEM.with(|s| s.borrow().as_ref().is_some_and(|s| s.string("color-scheme") == "prefer-dark"))
}

/// Whether panes are dark now: the choice in Settings, or what Ubuntu does.
pub fn is_dark() -> bool {
    match prefs::get().look.as_str() {
        "light" => false,
        "dark" => true,
        _ => system_is_dark(),
    }
}

/// The accent the user chose.
pub fn accent() -> Accent {
    Accent::stored(&prefs::get().accent)
}

/// Loads the CSS for the whole app and follows the settings and Ubuntu. Called once at startup.
pub fn load() {
    let schema = gio::SettingsSchemaSource::default().and_then(|s| s.lookup("org.gnome.desktop.interface", true));
    if schema.is_some_and(|s| s.has_key("color-scheme")) {
        let settings = gio::Settings::new("org.gnome.desktop.interface");
        settings.connect_changed(Some("color-scheme"), |_, _| refresh());
        SYSTEM.with(|s| *s.borrow_mut() = Some(settings));
    }
    let provider = gtk::CssProvider::new();
    show(&provider);
    TOKENS.with(|t| *t.borrow_mut() = Some(provider));
    refresh();
    add(CLASSES);
    prefs::connect_changed(refresh);
}

fn refresh() {
    let dark = is_dark();
    let css = tokens(accent(), dark);
    TOKENS.with(|t| {
        if let Some(p) = t.borrow().as_ref() {
            p.load_from_string(&css);
        }
    });
    if let Some(s) = gtk::Settings::default() {
        s.set_gtk_application_prefer_dark_theme(dark);
    }
}

fn show(provider: &gtk::CssProvider) {
    if let Some(display) = gtk::gdk::Display::default() {
        gtk::style_context_add_provider_for_display(&display, provider, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
    }
}

/// Extra CSS from one part of the app (overlay, overview, recording bar). Each part keeps its own string.
pub fn add(css: &str) {
    let provider = gtk::CssProvider::new();
    provider.load_from_string(css);
    show(&provider);
}

/// False when the user asked Ubuntu for less movement: then things appear without a spring.
pub fn moves() -> bool {
    gtk::Settings::default().is_none_or(|s| s.is_gtk_enable_animations())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_colour_the_classes_use_has_a_value_in_light_and_dark() {
        let names: Vec<&str> = CLASSES
            .split('@')
            .skip(1)
            .map(|s| s.split(|c: char| !c.is_ascii_alphanumeric() && c != '_').next().unwrap_or(""))
            .collect();
        for dark in [false, true] {
            let css = tokens(Accent::Coral, dark);
            for n in &names {
                assert!(css.contains(&format!("@define-color {n} ")), "{n} in dark {dark}");
            }
            assert!(css.contains("@define-color accent #C8432B;"));
        }
    }
}

//! Mirrors Capio/SettingsLook.swift: the pages Appearance and Screenshots.
use crate::core::look::{Accent, hex_text};
use crate::core::private_details::{CoverChoice, PrivateChoice};
use crate::core::quality::{ImageFormat, ImageSize};
use crate::ui::settings_parts::{choices, melt, note, row, rows, say, set_note, switch_row};
use crate::ui::{quality_hints, scenery, settings_inks};
use crate::{capture::icons::rounded, core::annotation::Rgba, prefs};
use gtk::accessible::Property;
use gtk::cairo;
use gtk::prelude::*;
use std::rc::Rc;

pub const CSS: &str = r#"
button.set-tile { all: unset; border-radius: 20px; font-size: 14px; font-weight: 600; transition: transform 160ms cubic-bezier(0.3, 1.6, 0.5, 1); }
button.set-tile:active { transform: scale(0.98); }
button.set-tile > box > .pic { border-radius: 18px; box-shadow: 0 0 0 1px rgba(8,22,30,0.22); outline: 2.5px solid transparent; outline-offset: 2px;
  transition: outline-color 200ms ease-out, outline-offset 240ms cubic-bezier(0.3, 1.7, 0.5, 1); }
button.set-tile.on > box > .pic { outline-color: @accent; outline-offset: 4px; }
button.set-tile:focus-visible > box > .pic { outline-color: @pane_ink; outline-offset: 4px; }
button.set-dot { all: unset; min-width: 28px; min-height: 28px; border-radius: 14px; box-shadow: inset 0 0 0 1px rgba(0,0,0,0.18);
  outline: 2.5px solid transparent; outline-offset: 2px; transition: transform 300ms cubic-bezier(0.3, 1.7, 0.5, 1), outline-color 160ms ease-out; }
button.set-dot.on { transform: scale(0.8); outline-color: @pane_ink; outline-offset: 4px; }
button.set-dot:focus-visible:not(.on) { outline-color: @pane_mute; }
button.set-dot.on:focus-visible { outline-color: @accent_text; }
"#;

const LOOKS: [(&str, &str, &str); 3] =
    [("light", "Light", "Always light"), ("dark", "Dark", "Always dark"), ("auto", "Same as Ubuntu", "Follows your Ubuntu")];
const DIMS: [(&str, &str); 3] = [("light", "Light"), ("normal", "Normal"), ("dark", "Dark")];

/// The round colours, each from light to dark as the buttons are.
pub fn dots_css() -> String {
    let one = |a: Accent| {
        let s = a.shades();
        format!("button.set-dot.{} {{ background: linear-gradient({}, {}); }}\n", a.name(), hex_text(s.high), hex_text(s.low))
    };
    Accent::ALL.into_iter().map(one).collect()
}

pub fn look_page() -> gtk::Box {
    let p = prefs::get();
    let page = gtk::Box::new(gtk::Orientation::Vertical, 12);
    let tiles = gtk::Box::builder().spacing(13).homogeneous(true).accessible_role(gtk::AccessibleRole::RadioGroup).build();
    tiles.update_property(&[Property::Label("Light or dark")]);
    // The page is made for one look; anything unknown in the file is what Ubuntu does.
    let look = LOOKS.iter().find(|(n, ..)| *n == p.look).map_or("auto", |(n, ..)| *n);
    let pictures = LOOKS.map(|(name, ..)| picture(name));
    let buttons: Vec<(&str, gtk::Button)> =
        LOOKS.iter().zip(&pictures).map(|((n, title, tip), picture)| (*n, tile(picture, title, tip))).collect();
    pick_one(&buttons, look, |name| prefs::set(|p| p.look = name.to_string()));
    buttons.iter().for_each(|(_, b)| tiles.append(b));
    melt(&tiles, 0);
    page.append(&tiles);

    let dim = DIMS.iter().find(|(n, _)| *n == p.dim).map_or("normal", |(n, _)| *n).to_string();
    let dims: Vec<(String, String)> = DIMS.iter().map(|(n, t)| (n.to_string(), t.to_string())).collect();
    page.append(&rows(
        &[
            row("Colour", Some(&note("For the button you press most and for what is chosen")), &[&accents(&p.accent, pictures)]),
            row(
                "Dim the screen",
                Some(&note("While you choose what to capture")),
                &[&choices("Dim the screen", &dims, &dim, |v| prefs::set(|p| p.dim = v))],
            ),
        ],
        true,
        1,
    ));
    page
}

/// Buttons of which one is picked; a press picks another and tells `picked`.
fn pick_one(buttons: &[(&'static str, gtk::Button)], now: &str, picked: impl Fn(&'static str) + 'static) {
    let show = |b: &gtk::Button, on: bool| {
        if on { b.add_css_class("on") } else { b.remove_css_class("on") }
        b.update_state(&[gtk::accessible::State::Checked(crate::ui::settings_parts::tristate(on))]);
    };
    let (all, picked) = (Rc::new(buttons.iter().map(|(n, b)| (*n, b.downgrade())).collect::<Vec<_>>()), Rc::new(picked));
    for (name, b) in buttons {
        show(b, *name == now);
        let (name, all, picked) = (*name, all.clone(), picked.clone());
        b.connect_clicked(move |_| {
            all.iter().filter_map(|(n, b)| Some((*n, b.upgrade()?))).for_each(|(n, b)| show(&b, n == name));
            picked(name);
        });
    }
}

/// A small window in a landscape, light, dark or half of each.
fn picture(name: &'static str) -> gtk::DrawingArea {
    let picture = gtk::DrawingArea::builder().height_request(104).hexpand(true).overflow(gtk::Overflow::Hidden).build();
    picture.add_css_class("pic");
    picture.set_accessible_role(gtk::AccessibleRole::Presentation);
    picture.set_draw_func(move |_, cr, w, h| draw_tile(cr, f64::from(w), f64::from(h), name, crate::ui::style::accent().shades().base));
    picture
}

fn tile(picture: &gtk::DrawingArea, title: &str, tip: &str) -> gtk::Button {
    let inside = gtk::Box::new(gtk::Orientation::Vertical, 9);
    inside.set_margin_top(6);
    inside.set_margin_bottom(9);
    inside.append(picture);
    inside.append(&gtk::Label::new(Some(title)));
    let b = gtk::Button::builder().child(&inside).accessible_role(gtk::AccessibleRole::Radio).build();
    b.add_css_class("set-tile");
    say(&b, title, tip);
    b
}

fn draw_tile(cr: &cairo::Context, w: f64, h: f64, name: &str, accent: Rgba) {
    let fill = |c: Rgba| {
        cr.set_source_rgba(c.r, c.g, c.b, c.a);
        let _ = cr.fill();
    };
    let (light, dark) = (Rgba::hex(0xF2F7FA).with_alpha(0.88), Rgba::hex(0x141B22).with_alpha(0.88));
    let (x, y, wide, high) = (w * 0.2, h * 0.26, w * 0.9, h * 0.84);
    scenery::draw(cr, w, h, 2.6, (0.6, 0.7));
    rounded(cr, x, y, wide, high, 12.0);
    fill(if name == "dark" { dark } else { light });
    rounded(cr, x + 12.0, y + 12.0, 34.0, 8.0, 4.0);
    fill(accent);
    rounded(cr, x + 12.0, y + 28.0, wide - 42.0, 26.0, 7.0);
    fill(Rgba::hex(0x808E98).with_alpha(0.34));
    if name == "auto" {
        cr.rectangle(w / 2.0, y, w / 2.0, high);
        fill(dark.with_alpha(0.94));
    }
}

/// The pictures of the tiles show the colour too, and nothing else tells them that it changed.
fn accents(now: &str, pictures: [gtk::DrawingArea; 3]) -> gtk::Widget {
    let line = gtk::Box::builder().spacing(9).accessible_role(gtk::AccessibleRole::RadioGroup).build();
    line.update_property(&[Property::Label("Colour")]);
    let buttons: Vec<(&str, gtk::Button)> = Accent::ALL
        .into_iter()
        .map(|a| {
            let b = gtk::Button::builder().accessible_role(gtk::AccessibleRole::Radio).build();
            b.add_css_class("set-dot");
            b.add_css_class(a.name());
            say(&b, a.title(), a.title());
            (a.name(), b)
        })
        .collect();
    let pictures = pictures.map(|p| p.downgrade());
    pick_one(&buttons, Accent::stored(now).name(), move |name| {
        prefs::set(|p| p.accent = name.to_string());
        pictures.iter().filter_map(|p| p.upgrade()).for_each(|p| p.queue_draw());
    });
    buttons.iter().for_each(|(_, b)| line.append(b));
    line.upcast()
}

// ---- Screenshots ----

pub fn screenshots_page() -> gtk::Box {
    let p = prefs::get();
    let format = ImageFormat::from_stored(&p.image_format);
    let size = ImageSize::from_stored(&p.image_size);
    let format_line = note(&quality_hints::image_hint(format.stored(), ImageSize::Retina.stored()));
    let size_line = note(size_hint(size));
    let formats = ImageFormat::ALL.map(|f| (f, f.title().to_string()));
    let sizes = ImageSize::ALL.map(|s| (s, s.title().to_string()));
    let format_choices = {
        let line = format_line.clone();
        choices("Save as", &formats, &format, move |f| {
            prefs::set(|p| p.image_format = f.stored().to_string());
            set_note(&line, &quality_hints::image_hint(f.stored(), ImageSize::Retina.stored()), false);
        })
    };
    let size_choices = {
        let line = size_line.clone();
        choices("Size", &sizes, &size, move |s| {
            prefs::set(|p| p.image_size = s.stored().to_string());
            set_note(&line, size_hint(s), false);
        })
    };
    let details = PrivateChoice::ALL.map(|c| (c, c.title().to_string()));
    let covers = CoverChoice::ALL.map(|c| (c, c.title().to_string()));
    let cover = CoverChoice::from_stored(&p.covers);
    let cover_line = note(cover_hint(cover));
    let details_choices = choices("Private details", &details, &PrivateChoice::from_stored(&p.private_details), |c| {
        prefs::set(|p| p.private_details = c.stored().to_string())
    });
    let cover_choices = {
        let line = cover_line.clone();
        choices("What covers them", &covers, &cover, move |c| {
            prefs::set(|p| p.covers = c.stored().to_string());
            set_note(&line, cover_hint(c), false);
        })
    };
    rows(
        &[
            row("Save as", Some(&format_line), &[&format_choices]),
            row("Size", Some(&size_line), &[&size_choices]),
            row("Private details", Some(&note("Addresses, numbers and keys in your picture")), &[&details_choices]),
            row("What covers them", Some(&cover_line), &[&cover_choices]),
            row("Colours for drawing", Some(&note("Every tool keeps its own")), &[&settings_inks::wells()]),
            switch_row("Window shadow", "Around one window. In a JPEG it lies on white", p.window_shadow, |on| {
                prefs::set(|p| p.window_shadow = on)
            }),
            switch_row("Play a sound", "When a screenshot is taken", p.screenshot_sound, |on| prefs::set(|p| p.screenshot_sound = on)),
        ],
        false,
        0,
    )
}

fn cover_hint(cover: CoverChoice) -> &'static str {
    if cover == CoverChoice::Label { "A label says what was there" } else { "Nothing says what was there" }
}

fn size_hint(size: ImageSize) -> &'static str {
    match size {
        ImageSize::Retina => "HiDPI keeps every pixel, Normal is half on a sharp screen",
        ImageSize::Normal => "Half as wide on a sharp screen, a little soft when you zoom in",
    }
}

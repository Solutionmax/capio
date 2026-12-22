//! Mirrors Capio/Scenery.swift: the small landscape behind the pictures in the settings, folded ribbons in morning light;
//! and CapioCore/Icon.swift: the app icon, so it can also be grey and fill up.
use crate::capture::icons::rounded;
use crate::core::annotation::{Palette, Rgba};
use gtk::cairo;
use std::cell::RefCell;

const RIBBONS: [u32; 8] = [0xF2C4A8, 0xEE9C73, 0xD96F58, 0x5E8F9B, 0x2F7486, 0x1C566A, 0x103D50, 0x0A2A3A];
const WIDTH: f64 = 960.0;
const HEIGHT: f64 = 600.0;

thread_local! {
    static PICTURE: RefCell<Option<cairo::ImageSurface>> = const { RefCell::new(None) };
}

fn lighter(c: Rgba, t: f64) -> Rgba {
    Rgba::new(c.r + (1.0 - c.r) * t, c.g + (0.95 - c.g) * t, c.b + (0.88 - c.b) * t, 1.0)
}

fn mix(a: Rgba, b: Rgba, t: f64) -> Rgba {
    Rgba::new(a.r + (b.r - a.r) * t, a.g + (b.g - a.g) * t, a.b + (b.b - a.b) * t, 1.0)
}

fn gradient(cr: &cairo::Context, line: (f64, f64, f64, f64), colors: &[Rgba]) {
    let g = cairo::LinearGradient::new(line.0, line.1, line.2, line.3);
    for (i, c) in colors.iter().enumerate() {
        g.add_color_stop_rgba(i as f64 / (colors.len() - 1).max(1) as f64, c.r, c.g, c.b, c.a);
    }
    let _ = cr.set_source(&g);
}

/// The upper edge of ribbon `i` at `u`, 0 to 1 from the left.
fn edge(i: usize, u: f64) -> f64 {
    let (k, n) = (i as f64 / (RIBBONS.len() - 1) as f64, i as f64);
    let wave = 0.13 * (u * (3.1 + k * 1.3) + 1.1 + n * 0.83).sin() * (1.0 - 0.35 * k);
    HEIGHT * (0.40 + k * 0.47 + wave + 0.045 * (u * 7.3 + n * 1.9).sin())
}

fn ribbon(cr: &cairo::Context, i: usize) {
    let color = Rgba::hex(RIBBONS[i]);
    let shape = |down: f64| {
        cr.new_path();
        (0..=60).for_each(|x| cr.line_to(WIDTH * f64::from(x) / 60.0, edge(i, f64::from(x) / 60.0) + down));
        cr.line_to(WIDTH, HEIGHT);
        cr.line_to(0.0, HEIGHT);
        cr.close_path();
    };
    // The fold above lies in its shadow: cairo has no blur, so a few thin ones on top of each other.
    for step in 0..12 {
        shape(-f64::from(step) * 1.8);
        cr.set_source_rgba(0.03, 0.12, 0.18, 0.045);
        let _ = cr.fill();
    }
    shape(0.0);
    let top = (0..=20).map(|x| edge(i, f64::from(x) / 20.0)).fold(f64::MAX, f64::min);
    gradient(cr, (WIDTH * 0.4, top, WIDTH * 0.6, top + HEIGHT * 0.26), &[lighter(color, 0.3), lighter(color, 0.06), color]);
    let _ = cr.fill();
}

fn picture() -> Option<cairo::ImageSurface> {
    if let Some(p) = PICTURE.with(|p| p.borrow().clone()) {
        return Some(p);
    }
    let surface = cairo::ImageSurface::create(cairo::Format::Rgb24, WIDTH as i32, HEIGHT as i32).ok()?;
    let cr = cairo::Context::new(&surface).ok()?;
    gradient(&cr, (WIDTH * 0.4, 0.0, WIDTH * 0.6, HEIGHT * 0.55), &[0x7FB9CE, 0xBFDDDD, 0xF3DCCB].map(Rgba::hex));
    let _ = cr.paint();
    (0..RIBBONS.len()).for_each(|i| ribbon(&cr, i));
    drop(cr);
    PICTURE.with(|p| *p.borrow_mut() = Some(surface.clone()));
    Some(surface)
}

/// The landscape in (0, 0, `w`, `h`), cut so that a part of it fills that: `zoom` times as wide, `at` 0 to 1 from the left
/// and the top. Whoever calls it clips.
pub fn draw(cr: &cairo::Context, w: f64, h: f64, zoom: f64, at: (f64, f64)) {
    let Some(surface) = picture() else { return };
    let scale = w * zoom / WIDTH;
    let _ = cr.save();
    cr.translate((w - WIDTH * scale) * at.0, (h - HEIGHT * scale) * at.1);
    cr.scale(scale, scale);
    let _ = cr.set_source_surface(&surface, 0.0, 0.0);
    let _ = cr.paint();
    let _ = cr.restore();
}

/// What the app icon is made of while an update comes in.
pub const GREY: Rgba = Rgba::hex(0xB2BAC5);
pub const INDIGO: Rgba = Palette::INDIGO;

/// The Capio icon at (0, 0), `b` wide: viewfinder corners and a shutter dot. Without the empty edge around it.
pub fn draw_mark(cr: &cairo::Context, b: f64, accent: Rgba) {
    let (white, black) = (Rgba::hex(0xFFFFFF), Rgba::hex(0));
    let shape = || rounded(cr, 0.0, 0.0, b, b, b * 0.225);
    shape();
    gradient(cr, (0.0, 0.0, 0.0, b), &[mix(accent, white, 0.24), mix(accent, black, 0.16)]);
    let _ = cr.fill();
    let gloss = cairo::RadialGradient::new(b / 2.0, 0.0, 0.0, b / 2.0, 0.0, b * 0.9);
    gloss.add_color_stop_rgba(0.0, 1.0, 1.0, 1.0, 0.42);
    gloss.add_color_stop_rgba(0.6, 1.0, 1.0, 1.0, 0.0);
    let _ = cr.set_source(&gloss);
    shape();
    let _ = cr.fill();
    rounded(cr, b * 0.008, b * 0.008, b * 0.984, b * 0.984, b * 0.218);
    cr.set_source_rgba(1.0, 1.0, 1.0, 0.35);
    cr.set_line_width(b * 0.015);
    let _ = cr.stroke();

    let (lo, hi, arm) = (b * 0.27, b * 0.73, b * 0.13);
    cr.set_source_rgb(1.0, 1.0, 1.0);
    cr.set_line_width(b * 0.07);
    cr.set_line_cap(cairo::LineCap::Round);
    cr.set_line_join(cairo::LineJoin::Round);
    for (x, y, dx, dy) in [(lo, lo, arm, arm), (hi, lo, -arm, arm), (hi, hi, -arm, -arm), (lo, hi, arm, -arm)] {
        cr.new_path();
        cr.move_to(x, y + dy);
        cr.line_to(x, y);
        cr.line_to(x + dx, y);
        let _ = cr.stroke();
    }
    let dot = |r: f64| cr.arc(b / 2.0, b / 2.0, r, 0.0, std::f64::consts::TAU);
    dot(b * 0.11);
    let _ = cr.fill();
    cr.set_source_rgb(accent.r, accent.g, accent.b);
    dot(b * 0.045);
    let _ = cr.fill();
}

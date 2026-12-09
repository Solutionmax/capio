//! Mirrors Capio/Countdown.swift: the circle over the selection. The numbers (choices, the chip, where a running
//! countdown is) are in `core::recording_choices::countdown`.
use super::{render, style};
use crate::core::annotation::Rgba;
use crate::core::geometry::Rect;
use gtk::{cairo, pango};

pub const DIAMETER: f64 = 130.0;
const DIM: Rgba = Rgba::new(20.0 / 255.0, 20.0 / 255.0, 24.0 / 255.0, 0.62);
const RED: Rgba = Rgba::hex(0xFF3B30);

/// The big number in a dark circle with a red ring that runs round each second, and the keys under it.
pub fn draw(cr: &cairo::Context, selection: &Rect, bounds: &Rect, number: u32, progress: f64) {
    let (cx, cy) = (selection.mid_x(), selection.mid_y());
    let r = DIAMETER / 2.0;
    let tau = std::f64::consts::TAU;
    cr.new_path();
    cr.arc(cx, cy, r, 0.0, tau);
    set(cr, DIM);
    let _ = cr.fill();
    cr.arc(cx, cy, r - 2.5, 0.0, tau);
    set(cr, Rgba::gray(1.0, 0.18));
    cr.set_line_width(5.0);
    let _ = cr.stroke();
    if progress > 0.0 {
        // From twelve o'clock, clockwise.
        let start = -std::f64::consts::FRAC_PI_2;
        cr.new_path();
        cr.arc(cx, cy, r - 2.5, start, start + tau * progress.min(1.0));
        set(cr, RED);
        cr.set_line_cap(cairo::LineCap::Round);
        let _ = cr.stroke();
    }
    let digits = style::layout(cr, &number.to_string(), &style::font(64.0, pango::Weight::Heavy));
    let (w, h) = style::size(&digits);
    cr.move_to(cx - w / 2.0, cy - h / 2.0);
    set(cr, Rgba::gray(1.0, 1.0));
    pangocairo::functions::show_layout(cr, &digits);
    draw_note(cr, selection, bounds, number, cy + r);
}

/// "Recording starts in 3 · ⏎ now · Esc cancel", the keys in light caps: under the selection on the dim. Without
/// room there it goes inside, under the circle, on a dark pill so it reads on any content.
fn draw_note(cr: &cairo::Context, selection: &Rect, bounds: &Rect, number: u32, circle_bottom: f64) {
    let text_font = style::font(14.0, pango::Weight::Semibold);
    let key_font = style::mono(12.0, pango::Weight::Semibold);
    let parts = [
        (format!("Recording starts in {number} · "), false),
        ("⏎".to_string(), true),
        (" now · ".to_string(), false),
        ("Esc".to_string(), true),
        (" cancel".to_string(), false),
    ];
    let cap_pad = 6.0;
    let pieces: Vec<(pango::Layout, bool, f64)> = parts
        .iter()
        .map(|(t, key)| {
            let l = style::layout(cr, t, if *key { &key_font } else { &text_font });
            let w = style::size(&l).0 + if *key { 2.0 * cap_pad } else { 0.0 };
            (l, *key, w)
        })
        .collect();
    let total: f64 = pieces.iter().map(|p| p.2).sum();
    let line = style::size(&pieces[0].0).1;
    let mut x = selection.mid_x() - total / 2.0;
    let below = selection.max_y() + 16.0;
    let fits = below + line + 8.0 <= bounds.max_y();
    let top = if fits { below } else { (circle_bottom + 22.0).min(selection.max_y() - line - 14.0) };
    if !fits {
        let h = line + 14.0;
        super::icons::rounded(cr, x - 14.0, top - 7.0, total + 28.0, h, h / 2.0);
        set(cr, DIM);
        let _ = cr.fill();
    }
    for (layout, key, width) in pieces {
        if key {
            super::icons::rounded(cr, x, top - 2.0, width, line + 4.0, 5.0);
            set(cr, Rgba::gray(1.0, 0.2));
            let _ = cr.fill();
            let kh = style::size(&layout).1;
            cr.move_to(x + cap_pad, top + (line - kh) / 2.0);
            set(cr, Rgba::gray(1.0, 1.0));
            pangocairo::functions::show_layout(cr, &layout);
        } else {
            let (lx, ly) = (x, top);
            let shown = layout.clone();
            let _ = render::with_shadow(cr, (0.0, 1.0), 3.0, Rgba::gray(0.0, 0.6), &move |cr: &cairo::Context| {
                cr.move_to(lx, ly);
                cr.set_source_rgba(1.0, 1.0, 1.0, 1.0);
                pangocairo::functions::show_layout(cr, &shown);
                Ok(())
            });
        }
        x += width;
    }
}

fn set(cr: &cairo::Context, c: Rgba) {
    cr.set_source_rgba(c.r, c.g, c.b, c.a);
}

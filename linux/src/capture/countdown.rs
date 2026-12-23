//! Mirrors Capio/Countdown.swift: a large number in a dark circle, and a line that runs round the area once while it
//! counts (red for a recording, the accent for a screenshot), so you see the time without looking at the number. The numbers themselves (choices, words, where a running
//! countdown is) are in `core::recording_choices::countdown`.
use super::canvas_drawing::{graphene, set, strips};
use super::{icons, style};
use crate::core::annotation::Rgba;
use crate::core::geometry::Rect;
use gtk::prelude::*;
use gtk::{cairo, pango};

pub const RED: Rgba = Rgba::hex(0xF0372F);
const DISC: Rgba = Rgba::new(10.0 / 255.0, 20.0 / 255.0, 28.0 / 255.0, 0.62);

/// A running countdown: the number, how far its second is, and how far all of it is (0 to 1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Count {
    pub number: u32,
    pub second: f64,
    pub all: f64,
    pub line: Rgba,
}

/// How large and how clear a number is: it comes in large, falls into place and fades at the end of its second.
fn look(second: f64, moves: bool) -> (f64, f64) {
    if !moves {
        return (1.0, 1.0);
    }
    let scale = 1.0 + 0.5 * (1.0 - second * 4.0).max(0.0).powi(3);
    (scale, if second > 0.82 { 1.0 - (second - 0.82) / 0.18 } else { (second * 8.0).min(1.0) })
}

pub fn draw(s: &gtk::Snapshot, area: &Rect, radius: f64, bounds: &Rect, now: Count, moves: bool) {
    let r = area.inset(-2.0, -2.0).intersection(&bounds.inset(2.5, 2.5));
    let corner = (radius + 2.0).min(r.w / 2.0).min(r.h / 2.0).max(0.0);
    for part in strips(&r, 6.0, 6.0 + corner, bounds).1 {
        draw_line(&s.append_cairo(&graphene(&part)), &r, corner, now);
    }
    // It is over: the line is all the way round, the recording starts.
    if now.number == 0 {
        return;
    }
    // The circle fits in a small area too.
    let size = (area.w.min(area.h) - 16.0).max(84.0).min(190.0);
    let place = Rect::new(area.mid_x() - size / 2.0, area.mid_y() - size / 2.0, size, size);
    let cr = s.append_cairo(&graphene(&place.inset(-size * 0.2, -size * 0.2)));
    cr.arc(area.mid_x(), area.mid_y(), size / 2.0, 0.0, std::f64::consts::TAU);
    set(&cr, DISC);
    let _ = cr.fill();
    let (scale, alpha) = look(now.second, moves);
    let digits = style::layout(&cr, &now.number.to_string(), &style::font(size * 0.59 * scale, pango::Weight::Bold));
    let (w, h) = style::size(&digits);
    cr.move_to(area.mid_x() - w / 2.0, area.mid_y() - h / 2.0);
    set(&cr, Rgba::gray(1.0, alpha));
    pangocairo::functions::show_layout(&cr, &digits);
}

fn draw_line(cr: &cairo::Context, r: &Rect, corner: f64, now: Count) {
    use std::f64::consts::{FRAC_PI_2, TAU};
    icons::rounded(cr, r.x, r.y, r.w, r.h, corner);
    cr.set_line_width(2.0);
    set(cr, Rgba::gray(1.0, 0.55));
    let _ = cr.stroke();
    let all = now.all.clamp(0.0, 1.0);
    if all <= 0.0 {
        return;
    }
    // Clockwise from the middle of the top.
    let (l, t, right, b) = (r.x + corner, r.y + corner, r.max_x() - corner, r.max_y() - corner);
    cr.move_to(r.mid_x(), r.y);
    for (i, (x, y)) in [(right, t), (right, b), (l, b), (l, t)].into_iter().enumerate() {
        let start = FRAC_PI_2 * (i as f64 - 1.0);
        cr.arc(x, y, corner, start, start + FRAC_PI_2);
    }
    cr.line_to(r.mid_x(), r.y);
    let length = 2.0 * (r.w + r.h) - 8.0 * corner + TAU * corner;
    cr.set_dash(&[length * all, length * 2.0], 0.0);
    cr.set_line_width(5.0);
    cr.set_line_cap(cairo::LineCap::Round);
    set(cr, now.line);
    let _ = cr.stroke();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_falls_into_place_and_fades() {
        assert_eq!(look(0.0, true), (1.5, 0.0));
        assert_eq!(look(0.5, true), (1.0, 1.0));
        assert!(look(0.95, true).1 < 0.3);
        assert_eq!(look(0.95, false), (1.0, 1.0));
    }
}

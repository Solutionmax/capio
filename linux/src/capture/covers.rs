//! Mirrors CapioCore/Covers.swift: the solid covers over private details. Never a blur: nothing of what was there is left
//! in the picture. Live and in the file they are drawn here, in a context with a top left origin.
use super::{render, style};
use crate::core::annotation::Rgba;
use crate::core::geometry::Rect;
use crate::core::private_details::{CoverChoice, PrivateDetail};
use gtk::{cairo, pango};

const FILL: u32 = 0xDEDEFC;
const EDGE: u32 = 0xC3C3F7;
const INK: u32 = 0x3A3BB4;
const DARK: u32 = 0x23272F;
pub const RADIUS: f64 = 8.0;

/// The box of the words with a little room, so no letter looks out. `unit` is one point in the context.
pub fn frame(words: &Rect, unit: f64) -> Rect {
    Rect::new(words.x - 3.0 * unit, words.y - 2.0 * unit, words.w + 6.0 * unit, words.h + 4.0 * unit)
}

/// `shut`: how far it is closed, from the left (0 to 1), for the movement.
pub fn draw(cr: &cairo::Context, d: &PrivateDetail, choice: CoverChoice, unit: f64, shut: f64) {
    let whole = frame(&d.frame, unit);
    let r = Rect::new(whole.x, whole.y, whole.w * shut.clamp(0.0, 1.0), whole.h);
    if r.w <= 0.0 {
        return;
    }
    let _ = cr.save();
    if let Err(e) = draw_one(cr, d, choice, unit, &r) {
        eprintln!("capio: drawing a cover failed: {e}");
    }
    let _ = cr.restore();
}

pub fn draw_all(cr: &cairo::Context, list: &[PrivateDetail], choice: CoverChoice, unit: f64) {
    list.iter().for_each(|d| draw(cr, d, choice, unit, 1.0));
}

fn set(cr: &cairo::Context, hex: u32) {
    let c = Rgba::hex(hex);
    cr.set_source_rgba(c.r, c.g, c.b, c.a);
}

fn draw_one(cr: &cairo::Context, d: &PrivateDetail, choice: CoverChoice, unit: f64, r: &Rect) -> Result<(), cairo::Error> {
    cr.new_path();
    render::rounded(cr, r, RADIUS * unit);
    set(cr, if choice == CoverChoice::Plain { DARK } else { FILL });
    cr.fill()?;
    if choice == CoverChoice::Plain {
        return Ok(());
    }
    render::rounded(cr, &Rect::new(r.x + unit / 2.0, r.y + unit / 2.0, r.w - unit, r.h - unit), RADIUS * unit);
    set(cr, EDGE);
    cr.set_line_width(unit);
    cr.stroke()?;
    let layout = style::layout(cr, d.kind.label(), &style::font((11.5 * unit).min(r.h * 0.7), pango::Weight::Bold));
    let (w, h) = style::size(&layout);
    if w + 6.0 * unit <= r.w {
        cr.move_to(r.mid_x() - w / 2.0, r.mid_y() - h / 2.0);
        set(cr, INK);
        pangocairo::functions::show_layout(cr, &layout);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::private_details::PrivateKind;

    #[test]
    fn a_cover_leaves_nothing_of_what_was_under_it() {
        for choice in CoverChoice::ALL {
            let mut s = cairo::ImageSurface::create(cairo::Format::ARgb32, 120, 40).expect("surface");
            {
                let cr = cairo::Context::new(&s).expect("context");
                cr.set_source_rgb(1.0, 0.0, 0.0);
                cr.paint().expect("paint");
                let d = PrivateDetail { kind: PrivateKind::Email, text: "a@b.co".into(), frame: Rect::new(20.0, 10.0, 80.0, 16.0) };
                draw_all(&cr, &[d], choice, 1.0);
            }
            let stride = s.stride() as usize;
            let data = s.data().expect("data");
            let is_red = |x: usize, y: usize| data[y * stride + x * 4 + 2] == 255 && data[y * stride + x * 4 + 1] == 0;
            assert!((10..26).all(|y| (20..100).all(|x| !is_red(x, y))), "{choice:?}");
            assert!(is_red(5, 5) && is_red(110, 35));
        }
    }
}

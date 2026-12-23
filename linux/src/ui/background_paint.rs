//! The drawing half of CapioCore/BackgroundLayout.swift: a screenshot on its background, and small pictures of only the
//! background. Not on the GTK thread for a whole screenshot.
use crate::capture::{export, render};
use crate::core::annotation::Rgba;
use crate::core::background_layout::{BackgroundChoice, BackgroundFill, BackgroundLayout};
use crate::core::geometry::{Rect, Size};
use crate::core::look::{from_hsb, to_hsb};
use gtk::cairo;
use image::RgbaImage;

type Drawn = Result<(), cairo::Error>;

/// Whether a picture has see through edges: one of its corners is not all there.
pub fn is_cut(image: &RgbaImage) -> bool {
    let (w, h) = image.dimensions();
    w > 0 && h > 0 && [(0, 0), (w - 1, 0), (0, h - 1), (w - 1, h - 1)].iter().any(|(x, y)| image.get_pixel(*x, *y)[3] < 250)
}

/// The picture on its background, with every pixel it had.
pub fn render(image: &RgbaImage, scale: f64, style: &BackgroundChoice) -> Result<RgbaImage, String> {
    let k = scale.max(0.1);
    let layout = BackgroundLayout::new(Size::new(f64::from(image.width()) / k, f64::from(image.height()) / k), None, style, is_cut(image));
    let space = (layout.picture.x * k).round();
    let (w, h) = (f64::from(image.width()) + 2.0 * space, f64::from(image.height()) + 2.0 * space);
    let at = Rect::new(space, space, image.width().into(), image.height().into());
    let mut surface = cairo::ImageSurface::create(cairo::Format::ARgb32, w as i32, h as i32).map_err(|e| e.to_string())?;
    let draw = || -> Drawn {
        let cr = cairo::Context::new(&surface)?;
        fill(&cr, stops(style.fill, Some(image)), &Rect::new(0.0, 0.0, w, h))?;
        for s in &layout.shadows {
            render::shadow_only(&cr, (0.0, s.down * k), s.blur * k, Rgba::new(0.03, 0.06, 0.1, s.alpha), &|cr: &cairo::Context| {
                render::rounded(cr, &at, layout.corner * k);
                cr.fill()
            })?;
        }
        if layout.corner > 0.0 {
            render::rounded(&cr, &at, layout.corner * k);
            cr.clip();
        }
        cr.set_source_surface(&export::to_surface(image)?, at.x, at.y)?;
        cr.source().set_filter(cairo::Filter::Nearest); // pixel for pixel
        cr.rectangle(at.x, at.y, at.w, at.h);
        cr.fill()
    };
    draw().map_err(|e| e.to_string())?;
    export::from_surface(&mut surface).ok_or_else(|| "the picture could not be read back".into())
}

/// Only what is behind it, small: it is all soft, the large view stretches it. `image`: for the one made of the picture.
pub fn swatch(kind: BackgroundFill, image: Option<&RgbaImage>, size: Size) -> Option<RgbaImage> {
    let (w, h) = (size.w.round().max(1.0), size.h.round().max(1.0));
    let mut surface = cairo::ImageSurface::create(cairo::Format::ARgb32, w as i32, h as i32).ok()?;
    fill(&cairo::Context::new(&surface).ok()?, stops(kind, image), &Rect::new(0.0, 0.0, w, h)).ok()?;
    export::from_surface(&mut surface)
}

fn stops(kind: BackgroundFill, image: Option<&RgbaImage>) -> [Rgba; 3] {
    match image {
        Some(i) if kind == BackgroundFill::Own => own(i),
        _ => kind.stops(),
    }
}

fn fill(cr: &cairo::Context, stops: [Rgba; 3], r: &Rect) -> Drawn {
    let add = |g: &cairo::Gradient, at: f64, c: Rgba| g.add_color_stop_rgba(at, c.r, c.g, c.b, c.a);
    let line = cairo::LinearGradient::new(r.x, r.y, r.max_x(), r.max_y());
    stops.iter().zip([0.0, 0.5, 1.0]).for_each(|(c, at)| add(&line, at, *c));
    cr.set_source(&line)?;
    cr.paint()?;
    // Light from the top left and depth at the bottom right: a straight gradient looks flat.
    let long = r.w.max(r.h);
    for (x, y, radius, c, alpha) in [(0.18, 0.08, 0.6, stops[0], 0.85), (1.0, 0.85, 0.55, stops[2], 0.55)] {
        let (x, y) = (r.x + r.w * x, r.y + r.h * y);
        let spot = cairo::RadialGradient::new(x, y, 0.0, x, y, long * radius);
        add(&spot, 0.0, c.with_alpha(alpha));
        add(&spot, 1.0, c.with_alpha(0.0));
        cr.set_source(&spot)?;
        cr.paint()?;
    }
    Ok(())
}

/// Three shades of the colour that says most in the picture. A blurred copy would do too, but on a page that is mostly white
/// it is grey with spots.
fn own(image: &RgbaImage) -> [Rgba; 3] {
    const SIDE: u32 = 48;
    const SLOTS: usize = 24;
    let small = image::imageops::thumbnail(image, SIDE, SIDE);
    let (mut weights, mut hues, mut all) = ([0.0; SLOTS], [0.0; SLOTS], 0.0);
    for p in small.pixels() {
        let on_white = |c: u8| (f64::from(c) * f64::from(p[3]) / 255.0 + 255.0 - f64::from(p[3])) / 255.0;
        let (h, s, b) = to_hsb(Rgba::new(on_white(p[0]), on_white(p[1]), on_white(p[2]), 1.0));
        // Dark and pale colours look like none.
        let weight = s * s * b;
        let slot = ((h * SLOTS as f64) as usize).min(SLOTS - 1);
        weights[slot] += weight;
        hues[slot] += weight * h;
        all += weight;
    }
    let best = (0..SLOTS).max_by(|a, b| weights[*a].total_cmp(&weights[*b])).unwrap_or(0);
    if all / f64::from(SIDE * SIDE) <= 0.004 || weights[best] <= 0.0 {
        return [Rgba::hex(0xEEF0F2), Rgba::hex(0xBFC6CD), Rgba::hex(0x7F8A95)]; // black, white and grey
    }
    let h = hues[best] / weights[best];
    [from_hsb(h, 0.12, 0.98), from_hsb(h, 0.38, 0.88), from_hsb(h, 0.66, 0.62)]
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba as Pixel;

    /// A picture where every pixel is another colour; `clear` pixels of its edge are see through.
    fn dots(w: u32, h: u32, clear: u32) -> RgbaImage {
        RgbaImage::from_fn(w, h, |x, y| {
            let is_in = x.min(y).min(w - 1 - x).min(h - 1 - y) >= clear;
            if is_in { Pixel([(x * 2) as u8, (y * 3) as u8, ((x + y) % 256) as u8, 255]) } else { Pixel([0; 4]) }
        })
    }

    #[test]
    fn the_picture_keeps_every_pixel() {
        let (square, cut) = (dots(120, 80, 0), dots(120, 80, 12));
        assert!(!is_cut(&square) && is_cut(&cut), "see through edges are seen");
        for image in [&square, &cut] {
            for kind in BackgroundFill::ALL {
                let out = render(image, 2.0, &BackgroundChoice { fill: kind, ..BackgroundChoice::default() }).unwrap();
                let at = (out.width() - image.width()) / 2;
                assert!(at > 0 && out.height() - image.height() == at * 2, "{kind:?}: the same edge on every side");
                // Away from the corners every pixel is what it was.
                for (x, y) in (20..100).flat_map(|x| (20..60).map(move |y| (x, y))) {
                    assert_eq!(out.get_pixel(x + at, y + at), image.get_pixel(x, y), "{kind:?} at {x}, {y}");
                }
                assert!(out.pixels().all(|p| p[3] == 255), "{kind:?} has no holes");
            }
        }
    }

    /// The bike on a white page, not the grey of all of it together.
    #[test]
    fn its_own_colour_is_the_one_that_says_most() {
        let page = |part: [u8; 4]| RgbaImage::from_fn(200, 160, |x, y| Pixel(if (60..110).contains(&x) && (70..100).contains(&y) { part } else { [255; 4] }));
        let middle = |image: &RgbaImage| *swatch(BackgroundFill::Own, Some(image), Size::new(40.0, 30.0)).unwrap().get_pixel(20, 15);
        let orange = middle(&page([227, 87, 46, 255]));
        assert!(i32::from(orange[0]) > i32::from(orange[2]) + 50, "{orange:?}");
        let grey = middle(&page([51, 51, 51, 255]));
        assert!((i32::from(grey[0]) - i32::from(grey[2])).abs() < 38, "{grey:?}");
    }
}

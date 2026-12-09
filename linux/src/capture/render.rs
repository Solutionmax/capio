//! Mirrors `AnnotationRenderer` in CapioCore/Annotation.swift: draws annotations into a cairo context whose user
//! space is view points with a top left origin. The live overlay, Edit Image and the saved picture all go through
//! here, so what you see is what you get. Cairo has no shadows; `with_shadow` blurs the shape's alpha instead.
use super::{export, style};
use crate::core::annotation::{self, Annotation, Palette, Rgba, Tool};
use crate::core::geometry::Point;
use gtk::{cairo, pango};

type Draw<'a> = &'a dyn Fn(&cairo::Context) -> Result<(), cairo::Error>;

pub fn draw_all(cr: &cairo::Context, list: &[Annotation]) {
    for a in list {
        draw(cr, a);
    }
}

pub fn draw(cr: &cairo::Context, a: &Annotation) {
    let _ = cr.save();
    if let Err(e) = draw_one(cr, a) {
        eprintln!("capio: drawing a {:?} failed: {e}", a.tool);
    }
    let _ = cr.restore();
}

fn draw_one(cr: &cairo::Context, a: &Annotation) -> Result<(), cairo::Error> {
    match a.tool {
        Tool::Highlight => {
            let Some(r) = a.rect() else { return Ok(()) };
            cr.set_operator(cairo::Operator::Multiply);
            set(cr, a.color.with_alpha(0.45));
            cr.rectangle(r.x, r.y, r.w, r.h);
            cr.fill()
        }
        Tool::Obfuscate => draw_patch(cr, a),
        Tool::Rectangle => {
            let Some(r) = a.rect() else { return Ok(()) };
            let color = a.color;
            mark_shadow(cr, &move |cr: &cairo::Context| {
                super::icons::rounded(cr, r.x, r.y, r.w, r.h, 4.0);
                set(cr, color);
                cr.set_line_width(annotation::LINE_WIDTH);
                cr.stroke()
            })
        }
        Tool::Arrow => {
            let (Some(p), Some(q)) = (a.points.first(), a.points.last()) else { return Ok(()) };
            let outline = annotation::arrow_outline(*p, *q);
            let color = a.color;
            mark_shadow(cr, &move |cr: &cairo::Context| {
                polygon(cr, &outline);
                set(cr, color);
                cr.fill_preserve()?;
                set(cr, Rgba::gray(1.0, 1.0));
                cr.set_line_width(1.5);
                cr.set_line_join(cairo::LineJoin::Round);
                cr.stroke()
            })
        }
        Tool::Pen => {
            if a.points.is_empty() {
                return Ok(());
            }
            let (points, color) = (a.points.clone(), a.color);
            mark_shadow(cr, &move |cr: &cairo::Context| {
                cr.move_to(points[0].x, points[0].y);
                points.iter().skip(1).for_each(|p| cr.line_to(p.x, p.y));
                set(cr, color);
                cr.set_line_width(annotation::LINE_WIDTH);
                cr.set_line_cap(cairo::LineCap::Round);
                cr.set_line_join(cairo::LineJoin::Round);
                cr.stroke()
            })
        }
        Tool::Number => match a.points.first() {
            Some(c) => draw_number(cr, a.number, *c, a.color),
            None => Ok(()),
        },
        Tool::Text => match a.points.first() {
            Some(anchor) => draw_text(cr, &a.text, *anchor, a.color),
            None => Ok(()),
        },
    }
}

/// The soft shadow under every mark: 1.5 up, blur 4, black at 35 percent (CGContext.setShadow, whose offset runs
/// upwards in a flipped view).
fn mark_shadow(cr: &cairo::Context, shape: Draw) -> Result<(), cairo::Error> {
    with_shadow(cr, (0.0, -1.5), 4.0, Rgba::gray(0.0, 0.35), shape)
}

fn set(cr: &cairo::Context, c: Rgba) {
    cr.set_source_rgba(c.r, c.g, c.b, c.a);
}

fn polygon(cr: &cairo::Context, outline: &[Point]) {
    for (i, p) in outline.iter().enumerate() {
        if i == 0 { cr.move_to(p.x, p.y) } else { cr.line_to(p.x, p.y) }
    }
    cr.close_path();
}

/// Draws `shape` with a blurred copy of its alpha under it, moved by `offset` and tinted `color`. Offset and blur
/// are in user units, so the shadow scales with the picture. `blur` works like a CSS blur radius (sigma = blur / 2).
pub fn with_shadow(cr: &cairo::Context, offset: (f64, f64), blur: f64, color: Rgba, shape: Draw) -> Result<(), cairo::Error> {
    shadow_only(cr, offset, blur, color, shape)?;
    shape(cr)
}

/// Only the shadow of `shape`, for shapes drawn separately.
pub fn shadow_only(cr: &cairo::Context, offset: (f64, f64), blur: f64, color: Rgba, shape: Draw) -> Result<(), cairo::Error> {
    let m = cr.matrix();
    let scale = (m.xx() * m.yy() - m.xy() * m.yx()).abs().sqrt().max(1e-6);
    let recording = cairo::RecordingSurface::create(cairo::Content::Alpha, None)?;
    {
        let rc = cairo::Context::new(&recording)?;
        rc.set_matrix(m);
        shape(&rc)?;
    }
    let (x, y, w, h) = recording.ink_extents();
    if w <= 0.0 || h <= 0.0 {
        return Ok(());
    }
    let sigma = blur / 2.0 * scale;
    let pad = (sigma * 3.0).ceil() + 2.0;
    let (ox, oy) = (x.floor() - pad, y.floor() - pad);
    let sw = ((x + w).ceil() + pad - ox) as i32;
    let sh = ((y + h).ceil() + pad - oy) as i32;
    // A runaway shape (a huge export) keeps its marks but skips the shadow.
    if i64::from(sw) * i64::from(sh) > 60_000_000 {
        return Ok(());
    }
    let mut mask = cairo::ImageSurface::create(cairo::Format::A8, sw, sh)?;
    {
        let mc = cairo::Context::new(&mask)?;
        mc.set_source_surface(&recording, -ox, -oy)?;
        mc.paint()?;
    }
    mask.flush();
    let stride = mask.stride() as usize;
    if let Ok(mut data) = mask.data() {
        export::blur_alpha(&mut data, sw as usize, sh as usize, stride, sigma);
    }
    cr.save()?;
    cr.identity_matrix();
    set(cr, color);
    cr.mask_surface(&mask, ox + offset.0 * scale, oy + offset.1 * scale)?;
    cr.restore()
}

fn draw_patch(cr: &cairo::Context, a: &Annotation) -> Result<(), cairo::Error> {
    let Some(r) = a.rect() else { return Ok(()) };
    let Some(img) = a.image.as_ref().filter(|i| i.width() > 0 && i.height() > 0) else {
        set(cr, Rgba::gray(0.55, 1.0));
        cr.rectangle(r.x, r.y, r.w, r.h);
        return cr.fill();
    };
    let surface = export::to_surface(img)?;
    cr.translate(r.x, r.y);
    cr.scale(r.w / f64::from(img.width()), r.h / f64::from(img.height()));
    cr.set_source_surface(&surface, 0.0, 0.0)?;
    cr.source().set_filter(cairo::Filter::Nearest);
    cr.rectangle(0.0, 0.0, f64::from(img.width()), f64::from(img.height()));
    cr.fill()
}

fn draw_number(cr: &cairo::Context, n: u32, c: Point, color: Rgba) -> Result<(), cairo::Error> {
    let r = annotation::NUMBER_RADIUS;
    mark_shadow(cr, &move |cr: &cairo::Context| {
        cr.new_path();
        cr.arc(c.x, c.y, r, 0.0, std::f64::consts::TAU);
        set(cr, color);
        cr.fill()
    })?;
    cr.new_path();
    cr.arc(c.x, c.y, r - 1.0, 0.0, std::f64::consts::TAU);
    set(cr, Rgba::gray(1.0, 1.0));
    cr.set_line_width(2.0);
    cr.stroke()?;
    let layout = style::layout(cr, &n.to_string(), &style::font(13.0, pango::Weight::Bold));
    let (ink, logical) = layout.extents();
    let unit = f64::from(pango::SCALE);
    let x = c.x - f64::from(logical.width()) / unit / 2.0;
    let y = c.y - (f64::from(ink.y()) + f64::from(ink.height()) / 2.0) / unit;
    cr.move_to(x, y);
    set(cr, Rgba::gray(1.0, 1.0));
    pangocairo::functions::show_layout(cr, &layout);
    Ok(())
}

fn draw_text(cr: &cairo::Context, text: &str, anchor: Point, color: Rgba) -> Result<(), cairo::Error> {
    let layout = style::layout(cr, text, &style::font(annotation::TEXT_SIZE, pango::Weight::Bold));
    cr.set_line_join(cairo::LineJoin::Round);
    cr.set_line_width(5.0);
    // A light halo under dark text and a dark one under light text, so it reads on any picture.
    set(cr, if color.luminance() < 0.5 { Rgba::gray(1.0, 1.0) } else { Palette::OUTLINE });
    cr.move_to(anchor.x, anchor.y);
    pangocairo::functions::layout_path(cr, &layout);
    cr.stroke()?;
    set(cr, color);
    cr.move_to(anchor.x, anchor.y);
    pangocairo::functions::show_layout(cr, &layout);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pixel(img: &image::RgbaImage, x: u32, y: u32) -> [u8; 4] {
        img.get_pixel(x, y).0
    }

    #[test]
    fn marks_draw_like_the_mac() {
        let white = image::RgbaImage::from_pixel(200, 100, image::Rgba([255, 255, 255, 255]));
        let mut surface = export::to_surface(&white).expect("surface");
        {
            let cr = cairo::Context::new(&surface).expect("context");
            draw_all(&cr, &[
                Annotation::new(Tool::Rectangle, Palette::RED, vec![Point::new(10.0, 10.0), Point::new(60.0, 40.0)]),
                Annotation::new(Tool::Highlight, Palette::YELLOW, vec![Point::new(120.0, 60.0), Point::new(190.0, 90.0)]),
                Annotation::number(Palette::INDIGO, Point::new(150.0, 25.0), 1),
            ]);
        }
        surface.flush();
        let img = export::from_surface(&mut surface).expect("image");
        let edge = pixel(&img, 10, 25);
        assert!(edge[0] > 200 && edge[1] < 90, "rectangle edge is red at the top left origin (got {edge:?})");
        assert_eq!(pixel(&img, 35, 25), [255, 255, 255, 255], "rectangle is not filled");
        let hl = pixel(&img, 150, 75);
        assert!(hl[0] > 230 && hl[2] < 200, "highlight tints yellow (got {hl:?})");
        let ring = pixel(&img, 150, 13);
        assert!(ring[0] > 200 && ring[1] > 200, "number has a white ring (got {ring:?})");
        let dot = pixel(&img, 142, 25);
        assert!(dot[2] > 200 && dot[0] < 140, "number disc is indigo (got {dot:?})");
        let digit = (-5..=5).any(|dx: i32| {
            (-5..=5).any(|dy: i32| {
                let q = pixel(&img, (150 + dx) as u32, (25 + dy) as u32);
                q[0] > 230 && q[1] > 230 && q[2] > 230
            })
        });
        assert!(digit, "number shows a white digit inside the disc");
    }

    #[test]
    fn a_shadow_falls_around_the_mark() {
        let clear = image::RgbaImage::new(60, 60);
        let mut surface = export::to_surface(&clear).expect("surface");
        {
            let cr = cairo::Context::new(&surface).expect("context");
            draw(&cr, &Annotation::new(Tool::Rectangle, Palette::INDIGO, vec![Point::new(15.0, 15.0), Point::new(45.0, 45.0)]));
        }
        surface.flush();
        let img = export::from_surface(&mut surface).expect("image");
        assert!(img.get_pixel(30, 10).0[3] > 0, "shadow reaches outside the stroke");
        assert_eq!(img.get_pixel(30, 30).0[3], 0, "the middle stays clear");
    }
}

//! Mirrors `AnnotationRenderer` in CapioCore/Annotation.swift: draws annotations into a cairo context whose user
//! space is view points with a top left origin. The live overlay, Edit Image and the saved picture all go through
//! here, so what you see is what you get. Cairo has no shadows; `with_shadow` blurs the shape's alpha instead.
use super::{export, style};
use crate::core::annotation::{self, Annotation, Palette, Rgba, Tool};
use crate::core::geometry::{Point, Rect};
use gtk::{cairo, pango};

type Draw<'a> = &'a dyn Fn(&cairo::Context) -> Result<(), cairo::Error>;

/// Marks with the covers in between: a blur patch is made from the picture itself, so it lies under them, or it would show what
/// they hide. Everything else goes over them.
pub fn draw_over(cr: &cairo::Context, list: &[Annotation], covers: impl FnOnce(&cairo::Context)) {
    list.iter().filter(|a| a.tool == Tool::Obfuscate).for_each(|a| draw(cr, a));
    covers(cr);
    list.iter().filter(|a| a.tool != Tool::Obfuscate).for_each(|a| draw(cr, a));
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
            rounded(cr, &r, 3.0);
            cr.fill()
        }
        Tool::Obfuscate => draw_patch(cr, a),
        Tool::Rectangle => {
            let Some(r) = a.rect() else { return Ok(()) };
            line(cr, a.color, &|cr| rounded(cr, &r, 7.0))
        }
        Tool::Arrow => {
            let (Some(p), Some(q)) = (a.points.first(), a.points.last()) else { return Ok(()) };
            let head = annotation::arrow_head(*p, *q);
            line(cr, a.color, &|cr| {
                cr.move_to(p.x, p.y);
                cr.line_to(q.x, q.y);
                cr.move_to(head[0].x, head[0].y);
                head[1..].iter().for_each(|h| cr.line_to(h.x, h.y));
            })
        }
        Tool::Pen => line(cr, a.color, &|cr| pen_path(cr, &a.points)),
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

/// What goes around a mark so it reads on any picture: white, or dark under a pale colour.
fn around(color: Rgba) -> Rgba {
    if color.is_pale() { Palette::OUTLINE } else { Rgba::gray(1.0, 1.0) }
}

/// A line in its colour with an edge around it.
fn line(cr: &cairo::Context, color: Rgba, path: &dyn Fn(&cairo::Context)) -> Result<(), cairo::Error> {
    cr.set_line_cap(cairo::LineCap::Round);
    cr.set_line_join(cairo::LineJoin::Round);
    for (width, c) in [(annotation::EDGE_WIDTH, around(color).with_alpha(0.94)), (annotation::LINE_WIDTH, color)] {
        cr.new_path();
        path(cr);
        cr.set_line_width(width);
        set(cr, c);
        cr.stroke()?;
    }
    Ok(())
}

/// A rounded rectangle whose corners never ask for more than there is.
pub fn rounded(cr: &cairo::Context, r: &Rect, radius: f64) {
    super::icons::rounded(cr, r.x, r.y, r.w, r.h, radius.min(r.w / 2.0).min(r.h / 2.0));
}

/// The stroke of the pen, with the corners between the points of the mouse taken off.
fn pen_path(cr: &cairo::Context, points: &[Point]) {
    let (Some(first), Some(last)) = (points.first(), points.last()) else { return };
    cr.move_to(first.x, first.y);
    let mut from = *first;
    for w in points.windows(2) {
        let (c, to) = (w[0], Point::new((w[0].x + w[1].x) / 2.0, (w[0].y + w[1].y) / 2.0));
        // Cairo only has cubic curves: the control points of the same quadratic one.
        let part = |a: Point| Point::new(a.x + (c.x - a.x) * 2.0 / 3.0, a.y + (c.y - a.y) * 2.0 / 3.0);
        let (c1, c2) = (part(from), part(to));
        cr.curve_to(c1.x, c1.y, c2.x, c2.y, to.x, to.y);
        from = to;
    }
    cr.line_to(last.x, last.y);
}

fn set(cr: &cairo::Context, c: Rgba) {
    cr.set_source_rgba(c.r, c.g, c.b, c.a);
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
        rounded(cr, &r, 4.0);
        return cr.fill();
    };
    rounded(cr, &r, 4.0);
    cr.clip();
    let surface = export::to_surface(img)?;
    cr.translate(r.x, r.y);
    cr.scale(r.w / f64::from(img.width()), r.h / f64::from(img.height()));
    cr.set_source_surface(&surface, 0.0, 0.0)?;
    cr.source().set_filter(cairo::Filter::Nearest);
    cr.rectangle(0.0, 0.0, f64::from(img.width()), f64::from(img.height()));
    cr.fill()
}

fn draw_number(cr: &cairo::Context, n: u32, c: Point, color: Rgba) -> Result<(), cairo::Error> {
    cr.new_path();
    cr.arc(c.x, c.y, annotation::NUMBER_RADIUS, 0.0, std::f64::consts::TAU);
    set(cr, color);
    cr.fill_preserve()?;
    set(cr, Rgba::gray(1.0, 1.0));
    cr.set_line_width(2.5);
    cr.stroke()?;
    let layout = style::layout(cr, &n.to_string(), &style::font(if n < 100 { 15.0 } else { 12.0 }, pango::Weight::Bold));
    let (ink, logical) = layout.extents();
    let unit = f64::from(pango::SCALE);
    let x = c.x - f64::from(logical.width()) / unit / 2.0;
    let y = c.y - (f64::from(ink.y()) + f64::from(ink.height()) / 2.0) / unit;
    cr.move_to(x, y);
    set(cr, around(color));
    pangocairo::functions::show_layout(cr, &layout);
    Ok(())
}

/// The tag of a text mark whose words start at `anchor` (top left of the words), for words of `size`.
pub fn tag_rect(anchor: Point, size: (f64, f64)) -> Rect {
    let (pad, high) = (annotation::TAG_PADDING, annotation::TAG_HEIGHT);
    Rect::new(anchor.x - pad, anchor.y + size.1 / 2.0 - high / 2.0, size.0 + 2.0 * pad, high)
}

fn draw_text(cr: &cairo::Context, text: &str, anchor: Point, color: Rgba) -> Result<(), cairo::Error> {
    let layout = style::layout(cr, text, &style::font(annotation::TEXT_SIZE, pango::Weight::Bold));
    let tag = tag_rect(anchor, style::size(&layout));
    let paper = around(color);
    with_shadow(cr, (0.0, 2.0), 8.0, Rgba::hex(0x08161E).with_alpha(0.26), &move |cr: &cairo::Context| {
        cr.new_path();
        rounded(cr, &tag, annotation::TAG_RADIUS);
        set(cr, paper);
        cr.fill()
    })?;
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
            draw_over(&cr, &[
                Annotation::new(Tool::Rectangle, Palette::RED, vec![Point::new(10.0, 10.0), Point::new(60.0, 40.0)]),
                Annotation::new(Tool::Highlight, Palette::YELLOW, vec![Point::new(120.0, 60.0), Point::new(190.0, 90.0)]),
                Annotation::number(Palette::INDIGO, Point::new(150.0, 25.0), 1),
            ], |_| {});
        }
        surface.flush();
        let img = export::from_surface(&mut surface).expect("image");
        let edge = pixel(&img, 10, 25);
        assert!(edge[0] > 200 && edge[1] < 90, "rectangle edge is red at the top left origin (got {edge:?})");
        assert_eq!(pixel(&img, 35, 25), [255, 255, 255, 255], "rectangle is not filled");
        let hl = pixel(&img, 150, 75);
        assert!(hl[0] > 230 && hl[2] < 200, "highlight tints yellow (got {hl:?})");
        let ring = pixel(&img, 150, 10);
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
    fn a_line_has_an_edge_and_words_have_a_tag() {
        let grey = image::RgbaImage::from_pixel(160, 90, image::Rgba([90, 90, 90, 255]));
        let mut surface = export::to_surface(&grey).expect("surface");
        {
            let cr = cairo::Context::new(&surface).expect("context");
            draw(&cr, &Annotation::new(Tool::Arrow, Palette::INDIGO, vec![Point::new(20.0, 20.0), Point::new(120.0, 20.0)]));
            draw(&cr, &Annotation::text(Palette::YELLOW, Point::new(30.0, 50.0), "Hi"));
        }
        surface.flush();
        let img = export::from_surface(&mut surface).expect("image");
        assert_eq!(pixel(&img, 60, 20)[..3], [0x5B, 0x5C, 0xF0], "the shaft in its colour");
        assert!(pixel(&img, 60, 16)[0] > 230, "white around it (got {:?})", pixel(&img, 60, 16));
        assert_eq!(pixel(&img, 60, 30)[..3], [90, 90, 90], "and nothing more");
        assert!(pixel(&img, 24, 62)[0] < 40, "a pale colour gets a dark tag (got {:?})", pixel(&img, 24, 62));
    }
}

//! The drawing half of CapioCore/StepText.swift and StepPage.swift: the page of a guide in a cairo context, the same for
//! the screen, the picture and the PDF, in points of a page of 860 wide. Where everything is comes from `core::step_page`.
use crate::capture::{covers, export, render, style};
use crate::core::annotation::{Annotation, Rgba, Tool};
use crate::core::geometry::{Rect, Size};
use crate::core::private_details::{CoverChoice, PrivateDetail};
use crate::core::step_page::{self, Measure, SHEET_HEIGHT, StepBlock, StepItem, StepText};
use gtk::{cairo, pango};
use image::RgbaImage;

type Drawn = Result<(), cairo::Error>;

const HINT: Rgba = Rgba::hex(0xB3BAC1);
/// How far the shadow of a picture reaches: to the sides, up and down.
pub const SHADOW_ROOM: (f64, f64, f64) = (42.0, 34.0, 52.0);

// ---- Words ----

/// The words of a kind as they fit in `width`. A Return starts a new line.
fn words(cr: &cairo::Context, kind: StepText, text: &str, width: f64) -> pango::Layout {
    let layout = style::layout(cr, text, &font(kind));
    layout.set_width((width * f64::from(pango::SCALE)) as i32);
    layout.set_wrap(pango::WrapMode::WordChar);
    if kind.tracking() != 0.0 {
        let attrs = pango::AttrList::new();
        attrs.insert(pango::AttrInt::new_letter_spacing((kind.tracking() * f64::from(pango::SCALE)) as i32));
        layout.set_attributes(Some(&attrs));
    }
    layout
}

pub fn font(kind: StepText) -> pango::FontDescription {
    let weight = match kind {
        StepText::Head => pango::Weight::Bold,
        StepText::Title => pango::Weight::Semibold,
        StepText::Note => pango::Weight::Normal,
    };
    style::font(kind.size(), weight)
}

/// Above and below the line the letters stand on, and where that line is in one of `line_height`.
pub fn baseline(context: &pango::Context, kind: StepText) -> (f64, f64, f64) {
    let m = context.metrics(Some(&font(kind)), None);
    let (up, down) = (f64::from(m.ascent()) / f64::from(pango::SCALE), f64::from(m.descent()) / f64::from(pango::SCALE));
    (up, down, ((kind.line_height() - up - down) / 2.0 + up).round())
}

/// How high `text` is in `width`.
pub fn measure(kind: StepText, text: &str, width: f64) -> f64 {
    thread_local! {
        static RULER: Option<cairo::Context> = cairo::ImageSurface::create(cairo::Format::A8, 1, 1).and_then(|s| cairo::Context::new(&s)).ok();
    }
    let lines = RULER.with(|cr| cr.as_ref().map_or(1, |cr| words(cr, kind, text, width).line_count()));
    f64::from(lines.max(1)) * kind.line_height()
}

/// `measure` as `core::step_page` wants it.
pub const RULE: Measure = &measure;

pub fn draw_words(cr: &cairo::Context, kind: StepText, text: &str, r: &Rect, color: Option<Rgba>) {
    let layout = words(cr, kind, text, r.w);
    let line = baseline(&layout.context(), kind).2;
    set(cr, color.unwrap_or(kind.color()));
    for (i, l) in (0..layout.line_count()).filter_map(|i| layout.line_readonly(i)).enumerate() {
        cr.move_to(r.x, r.y + i as f64 * kind.line_height() + line);
        pangocairo::functions::show_layout_line(cr, &l);
    }
    cr.new_path();
}

pub fn draw_hint(cr: &cairo::Context, kind: StepText, text: &str, r: &Rect) {
    draw_words(cr, kind, text, r, Some(HINT));
}

fn set(cr: &cairo::Context, c: Rgba) {
    cr.set_source_rgba(c.r, c.g, c.b, c.a);
}

// ---- A step ----

/// All of a step, from the top of its block.
pub fn draw_step(cr: &cairo::Context, s: &StepItem, b: &StepBlock, picture: Option<&cairo::ImageSurface>, accent: Rgba) -> Drawn {
    draw_texts(cr, s, b, accent, None);
    draw_picture(cr, b, picture)?;
    draw_arrow(cr, s, b, accent)
}

/// The number, the title and the note. `skips`: the text that is being typed on the screen, which is drawn there.
pub fn draw_texts(cr: &cairo::Context, s: &StepItem, b: &StepBlock, accent: Rgba, skips: Option<StepText>) {
    render::draw(cr, &Annotation::number(accent, b.badge, s.number));
    if skips != Some(StepText::Title) {
        draw_words(cr, StepText::Title, &s.title, &b.title, None);
    }
    if let Some(note) = b.note.filter(|_| skips != Some(StepText::Note)) {
        draw_words(cr, StepText::Note, &s.note, &note, None);
    }
}

pub fn draw_arrow(cr: &cairo::Context, s: &StepItem, b: &StepBlock, accent: Rgba) -> Drawn {
    cr.save()?;
    outline(cr, b);
    cr.clip();
    render::draw(cr, &Annotation::new(Tool::Arrow, accent, vec![b.arrow.tail, b.arrow.tip]));
    render::draw(cr, &Annotation::number(accent, b.arrow.badge, s.number));
    cr.restore()
}

/// The edge of the picture.
pub fn outline(cr: &cairo::Context, b: &StepBlock) {
    cr.new_path();
    render::rounded(cr, &b.picture, b.radius());
}

/// With a soft shadow under it and a thin line round it, so a white window does not run into the page.
pub fn draw_picture(cr: &cairo::Context, b: &StepBlock, picture: Option<&cairo::ImageSurface>) -> Drawn {
    let ink = Rgba::new(0.05, 0.09, 0.14, 1.0);
    for (down, blur, alpha) in [(9.0, 26.0, 0.13), (1.0, 3.0, 0.10)] {
        render::shadow_only(cr, (0.0, down), blur, ink.with_alpha(alpha), &|cr: &cairo::Context| {
            outline(cr, b);
            cr.fill()
        })?;
    }
    cr.save()?;
    outline(cr, b);
    set(cr, Rgba::hex(if picture.is_some() { 0xFFFFFF } else { 0xF0F2F4 }));
    cr.fill_preserve()?;
    if let Some(p) = picture {
        cr.clip();
        cr.translate(b.picture.x, b.picture.y);
        cr.scale(b.picture.w / f64::from(p.width()), b.picture.h / f64::from(p.height()));
        cr.set_source_surface(p, 0.0, 0.0)?;
        cr.source().set_filter(cairo::Filter::Good);
        // The edge fades to nothing otherwise, and white shines through it. In a PDF it would undo the JPEG.
        if cr.target().type_() != cairo::SurfaceType::Pdf {
            cr.source().set_extend(cairo::Extend::Pad);
        }
        cr.paint()?;
    }
    cr.restore()?;
    outline(cr, b);
    set(cr, StepText::Head.color().with_alpha(0.16));
    cr.set_line_width(1.0);
    cr.stroke()
}

/// "1 / 2" at the bottom of a sheet.
pub fn draw_sheet_number(cr: &cairo::Context, n: usize, of: usize) {
    let layout = style::layout(cr, &format!("{n} / {of}"), &style::font(13.0, pango::Weight::Normal));
    let (w, h) = style::size(&layout);
    set(cr, Rgba::hex(0x7A838C));
    cr.move_to(step_page::LEFT + step_page::COLUMN - w, SHEET_HEIGHT - 32.0 - h * 0.8);
    pangocairo::functions::show_layout(cr, &layout);
    cr.new_path();
}

// ---- The picture of a step ----

/// What of a window is on the page, with the covers in its pixels, on white and no wider than `pixels`. `size`: all of the
/// picture in points; `part` and `covers` are in those.
pub fn shot(image: &RgbaImage, size: Size, part: &Rect, hidden: &[PrivateDetail], choice: CoverChoice, pixels: f64) -> Result<cairo::ImageSurface, cairo::Error> {
    let own = f64::from(image.width()) / size.w.max(1.0);
    let k = own.min(pixels / part.w.max(1.0));
    let (w, h) = ((part.w * k).round().max(1.0), (part.h * k).round().max(1.0));
    // Cut out first: the rest of a large window is not worth turning into a surface.
    let around = Rect::new((part.x * own - 2.0).floor(), (part.y * own - 2.0).floor(), (part.w * own + 4.0).ceil(), (part.h * own + 4.0).ceil());
    let around = around.intersection(&Rect::new(0.0, 0.0, image.width().into(), image.height().into()));
    let cut = export::to_surface(&export::crop(image, &around).ok_or(cairo::Error::InvalidSize)?)?;
    let surface = cairo::ImageSurface::create(cairo::Format::Rgb24, w as i32, h as i32)?;
    let cr = cairo::Context::new(&surface)?;
    set(&cr, Rgba::gray(1.0, 1.0));
    cr.paint()?;
    cr.scale(w / part.w, h / part.h);
    cr.translate(-part.x, -part.y);
    cr.save()?;
    cr.scale(1.0 / own, 1.0 / own);
    cr.set_source_surface(&cut, around.x, around.y)?;
    cr.source().set_filter(if k == own { cairo::Filter::Nearest } else { cairo::Filter::Best });
    cr.source().set_extend(cairo::Extend::Pad);
    cr.paint()?;
    cr.restore()?;
    covers::draw_all(&cr, hidden, choice, 1.0);
    drop(cr);
    Ok(surface)
}

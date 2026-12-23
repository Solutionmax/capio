//! Mirrors CapioCore/StepFile.swift: the page of a guide as one long picture, and as sheets of A4. Not on the GTK thread;
//! the picture of a step is read from its file when it is its turn, so a long guide never has all of them in memory.
use super::page::{self, RULE};
use crate::capture::{export, style};
use crate::core::annotation::Rgba;
use crate::core::geometry::Rect;
use crate::core::private_details::{CoverChoice, PrivateDetail};
use crate::core::step_guide::StepShot;
use crate::core::step_page::{self, COLUMN, GAP, PAPER, StepItem, TOP, WIDTH};
use crate::core::stitcher::MAX_HEIGHT;
use gtk::cairo;
use image::RgbaImage;
use std::sync::Arc;

const JPEG_QUALITY: u8 = 88;

/// A guide on its way to a file: all that is needed, apart from the screen.
#[derive(Clone, Debug)]
pub struct StepExport {
    pub head: String,
    pub items: Vec<StepItem>,
    /// The picture of every step, the part of it that is shown, and what is covered in it.
    pub shots: Vec<(Arc<StepShot>, Rect, Vec<PrivateDetail>)>,
    pub accent: Rgba,
    pub choice: CoverChoice,
    /// The font of Ubuntu, which only the GTK thread knows.
    pub family: String,
}

fn say(e: impl std::fmt::Display) -> String {
    e.to_string()
}

/// The page is too long for one picture.
pub fn is_too_long(head: &str, items: &[StepItem]) -> bool {
    step_page::scale(step_page::height(head, items, RULE), MAX_HEIGHT).is_none()
}

impl StepExport {
    /// A step without its picture is no guide: then there is no file.
    fn picture(&self, i: usize) -> Result<cairo::ImageSurface, String> {
        let (shot, part, hidden) = self.shots.get(i).ok_or("a step has no picture")?;
        let image = image::open(&shot.file).map_err(say)?.to_rgba8();
        page::shot(&image, shot.size, part, hidden, self.choice, COLUMN * 2.0).map_err(say)
    }

    /// One long picture, and its pixels for a point.
    pub fn image(&self) -> Result<(RgbaImage, f64), String> {
        style::set_family(&self.family);
        let height = step_page::height(&self.head, &self.items, RULE);
        let k = step_page::scale(height, MAX_HEIGHT).filter(|_| !self.items.is_empty()).ok_or("it does not fit in one picture")?;
        let mut surface = cairo::ImageSurface::create(cairo::Format::ARgb32, (WIDTH * k) as i32, (height * k).round() as i32).map_err(say)?;
        {
            let cr = cairo::Context::new(&surface).map_err(say)?;
            cr.set_source_rgb(1.0, 1.0, 1.0);
            cr.paint().map_err(say)?;
            cr.scale(k, k);
            let mut y = self.draw_head(&cr);
            for (i, s) in self.items.iter().enumerate() {
                let b = step_page::block(s, 1.0, RULE);
                let picture = self.picture(i)?;
                cr.save().map_err(say)?;
                cr.translate(0.0, y);
                page::draw_step(&cr, s, &b, Some(&picture), self.accent).map_err(say)?;
                cr.restore().map_err(say)?;
                y += b.height + GAP;
            }
        }
        let image = export::from_surface(&mut surface).ok_or("the picture could not be read back")?;
        Ok((image, k))
    }

    /// Where the first step starts.
    fn draw_head(&self, cr: &cairo::Context) -> f64 {
        if !self.head.is_empty() {
            page::draw_words(cr, step_page::StepText::Head, &self.head, &step_page::head_rect(&self.head, RULE), None);
        }
        step_page::start(&self.head, RULE)
    }

    /// Words stay words; the pictures go in as JPEG, or a guide of twenty steps is too large for a mail.
    pub fn pdf(&self) -> Result<Vec<u8>, String> {
        style::set_family(&self.family);
        let all = step_page::sheets(&self.head, &self.items, RULE);
        if all.is_empty() {
            return Err("there are no steps".into());
        }
        let surface = cairo::PdfSurface::for_stream(PAPER.w, PAPER.h, Vec::new()).map_err(say)?;
        // The oldest that can hold a title: every reader opens it.
        surface.restrict(cairo::PdfVersion::_1_4).map_err(say)?;
        if !self.head.is_empty() {
            surface.set_metadata(cairo::PdfMetadata::Title, &self.head).map_err(say)?;
        }
        let cr = cairo::Context::new(&surface).map_err(say)?;
        for (n, sheet) in all.iter().enumerate() {
            cr.save().map_err(say)?;
            cr.scale(PAPER.w / WIDTH, PAPER.w / WIDTH);
            let mut y = if n == 0 { self.draw_head(&cr) } else { TOP };
            for i in sheet.steps.clone() {
                let b = step_page::block(&self.items[i], sheet.squeeze, RULE);
                cr.save().map_err(say)?;
                cr.translate(0.0, y);
                cr.scale(sheet.zoom, sheet.zoom);
                page::draw_step(&cr, &self.items[i], &b, Some(&as_jpeg(self.picture(i)?)?), self.accent).map_err(say)?;
                cr.restore().map_err(say)?;
                y += b.height * sheet.zoom + GAP;
            }
            if all.len() > 1 {
                page::draw_sheet_number(&cr, n + 1, all.len());
            }
            cr.restore().map_err(say)?;
            cr.show_page().map_err(say)?;
        }
        drop(cr);
        let out = surface.finish_output_stream().map_err(|e| say(e.error))?;
        out.downcast::<Vec<u8>>().map(|v| *v).map_err(|_| "the PDF was lost".into())
    }
}

/// The same picture with its JPEG next to it, which cairo puts in a PDF as it is.
fn as_jpeg(mut surface: cairo::ImageSurface) -> Result<cairo::ImageSurface, String> {
    let picture = export::from_surface(&mut surface).ok_or("a picture could not be read back")?;
    let flat = image::DynamicImage::ImageRgba8(picture).to_rgb8();
    let mut jpeg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, JPEG_QUALITY).encode_image(&flat).map_err(say)?;
    surface.set_mime_data(cairo::MIME_TYPE_JPEG, jpeg).map_err(say)?;
    Ok(surface)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::annotation::Palette;
    use crate::core::geometry::{Point, Size};
    use crate::core::private_details::PrivateKind;
    use crate::core::step_page::StepText;

    fn guide(n: u32, dir: &std::path::Path) -> StepExport {
        let file = dir.join("step.png");
        RgbaImage::from_fn(1000, 640, |x, y| image::Rgba([(x / 4) as u8, (y / 3) as u8, 200, 255])).save(&file).expect("a file");
        let shot = Arc::new(StepShot { file, size: Size::new(1000.0, 640.0), scale: 1.0 });
        let part = Rect::new(0.0, 0.0, 1000.0, 640.0);
        let item = |i: u32| StepItem {
            number: i,
            title: if i == 2 { "Click “Add to cart”".into() } else { "Click “Save”".into() },
            note: if i == 2 { "It is at the bottom".into() } else { String::new() },
            picture: part.size(),
            click: Point::new(500.0, 320.0),
            ..StepItem::default()
        };
        StepExport {
            head: "Buy a bike".into(),
            items: (1..=n).map(item).collect(),
            shots: (0..n).map(|_| (shot.clone(), part, vec![])).collect(),
            accent: Palette::INDIGO,
            choice: CoverChoice::Label,
            family: "Sans".into(),
        }
    }

    fn folder(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("capio-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a folder");
        dir
    }

    #[test]
    fn a_word_without_end_wraps() {
        assert!(page::measure(StepText::Title, &"x".repeat(200), 300.0) > StepText::Title.line_height());
        assert_eq!(page::measure(StepText::Note, "a\n\nb", 300.0), 3.0 * StepText::Note.line_height(), "an empty line is a line");
        assert_eq!(page::measure(StepText::Head, "", 300.0), StepText::Head.line_height());
    }

    #[test]
    fn the_picture_has_the_size_of_the_page() {
        let dir = folder("long");
        let g = guide(2, &dir);
        let (image, k) = g.image().expect("a picture");
        assert_eq!((image.width(), k), (1720, 2.0));
        assert_eq!(image.height(), (step_page::height(&g.head, &g.items, RULE) * 2.0).round() as u32);
        assert!(image.pixels().all(|p| p.0[3] == 255), "no holes");
        assert!(!is_too_long(&g.head, &g.items) && is_too_long("", &guide(80, &dir).items));
        let lost = StepExport { shots: vec![], ..g };
        assert!(lost.image().is_err() && lost.pdf().is_err(), "a guide with a hole in it is not saved");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_pdf_has_sheets() {
        let dir = folder("pdf");
        let data = guide(3, &dir).pdf().expect("a pdf");
        let text = String::from_utf8_lossy(&data);
        assert!(data.starts_with(b"%PDF"));
        assert_eq!(text.matches("/Type /Page").count() - text.matches("/Type /Pages").count(), 2, "two sheets");
        assert!(text.contains("595.28") || text.contains("595.2799"), "A4");
        assert_eq!(text.matches("/DCTDecode").count(), 3, "the pictures are JPEG");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Red where the words are: with the cover none of it is left, wherever the picture is cut.
    #[test]
    fn a_cover_is_in_the_pixels() {
        let mail = PrivateDetail { kind: PrivateKind::Email, text: "ana@velonorte.test".into(), frame: Rect::new(40.0, 20.0, 100.0, 14.0) };
        let image = RgbaImage::from_fn(300, 120, |x, y| {
            let red = (80..280).contains(&x) && (40..68).contains(&y);
            image::Rgba(if red { [255, 0, 0, 255] } else { [255; 4] })
        });
        let reds = |s: Result<cairo::ImageSurface, cairo::Error>| {
            let image = export::from_surface(&mut s.expect("a surface")).expect("a picture");
            image.pixels().filter(|p| p.0[0] > 200 && p.0[1] < 90 && p.0[2] < 90).count()
        };
        let size = Size::new(150.0, 60.0);
        for part in [Rect::new(0.0, 0.0, 150.0, 60.0), Rect::new(60.0, 10.0, 50.0, 40.0)] {
            for pixels in [1_456.0, 70.0] {
                for choice in CoverChoice::ALL {
                    assert!(reds(page::shot(&image, size, &part, &[], choice, pixels)) > 0);
                    let shut = page::shot(&image, size, &part, std::slice::from_ref(&mail), choice, pixels);
                    assert_eq!(reds(shut), 0, "{part:?} at {pixels}");
                }
            }
        }
    }
}

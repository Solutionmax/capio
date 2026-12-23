//! Mirrors Capio/Reading.swift: what stands on a picture. Its lines, its QR codes and what is private in them, read once off
//! the GTK thread for whoever asks. The picture goes to Tesseract through a pipe, never to a file.
use crate::core::geometry::{Point, Rect, Size};
use crate::core::ink::ink;
use crate::core::private_details::{self, PrivateDetail};
use crate::core::read_code::ReadCode;
use crate::core::read_text::{self, TextLine, TextWord};
use crate::ui::background;
use crate::ui::found::{self, ReadJob};
use gtk::glib;
use image::RgbaImage;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

/// In points of the picture, top left origin.
#[derive(Debug, Default)]
pub struct Reading {
    pub lines: Vec<TextLine>,
    pub codes: Vec<ReadCode>,
    pub details: Vec<PrivateDetail>,
    /// It could not be read, or not all of it: that nothing was found means nothing then.
    pub failed: bool,
}

/// A taller picture (a full page) is read in pieces, or its letters get too small to read.
const TALLEST: usize = 4_000;
const PIECE: usize = 2_400;
const OVERLAP: usize = 160;
/// A line in which Tesseract is not even this sure of one word is a scratch or a photo.
const SURE: f64 = 50.0;
/// Of one or two letters on their own it has to be this sure: most are icons.
const SURE_OF_SHORT: f64 = 70.0;
/// Tesseract makes a picture black and white first. With one limit for every place (2) it misses faint words, with one for
/// the whole picture (0) small words next to something dark, and with both light words on a colour: those it finds in ink.
/// What any of the three sees counts.
const WAYS: [(Look, &str); 3] = [(Look::Plain, "2"), (Look::Plain, "0"), (Look::Ink, "0")];

#[derive(Clone, Copy)]
enum Look {
    Plain,
    Ink,
}

impl Reading {
    fn nothing() -> Reading {
        Reading { failed: true, ..Reading::default() }
    }

    /// Slow (a second for a whole screen): not on the GTK thread.
    pub fn read(image: &RgbaImage, scale: f64, job: &ReadJob) -> Reading {
        let (w, h) = (image.width() as usize, image.height() as usize);
        let grey: Vec<u8> = image.pixels().map(|p| luma(p.0)).collect();
        let tops: Vec<usize> = if h > TALLEST { (0..h).step_by(PIECE).collect() } else { vec![0] };
        let step = if h > TALLEST { PIECE + OVERLAP } else { h };
        let mut out = Reading { codes: codes(&grey, w, h, scale), ..Reading::default() };
        let dark = ink(&grey, w, h, scale);
        let mut all: [Vec<TextLine>; 3] = Default::default();
        for top in tops {
            // Half a line at the end of a piece is a whole one in the next.
            let high = step.min(h - top);
            let pgm = |pixels: &[u8]| [format!("P5\n{w} {high}\n255\n").as_bytes(), &pixels[top * w..(top + high) * w]].concat();
            let [Some(first), Some(second), Some(third)] = every_way(&pgm(&grey), &pgm(&dark), job) else {
                out.failed = true;
                break;
            };
            let (size, offset) = (Size::new(w as f64 / scale, high as f64 / scale), Point::new(0.0, top as f64 / scale));
            let read = [first, second, third].map(|lines| lines.into_iter().map(|(l, sure)| (l.mapped(size, offset), sure)).collect::<Vec<_>>());
            let [first, second, third] = [&read[0], &read[1], &read[2]].map(|lines| {
                lines.iter().filter(|(l, sure)| is_sure(l, *sure)).map(|(l, _)| written(l)).collect::<Vec<_>>()
            });
            // What looks like words in a code is not text.
            let is_code = |l: &TextLine| out.codes.iter().any(|c| c.frame.contains(Point::new(l.frame().mid_x(), l.frame().mid_y())));
            let words = read_text::together(read_text::together(first, &second), &third).into_iter().filter(|l| !is_code(l)).collect();
            add(&mut out.lines, words);
            for (all, lines) in all.iter_mut().zip(read) {
                add(all, lines.into_iter().map(|(l, _)| l).collect());
            }
        }
        let [first, second, third] = all.map(|lines| private_details::find(&lines));
        Reading { details: either(either(first, second), third), ..out }
    }
}

/// At the same time: it takes no longer than one.
fn every_way(plain: &[u8], ink: &[u8], job: &ReadJob) -> [Option<Vec<(TextLine, f64)>>; 3] {
    let run = |(look, way)| found::lines(if matches!(look, Look::Ink) { ink } else { plain }, way, job);
    std::thread::scope(|s| WAYS.map(|way| s.spawn(move || run(way))).map(|t| t.join().ok().flatten()))
}

/// Without what the piece before it had already.
fn add(all: &mut Vec<TextLine>, more: Vec<TextLine>) {
    let new = more.into_iter().filter(|line| !all.iter().any(|l| l.text() == line.text() && l.frame().intersects(&line.frame())));
    let new: Vec<TextLine> = new.collect();
    all.extend(new);
}

fn written(line: &TextLine) -> TextLine {
    TextLine { words: line.words.iter().filter(|w| is_written(w)).cloned().collect() }
}

fn is_sure(line: &TextLine, sure: f64) -> bool {
    sure >= if line.text().chars().count() < 3 { SURE_OF_SHORT } else { SURE }
}

/// Not two letters as tall as the icons they were seen in: a letter is never this narrow.
fn is_written(w: &TextWord) -> bool {
    let letters = w.text.chars().count() as f64;
    letters < 2.0 || w.frame.h <= 4.0 * w.frame.w / letters
}

/// How light a pixel is, on white where the picture is see through.
fn luma([r, g, b, a]: [u8; 4]) -> u8 {
    let light = (u32::from(r) * 299 + u32::from(g) * 587 + u32::from(b) * 114) / 1000;
    ((light * u32::from(a) + 255 * (255 - u32::from(a))) / 255) as u8
}

fn codes(grey: &[u8], w: usize, h: usize, scale: f64) -> Vec<ReadCode> {
    let mut image = rqrr::PreparedImage::prepare_from_greyscale(w, h, |x, y| grey[y * w + x]);
    let place = |bounds: &[rqrr::Point; 4]| {
        let (xs, ys) = (bounds.map(|p| f64::from(p.x) / scale), bounds.map(|p| f64::from(p.y) / scale));
        let (left, top) = (xs.into_iter().fold(f64::MAX, f64::min), ys.into_iter().fold(f64::MAX, f64::min));
        Rect::new(left, top, xs.into_iter().fold(0.0, f64::max) - left, ys.into_iter().fold(0.0, f64::max) - top)
    };
    let read = image.detect_grids().into_iter().filter_map(|g| Some((g.decode().ok()?.1, place(&g.bounds))));
    read.filter(|(text, _)| !text.is_empty()).map(|(text, frame)| ReadCode { text, frame }).collect()
}

/// What the second saw as something else is one detail too, when the first has a cover there already.
fn either(first: Vec<PrivateDetail>, second: Vec<PrivateDetail>) -> Vec<PrivateDetail> {
    let is_covered = |d: &PrivateDetail| {
        first.iter().any(|f| f.kind != d.kind && f.frame.intersection(&d.frame).w > 0.9 * d.frame.w && f.frame.intersection(&d.frame).h > 0.7 * d.frame.h)
    };
    let more: Vec<PrivateDetail> = second.into_iter().filter(|d| !is_covered(d)).collect();
    distinct(first.into_iter().chain(more).collect())
}

/// A line that was cut in one piece and whole in the next is found twice: the larger one stays. Two lines right under each
/// other also touch, those are both there.
fn distinct(all: Vec<PrivateDetail>) -> Vec<PrivateDetail> {
    let is_same = |a: &PrivateDetail, b: &PrivateDetail| {
        a.kind == b.kind && a.frame.intersects(&b.frame) && a.frame.intersection(&b.frame).h > a.frame.h.min(b.frame.h) / 2.0
    };
    all.into_iter().fold(Vec::new(), |mut out: Vec<PrivateDetail>, d| {
        match out.iter_mut().find(|o| is_same(o, &d)) {
            None => out.push(d),
            Some(old) if d.frame.w > old.frame.w => *old = d,
            Some(_) => {}
        }
        out
    })
}

/// Reads one picture, once, for whoever asks.
#[derive(Default)]
pub struct Reader {
    result: RefCell<Option<Rc<Reading>>>,
    /// What runs, and a channel that closes when it is done.
    run: RefCell<Option<(Arc<ReadJob>, async_channel::Receiver<()>)>>,
}

impl Reader {
    /// `done`: it is read. Not called when it was called off.
    pub fn start(self: &Rc<Self>, image: Arc<RgbaImage>, scale: f64, done: impl FnOnce(Rc<Reading>) + 'static) {
        if self.run.borrow().is_some() {
            return;
        }
        let job = Arc::new(ReadJob::default());
        let (open, closed) = async_channel::bounded(1);
        *self.run.borrow_mut() = Some((job.clone(), closed));
        let (me, for_thread) = (self.clone(), job.clone());
        let reading = background::spawn(move || Reading::read(&image, scale, &for_thread));
        glib::spawn_future_local(async move {
            let _open = open;
            let read = Rc::new(reading.recv().await.unwrap_or_else(|_| Reading::nothing()));
            if !job.is_off() {
                *me.result.borrow_mut() = Some(read.clone());
                done(read);
            }
        });
    }

    /// What it says, when it is there. Failed when nobody started it, or when it was called off.
    pub async fn value(&self) -> Rc<Reading> {
        let closed = self.run.borrow().as_ref().map(|(_, c)| c.clone());
        if let Some(c) = closed {
            let _ = c.recv().await;
        }
        self.result.borrow().clone().unwrap_or_else(|| Rc::new(Reading::nothing()))
    }

    /// Nobody waits for it any more, or another picture came in its place.
    pub fn reset(&self) {
        if let Some((job, _)) = self.run.borrow_mut().take() {
            job.cancel();
        }
        *self.result.borrow_mut() = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::private_details::PrivateKind;

    #[test]
    fn a_cut_line_is_one_detail_and_the_whole_one_stays() {
        let d = |x: f64, y: f64, w: f64, kind| PrivateDetail { kind, text: String::new(), frame: Rect::new(x, y, w, 10.0) };
        let (mail, phone) = (PrivateKind::Email, PrivateKind::Phone);
        let all = distinct(vec![d(0.0, 10.0, 20.0, mail), d(0.0, 11.0, 90.0, mail), d(0.0, 10.0, 50.0, phone), d(200.0, 10.0, 9.0, mail), d(0.0, 19.0, 30.0, mail)]);
        assert_eq!(all.iter().map(|d| d.frame.w).collect::<Vec<_>>(), [90.0, 50.0, 9.0, 30.0]);
    }

    #[test]
    fn what_either_way_saw_is_covered_once() {
        let d = |x: f64, w: f64, kind| PrivateDetail { kind, text: String::new(), frame: Rect::new(x, 0.0, w, 10.0) };
        let (card, phone, mail) = (PrivateKind::Card, PrivateKind::Phone, PrivateKind::Email);
        let all = either(vec![d(0.0, 100.0, card)], vec![d(1.0, 99.0, card), d(5.0, 60.0, phone), d(60.0, 90.0, phone), d(300.0, 50.0, mail)]);
        assert_eq!(all.iter().map(|d| (d.kind, d.frame.x)).collect::<Vec<_>>(), [(card, 0.0), (phone, 60.0), (mail, 300.0)]);
    }

    #[test]
    fn a_reading_that_was_called_off_says_so() {
        let job = ReadJob::default();
        job.cancel();
        let read = Reading::read(&RgbaImage::new(40, 5_000), 1.0, &job);
        assert!(read.failed && read.details.is_empty(), "nothing found means nothing then");
        let never = glib::MainContext::new().block_on(Reader::default().value());
        assert!(never.failed);
    }

    /// `CAPIO_PICTURES`: a folder with PNG files. Says what is found in each.
    #[test]
    #[ignore = "needs Tesseract and pictures"]
    fn what_is_in_these_pictures() {
        let folder = std::env::var("CAPIO_PICTURES").expect("a folder");
        let mut files: Vec<_> = std::fs::read_dir(folder).expect("the folder").flatten().map(|f| f.path()).filter(|p| p.extension().is_some_and(|e| e == "png")).collect();
        files.sort();
        for file in files {
            let image = image::open(&file).expect("a picture").to_rgba8();
            let start = std::time::Instant::now();
            let read = Reading::read(&image, 1.0, &ReadJob::default());
            let all: Vec<String> = read.details.iter().map(|d| format!("{}: {}", d.kind.label(), d.text)).collect();
            println!("{} {} ms, failed {}: {}", file.display(), start.elapsed().as_millis(), read.failed, all.join(" | "));
        }
    }

    #[test]
    fn icons_are_not_words() {
        let word = |text: &str, w: f64, h: f64| is_written(&TextWord { text: text.into(), frame: Rect::new(0.0, 0.0, w, h) });
        assert!(word("I", 2.0, 11.0) && word("ill", 11.0, 12.0) && word("01:21", 31.0, 10.0));
        assert!(!word("en", 44.0, 94.0) && !word("eo8", 67.0, 104.0));
        let line = |text: &str| TextLine { words: vec![TextWord { text: text.into(), frame: Rect::new(0.0, 0.0, 9.0, 9.0) }] };
        assert!(!is_sure(&line("-:"), 52.0) && is_sure(&line("23"), 83.0) && is_sure(&line("Cat"), 52.0) && !is_sure(&line("Cat"), 40.0));
    }

    #[test]
    fn a_see_through_place_is_white() {
        assert_eq!((luma([0, 0, 0, 0]), luma([0, 0, 0, 255]), luma([255, 255, 255, 255])), (255, 0, 255));
    }
}
